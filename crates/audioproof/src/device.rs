//! Device layer: class A (DSD in, PCM out), class B (PCM in, DSD out), and class C (DSD in, DSD out).
//! DSD streams are held on disk in temporary DSF files and decoded a piece at a time so memory does
//! not grow with the DSD rate or record length.

use crate::control::Control;
use crate::decode::{decode_stream_with, StopBand};
use crate::dsd::{DsdFile, Kind};
use crate::encodefile::encode_to_file;
use crate::error::{Error, Result};
use crate::floor::Reference;
use crate::memory::{self, Gate, Place};
use crate::modulator::{EncodeInfo, Modulator};
use crate::outformat::{self, AudioFormat};
use crate::pcm::PcmStream;
use crate::wav::{write_wav, Subtype};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Converter class under test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceClass {
    /// DSD in, PCM out.
    A,
    /// PCM in, DSD out.
    B,
    /// DSD in, DSD out (rate conversion; analysed via the reference decoder like class A).
    C,
}

impl DeviceClass {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceClass::A => "A",
            DeviceClass::B => "B",
            DeviceClass::C => "C",
        }
    }
    /// True when the measurement feeds DSD into the device (class A or C).
    pub fn is_dsd_in(self) -> bool {
        matches!(self, DeviceClass::A | DeviceClass::C)
    }
}

/// Command presets for known CLI decoders.
pub const PRESETS: [(&str, &str); 3] = [
    (
        "ffmpeg",
        "ffmpeg -v error -y -i {input} -c:a pcm_f32le {output}",
    ),
    ("dsd2pcm", "dsd2pcm {input} {output}"),
    (
        "sox-dsd",
        "sox {input} -b 32 -e floating-point {output} rate -v 352800",
    ),
];

pub fn preset_command(name: &str) -> Option<&'static str> {
    PRESETS.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// Bits read from a file and handed to the decoder at a time.
pub const READ_PIECE: usize = 1 << 22;
/// The reference modulator clips its input at the 71.43 % peak level, plus a hair for the test signal.
pub const PEAK_LIMIT: f64 = 0.7143 * 1.0005;

/// A private temporary directory, removed with the value: a new one with a random name that only this user can enter.
pub struct Work {
    dir: tempfile::TempDir,
    n: usize,
    /// Set when tests run side by side: a converter then waits until there is memory for it.
    pub(crate) memory: Option<Arc<Gate>>,
}

/// A new directory in `base`, never one that is already there: a converter's files must not go through a folder or a
/// link that another user of the machine prepared. `random` is the number of random characters after `prefix`.
fn private_dir(base: &Path, prefix: &str, random: usize) -> std::io::Result<tempfile::TempDir> {
    let mut b = tempfile::Builder::new();
    b.prefix(prefix).rand_bytes(random);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        b.permissions(std::fs::Permissions::from_mode(0o700));
    }
    b.tempdir_in(base)
}

impl Work {
    pub fn new(base: Option<&Path>) -> Result<Self> {
        let b = base
            .map(|p| p.to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        std::fs::create_dir_all(&b)?; // a base the user named; the folder in it is always new
        Ok(Work {
            dir: private_dir(&b, "audioproof-", 12)?,
            n: 0,
            memory: None,
        })
    }
    pub fn path(&mut self, name: &str) -> PathBuf {
        self.n += 1;
        self.dir.path().join(format!("{}-{name}", self.n))
    }
    /// Wait until there is memory to convert `input` beside the other tests.
    pub(crate) fn enter(
        &self,
        input: &Path,
        rate: Option<u32>,
        ctl: &dyn Control,
    ) -> Result<Option<Place>> {
        let Some(gate) = &self.memory else {
            return Ok(None);
        };
        // a class B converter writes more for the same input at a higher rate
        let load = std::fs::metadata(input)?.len() * u64::from(rate.unwrap_or(1));
        gate.enter(load, ctl).map(Some)
    }
}

/// What a class B device wrote: one or more DSD files that together hold every channel. The files are temporary and are
/// deleted with the value, unless it was made with [`DsdOut::borrow`].
pub struct DsdOut {
    files: Vec<DsdFile>,
    /// (file, channel in that file) per output channel
    map: Vec<(usize, usize)>,
    pub rate: u32,
    pub log: Vec<(String, String)>,
    /// The files are somebody else's and stay when the value goes.
    borrowed: bool,
    /// Every decoding of the stream is multiplied by this: it undoes a level the converter takes away (`gain_db` of the device),
    /// at one place for all measurements.
    gain: f64,
    /// That of the reference decoder, for every decoding of the stream.
    stop_band: StopBand,
}

impl Drop for DsdOut {
    fn drop(&mut self) {
        if self.borrowed {
            return;
        }
        for f in &self.files {
            let _ = std::fs::remove_file(&f.path);
        }
    }
}

impl DsdOut {
    /// A file of the user: it is read and never deleted.
    pub fn borrow(f: DsdFile) -> Self {
        let mut d = Self::from_one(f);
        d.borrowed = true;
        d
    }
    /// A temporary file, which is deleted with the value.
    pub fn from_one(f: DsdFile) -> Self {
        let map = (0..f.channels).map(|c| (0, c)).collect();
        let rate = f.rate;
        DsdOut {
            files: vec![f],
            map,
            rate,
            log: vec![],
            borrowed: false,
            gain: 1.0,
            stop_band: StopBand::Db160,
        }
    }
    /// A temporary mono file that stands for both channels of a stereo output.
    pub fn dual_mono(f: DsdFile) -> Self {
        let mut d = Self::from_one(f);
        d.map = vec![(0, 0), (0, 0)];
        d
    }
    pub fn from_mono(files: Vec<DsdFile>) -> Self {
        let rate = files[0].rate;
        let map = (0..files.len()).map(|i| (i, 0)).collect();
        DsdOut {
            files,
            map,
            rate,
            log: vec![],
            borrowed: false,
            gain: 1.0,
            stop_band: StopBand::Db160,
        }
    }
    /// The first channel of this stream and the one of `other` as a stereo stream; `side` is the place of the first, 0 or 1. The
    /// files stay when the value goes.
    pub(crate) fn beside(&self, other: DsdFile, side: usize) -> Result<Self> {
        let (f, c) = self.map[0];
        let mut map = vec![(0, c), (1, 0)];
        map.rotate_left(side);
        Ok(DsdOut {
            files: vec![DsdFile::open(&self.files[f].path)?, other],
            map,
            rate: self.rate,
            log: vec![],
            borrowed: true,
            gain: self.gain,
            stop_band: self.stop_band,
        })
    }
    /// The first channel of this stream, `channels` times side by side. The file stays when the value goes.
    pub(crate) fn repeated(&self, channels: usize) -> Result<Self> {
        let (f, c) = self.map[0];
        Ok(DsdOut {
            files: vec![DsdFile::open(&self.files[f].path)?],
            map: vec![(0, c); channels],
            rate: self.rate,
            log: vec![],
            borrowed: true,
            gain: self.gain,
            stop_band: self.stop_band,
        })
    }
    /// One channel of a stereo stream.
    pub(crate) fn only(mut self, ch: usize) -> Result<Self> {
        if self.map.len() != 2 {
            return Err(Error::Invalid(format!(
                "{} channel(s) came back where 2 went in",
                self.map.len()
            )));
        }
        self.map = vec![self.map[ch]];
        Ok(self)
    }
    /// The same stream, decoded `db` louder.
    pub fn with_gain_db(mut self, db: f64) -> Self {
        self.gain = 10f64.powf(db / 20.0);
        self
    }
    /// The same stream, decoded with this stop band.
    pub fn with_stop_band(mut self, stop_band: StopBand) -> Self {
        self.stop_band = stop_band;
        self
    }
    /// Decode this stream `db` louder than before.
    pub(crate) fn add_gain_db(&mut self, db: f64) {
        self.gain *= 10f64.powf(db / 20.0);
    }
    pub fn channels(&self) -> usize {
        self.map.len()
    }
    /// Samples (bits) per channel.
    pub fn samples(&self) -> usize {
        self.files[0].samples
    }
    /// Bits `start..stop` of channel `ch` (+1 / -1; outside the file reads 0).
    pub fn bits(&self, ch: usize, start: usize, stop: usize) -> Result<Vec<i8>> {
        let (f, c) = self.map[ch];
        self.files[f].bits(c, start, stop)
    }
    /// Feed bits `start..stop` of channel `ch` to `each` in pieces of [`READ_PIECE`].
    pub fn for_each_piece(
        &self,
        ch: usize,
        start: usize,
        stop: usize,
        ctl: &dyn Control,
        mut each: impl FnMut(&[i8]),
    ) -> Result<()> {
        let mut s = start;
        while s < stop {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            let e = (s + READ_PIECE).min(stop);
            each(&self.bits(ch, s, e)?);
            s = e;
        }
        Ok(())
    }
    /// The reference decoder over bits `start..stop` of channel `ch`, handing the PCM to `each` a piece at a time.
    #[allow(clippy::too_many_arguments)] // mirrors the reference signature
    pub fn decode_each(
        &self,
        ch: usize,
        start: usize,
        stop: usize,
        out_rate: u32,
        passband: f64,
        ctl: &dyn Control,
        mut each: impl FnMut(&[f64]),
    ) -> Result<()> {
        let err: std::cell::RefCell<Option<Error>> = std::cell::RefCell::new(None);
        let n = stop - start;
        let pieces = (start..stop).step_by(READ_PIECE).map(|s| {
            let e = (s + READ_PIECE).min(stop);
            if err.borrow().is_some() {
                return vec![0i8; e - s];
            }
            let r = if ctl.cancelled() {
                Err(Error::Cancelled)
            } else {
                self.bits(ch, s, e)
            };
            r.unwrap_or_else(|x| {
                *err.borrow_mut() = Some(x);
                vec![0i8; e - s]
            })
        });
        for mut p in decode_stream_with(pieces, n, self.rate, out_rate, passband, self.stop_band)? {
            if self.gain != 1.0 {
                p.iter_mut().for_each(|v| *v *= self.gain);
            }
            each(&p);
        }
        match err.into_inner() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
    /// The reference decoder over bits `start..stop` of channel `ch`, whole record in memory as PCM.
    pub fn decode_range(
        &self,
        ch: usize,
        start: usize,
        stop: usize,
        out_rate: u32,
        passband: f64,
        ctl: &dyn Control,
    ) -> Result<Vec<f64>> {
        let mut y = vec![];
        self.decode_each(ch, start, stop, out_rate, passband, ctl, |p| {
            y.extend_from_slice(p)
        })?;
        Ok(y)
    }
    /// Decode and keep only the given output ranges `(from, to, keep_last)`: the last `keep_last` samples of `from..to`.
    pub fn decode_segments(
        &self,
        ch: usize,
        out_rate: u32,
        passband: f64,
        segs: &[(usize, usize, usize)],
        ctl: &dyn Control,
    ) -> Result<Vec<Vec<f64>>> {
        let mut out: Vec<Vec<f64>> = segs.iter().map(|_| vec![]).collect();
        let mut pos = 0usize;
        self.decode_each(ch, 0, self.samples(), out_rate, passband, ctl, |p| {
            let (p0, p1) = (pos, pos + p.len());
            for (i, &(a, b, k)) in segs.iter().enumerate() {
                let keep_from = b.saturating_sub(k).max(a);
                let (lo, hi) = (keep_from.max(p0), b.min(p1));
                if lo < hi {
                    out[i].extend_from_slice(&p[lo - p0..hi - p0]);
                }
            }
            pos = p1;
        })?;
        Ok(out)
    }
    pub fn decode(
        &self,
        ch: usize,
        out_rate: u32,
        passband: f64,
        ctl: &dyn Control,
    ) -> Result<Vec<f64>> {
        self.decode_range(ch, 0, self.samples(), out_rate, passband, ctl)
    }
    /// Write the DSD stream to a single DSF or DFF file at `path`.
    pub fn write_to(&self, path: &Path, kind: Kind, ctl: &dyn Control) -> Result<()> {
        let mut w =
            crate::dsd::DsdWriter::create(path, kind, self.channels(), self.rate, self.samples())?;
        let (mut s, total) = (0usize, self.samples());
        while s < total {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            let e = (s + READ_PIECE).min(total);
            let mut chs = Vec::with_capacity(self.channels());
            for c in 0..self.channels() {
                chs.push(self.bits(c, s, e)?);
            }
            let refs: Vec<&[i8]> = chs.iter().map(|v| v.as_slice()).collect();
            w.write(&refs)?;
            s = e;
        }
        w.finish()
    }
}

/// A converter under test (class A, B, or C).
pub trait Device: Sync {
    fn name(&self) -> &str;
    fn dsd_rate(&self) -> u32;
    fn klass(&self) -> DeviceClass {
        DeviceClass::B
    }
    /// Level added to what the converter writes. A class B or C device puts it into its [`DsdOut`] itself
    /// ([`DsdOut::with_gain_db`]).
    fn gain_db(&self) -> f64 {
        0.0
    }
    /// Class C target output DSD rate.
    fn target_rate(&self) -> Option<u32> {
        None
    }
    /// Extra DSD rates for the rate table.
    fn extra_rates(&self) -> &[u32] {
        &[]
    }
    /// Most recently recorded output PCM format (class A).
    fn output_format(&self) -> Option<AudioFormat> {
        None
    }
    /// Class B: the rate of the DSD it is fed instead of PCM.
    fn source_dsd_rate(&self) -> Option<u32> {
        None
    }
    /// The device gets a second channel beside the one a test plays ([`crate::stereo::measure`]).
    fn fed_in_stereo(&self) -> bool {
        false
    }
    /// Class B and C: the stop band of the reference decoder that reads what the device writes. The device puts it into its
    /// [`DsdOut`] itself ([`DsdOut::with_stop_band`]).
    fn stop_band(&self) -> StopBand {
        StopBand::Db160
    }
    /// Class A: the reference modulator that writes the DSD the device reads.
    fn modulator(&self) -> Modulator {
        Modulator::Usual
    }
    /// The reference chain the device is measured with, whose floors stand beside its figures.
    fn reference(&self) -> Reference {
        Reference {
            modulator: self.modulator(),
            stop_band: self.stop_band(),
        }
    }
    /// May the device be given signals above the peak level (71.43 % modulation)? The stress test does not run where not.
    fn takes_full_scale(&self) -> bool {
        true
    }
    /// Class B: convert `x[channel][sample]` at `fs` to DSD files under `work`.
    fn pcm_to_dsd(
        &self,
        _x: &[Vec<f64>],
        _fs: u32,
        _tag: &str,
        _work: &mut Work,
        _ctl: &dyn Control,
    ) -> Result<DsdOut> {
        Err(Error::Invalid(format!(
            "{} is not a class B device",
            self.name()
        )))
    }
    /// Class B: [`Device::pcm_to_dsd`] to DSD at `dsd_rate`, for the rate table. A device that offers
    /// [`Device::extra_rates`] has to write this rate; one that does not refuses any rate but its own.
    fn pcm_to_dsd_at(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        if dsd_rate != self.dsd_rate() {
            return Err(Error::Invalid(format!(
                "{} writes DSD at {} Hz only, not at {dsd_rate} Hz",
                self.name(),
                self.dsd_rate()
            )));
        }
        self.pcm_to_dsd(x, fs, tag, work, ctl)
    }
    /// Class B: [`Device::pcm_to_dsd_at`] for samples beyond +-1, which a file of whole numbers cannot hold.
    fn pcm_to_dsd_float(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.pcm_to_dsd_at(dsd_rate, x, fs, tag, work, ctl)
    }
    /// Class A: convert DSD to PCM `(y[channel], out_rate)`.
    fn dsd_to_pcm(
        &self,
        _dsd: &DsdOut,
        _tag: &str,
        _work: &mut Work,
        _ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        Err(Error::Invalid(format!(
            "{} is not a class A device",
            self.name()
        )))
    }
    /// Class C: convert DSD to DSD at `target_rate`.
    fn dsd_to_dsd(
        &self,
        _dsd: &DsdOut,
        _tag: &str,
        _work: &mut Work,
        _ctl: &dyn Control,
    ) -> Result<DsdOut> {
        Err(Error::Invalid(format!(
            "{} is not a class C device",
            self.name()
        )))
    }
    /// Class C: reference converter for `rate_null` (decode to 88.2 or 96 kHz, modulate to `target_rate`).
    fn reference_convert(
        &self,
        dsd: &DsdOut,
        target_rate: u32,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        reference_rate_convert(dsd, target_rate, work, ctl)
    }
}

/// Reference class C conversion: decode each channel to 88.2 (or 96) kHz PCM, then modulate to `target_rate`.
///
/// The low rate takes away the ultrasonic noise of the DSD. At 352.8 kHz that noise stays in the PCM and adds up to 0.25 to its
/// peaks: with a signal at the peak level it drives the second modulator beyond its limit.
pub fn reference_rate_convert(
    dsd: &DsdOut,
    target_rate: u32,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<DsdOut> {
    let mid_rate = if dsd.rate % 44_100 == 0 {
        88_200
    } else {
        96_000
    };
    let mut files = Vec::with_capacity(dsd.channels());
    for c in 0..dsd.channels() {
        let pcm = dsd.decode(c, mid_rate, 20000.0, ctl)?;
        let n = pcm.len();
        let path = work.path(&format!("refconv-{c}.dsf"));
        let chunk = 1 << 16;
        let src = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
            // no limit at the peak level: what is left of the noise goes a little beyond it, and a cut sample is a click
            Box::new(pcm.chunks(chunk).map(<[f64]>::to_vec))
        };
        let info = encode_to_file(&src, n, mid_rate, target_rate, Kind::Dsf, &path, ctl)?;
        if info.overload_samples > 0 {
            return Err(Error::Invalid(
                "the built-in rate converter is overloaded by this signal".into(),
            ));
        }
        files.push(DsdFile::open(&path)?);
    }
    Ok(DsdOut::from_mono(files))
}

/// The built-in reference chain as a class A decoder, class B modulator, or class C rate converter.
pub struct ReferenceDevice {
    pub name: String,
    pub dsd_rate: u32,
    pub gain_db: f64,
    pub klass: DeviceClass,
    pub out_rate: u32,
    pub target_rate: u32,
    pub rates: Vec<u32>,
}

impl ReferenceDevice {
    /// Class B reference modulator (default constructor kept for existing callers).
    pub fn new(dsd_rate: u32) -> Self {
        ReferenceDevice {
            name: "reference".into(),
            dsd_rate,
            gain_db: 0.0,
            klass: DeviceClass::B,
            out_rate: 352_800,
            target_rate: dsd_rate,
            rates: vec![],
        }
    }
    pub fn new_class_a(dsd_rate: u32, out_rate: u32) -> Self {
        ReferenceDevice {
            name: "reference decoder".into(),
            dsd_rate,
            gain_db: 0.0,
            klass: DeviceClass::A,
            out_rate,
            target_rate: dsd_rate,
            rates: vec![],
        }
    }
    pub fn new_class_c(dsd_rate: u32, target_rate: u32) -> Self {
        ReferenceDevice {
            name: "reference rate converter".into(),
            dsd_rate,
            gain_db: 0.0,
            klass: DeviceClass::C,
            out_rate: 352_800,
            target_rate,
            rates: vec![],
        }
    }
    pub fn with_rates(mut self, rates: Vec<u32>) -> Self {
        self.rates = rates;
        self
    }
}

impl Device for ReferenceDevice {
    fn name(&self) -> &str {
        &self.name
    }
    fn dsd_rate(&self) -> u32 {
        self.dsd_rate
    }
    fn klass(&self) -> DeviceClass {
        self.klass
    }
    fn gain_db(&self) -> f64 {
        self.gain_db
    }
    fn target_rate(&self) -> Option<u32> {
        (self.klass == DeviceClass::C).then_some(self.target_rate)
    }
    fn extra_rates(&self) -> &[u32] {
        &self.rates
    }
    /// The modulator has no overload protection: once it is driven too far, it stays so.
    fn takes_full_scale(&self) -> bool {
        self.klass == DeviceClass::A
    }
    fn output_format(&self) -> Option<AudioFormat> {
        (self.klass == DeviceClass::A).then(|| AudioFormat {
            container: "internal".into(),
            kind: "float".into(),
            bits: 64,
            rate: self.out_rate,
            channels: 1,
        })
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.pcm_to_dsd_at(self.dsd_rate, x, fs, tag, work, ctl)
    }
    fn pcm_to_dsd_at(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let mut files = vec![];
        let mut info: Option<EncodeInfo> = None;
        for (i, c) in x.iter().enumerate() {
            let path = work.path(&format!("{tag}-{i}.dsf"));
            let n = c.len();
            let chunk = 1 << 16;
            let src = move || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
                Box::new(
                    c.chunks(chunk)
                        .map(|p| p.iter().map(|v| v.clamp(-PEAK_LIMIT, PEAK_LIMIT)).collect()),
                )
            };
            info = Some(encode_to_file(
                &src,
                n,
                fs,
                dsd_rate,
                Kind::Dsf,
                &path,
                ctl,
            )?);
            files.push(DsdFile::open(&path)?);
        }
        let mut o = DsdOut::from_mono(files);
        if let Some(i) = info {
            o.log.push(("ntf".into(), i.ntf));
        }
        Ok(o)
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        _tag: &str,
        _work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        if self.klass == DeviceClass::C {
            // decoding here would pass the converter by: the measurement must use `dsd_to_dsd`
            return Err(Error::Invalid(format!(
                "{} is a class C device: it answers with DSD",
                self.name
            )));
        }
        let g = 10f64.powf(self.gain_db / 20.0);
        let mut out = Vec::with_capacity(dsd.channels());
        for c in 0..dsd.channels() {
            let mut y = dsd.decode(c, self.out_rate, 20000.0, ctl)?;
            if g != 1.0 {
                y.iter_mut().for_each(|v| *v *= g);
            }
            out.push(y);
        }
        Ok((out, self.out_rate))
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        _tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        reference_rate_convert(dsd, self.target_rate, work, ctl)
    }
}

/// A command that reads a WAV (`{input}`) and writes a DSF (`{output}`); run without a shell.
pub struct CliDevice {
    pub name: String,
    pub command: String,
    pub dsd_rate: u32,
    pub gain_db: f64,
    /// Feed DSD at this rate instead of PCM: the reference modulator turns every test signal into a DSF file first. For a
    /// converter that takes DSD and writes DSD, measured like a modulator; the figures include that first stage.
    pub source_dsd: Option<u32>,
    /// Extra DSD rates for the rate table; the command needs `{rate}` for them.
    pub rates: Vec<u32>,
}

/// Every channel of `x` through the reference modulator, one mono file each.
fn reference_modulate(
    x: &[Vec<f64>],
    fs: u32,
    rate: u32,
    tag: &str,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<Vec<DsdFile>> {
    let mut files = Vec::with_capacity(x.len());
    for (c, y) in x.iter().enumerate() {
        let path = work.path(&format!("{tag}-source-{c}.dsf"));
        let src = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
            Box::new(y.chunks(1 << 16).map(<[f64]>::to_vec))
        };
        encode_to_file(&src, y.len(), fs, rate, Kind::Dsf, &path, ctl)?;
        files.push(DsdFile::open(&path)?);
    }
    Ok(files)
}

/// Split a command line into words: spaces separate, single and double quotes group, backslash escapes
/// outside single quotes (the part of `shlex.split` that command templates use).
pub fn split_command(s: &str) -> Result<Vec<String>> {
    let (mut out, mut cur, mut have) = (vec![], String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\'' => {
                have = true;
                loop {
                    match it.next() {
                        Some('\'') => break,
                        Some(x) => cur.push(x),
                        None => {
                            return Err(Error::Invalid(
                                "no closing quotation in the command".into(),
                            ))
                        }
                    }
                }
            }
            '"' => {
                have = true;
                loop {
                    match it.next() {
                        Some('"') => break,
                        Some('\\') => match it.next() {
                            Some(x @ ('"' | '\\')) => cur.push(x),
                            Some(x) => {
                                cur.push('\\');
                                cur.push(x)
                            }
                            None => {
                                return Err(Error::Invalid(
                                    "no closing quotation in the command".into(),
                                ))
                            }
                        },
                        Some(x) => cur.push(x),
                        None => {
                            return Err(Error::Invalid(
                                "no closing quotation in the command".into(),
                            ))
                        }
                    }
                }
            }
            '\\' => {
                have = true;
                if let Some(x) = it.next() {
                    cur.push(x)
                }
            }
            c if c.is_whitespace() => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            c => {
                have = true;
                cur.push(c)
            }
        }
    }
    if have {
        out.push(cur);
    }
    Ok(out)
}

impl Device for CliDevice {
    fn name(&self) -> &str {
        &self.name
    }
    fn dsd_rate(&self) -> u32 {
        self.dsd_rate
    }
    fn gain_db(&self) -> f64 {
        self.gain_db
    }
    fn source_dsd_rate(&self) -> Option<u32> {
        self.source_dsd
    }
    fn extra_rates(&self) -> &[u32] {
        &self.rates
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.pcm_to_dsd_at(self.dsd_rate, x, fs, tag, work, ctl)
    }
    fn pcm_to_dsd_at(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            run_template(&self.command, i, o, rate, work, ctl)
        };
        self.convert(&start, Subtype::Pcm32, dsd_rate, x, fs, tag, work, ctl)
    }
    fn pcm_to_dsd_float(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            run_template(&self.command, i, o, rate, work, ctl)
        };
        self.convert(&start, Subtype::Float32, dsd_rate, x, fs, tag, work, ctl)
    }
}

impl CliDevice {
    /// [`Device::pcm_to_dsd_at`] with the PCM file in the format `format` and the program started by `start`.
    #[allow(clippy::too_many_arguments)] // those of the trait, and the two choices
    pub(crate) fn convert(
        &self,
        start: &Start,
        format: Subtype,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        if dsd_rate != self.dsd_rate && !self.command.contains("{rate}") {
            return Err(Error::Invalid(format!(
                "{} writes DSD at {} Hz only, not at {dsd_rate} Hz: its command has no {{rate}}",
                self.name, self.dsd_rate
            )));
        }
        let kind = if self.source_dsd.is_some() {
            "source.dsf"
        } else {
            "wav"
        };
        let (i, o) = (
            work.path(&format!("{tag}.{kind}")),
            work.path(&format!("{tag}.dsf")),
        );
        if let Some(rate) = self.source_dsd {
            let files = reference_modulate(x, fs, rate, tag, work, ctl)?;
            DsdOut::from_mono(files).write_to(&i, Kind::Dsf, ctl)?;
        } else {
            write_wav(&i, x, fs, format)?;
        }
        start(&i, &o, Some(dsd_rate), work, ctl)?;
        let _ = std::fs::remove_file(&i);
        let f = DsdFile::open(&o)?;
        f.validate()?;
        let want = x.first().map_or(0, Vec::len) as f64 / fs as f64;
        check_dsd(&self.name, &f, dsd_rate, x.len(), want)?;
        Ok(DsdOut::from_one(f).with_gain_db(self.gain_db))
    }
}

/// Seconds a converter may take for one file.
static COMMAND_TIMEOUT_S: AtomicU64 = AtomicU64::new(3600);

/// How long a converter that is started as a command may take for one file, for the whole program; an hour unless set. After that it
/// is stopped, and its test has failed.
pub fn set_command_timeout(t: Duration) {
    COMMAND_TIMEOUT_S.store(t.as_secs().max(1), Ordering::Relaxed);
}

/// A converter that failed with one channel is tried once with two, to see whether it takes stereo only. Not one that ran into the
/// time limit, and not one that took a minute to fail: that would cost the same time again.
pub(crate) fn failed_soon(took: Duration) -> bool {
    took.as_secs() < COMMAND_TIMEOUT_S.load(Ordering::Relaxed).min(60)
}

/// How a converter is started on one file: its input, its output, and the rate it has to write.
pub(crate) type Start<'a> =
    dyn Fn(&Path, &Path, Option<u32>, &mut Work, &dyn Control) -> Result<()> + 'a;

/// The time between two looks at a running converter.
const POLL: Duration = Duration::from_millis(20);

/// Run a converter on one file, without a shell and with nothing to read on its standard input.
pub(crate) fn run_template(
    command: &str,
    i: &Path,
    o: &Path,
    rate: Option<u32>,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<()> {
    let words = fill_template(command, &i.to_string_lossy(), &o.to_string_lossy(), rate)?;
    let place = work.enter(i, rate, ctl)?;
    let mut watch = |pid| {
        if let Some(p) = &place {
            p.saw(memory::peak_kib(pid));
        }
    };
    run_words(&words, work, ctl, POLL, &mut watch).map(|_| ())
}

/// The words of a command with its file names and its rate.
pub(crate) fn fill_template(
    command: &str,
    i: &str,
    o: &str,
    rate: Option<u32>,
) -> Result<Vec<String>> {
    let words = split_command(command)?;
    let filled = words.iter().map(|w| {
        let w = w.replace("{input}", i).replace("{output}", o);
        match rate {
            Some(r) => w.replace("{rate}", &r.to_string()),
            None => w,
        }
    });
    Ok(filled.collect())
}

/// Run a program to its end and say how long it took. `watch` gets its process number every `poll`.
pub(crate) fn run_words(
    words: &[String],
    work: &mut Work,
    ctl: &dyn Control,
    poll: Duration,
    watch: &mut dyn FnMut(u32),
) -> Result<Duration> {
    let (prog, args) = words
        .split_first()
        .ok_or_else(|| Error::Invalid("empty device command".into()))?;
    let errp = work.path("stderr");
    let limit = Duration::from_secs(COMMAND_TIMEOUT_S.load(Ordering::Relaxed));
    let kills = memory::kernel_kills();
    let started = std::time::Instant::now();
    let mut child = Command::new(prog)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::from(std::fs::File::create(&errp)?))
        .spawn()?;
    let (st, took) = loop {
        if ctl.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        if let Some(s) = child.try_wait()? {
            break (s, started.elapsed());
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Format(format!(
                "the device command was stopped after {} s: it had not finished (--timeout)",
                limit.as_secs()
            )));
        }
        watch(child.id());
        std::thread::sleep(poll);
    };
    if !st.success() {
        let e = std::fs::read_to_string(&errp).unwrap_or_default();
        let e: String = e.trim().chars().take(400).collect();
        let mut what = match memory::killed(st, kills) {
            Some(k) => k,
            None => format!("the device command failed ({st})"),
        };
        if work.memory.is_some() && memory::killed(st, None).is_some() {
            what += "; one test at a time (--jobs 1) needs the least";
        }
        return Err(Error::Format(format!("{what}: {e}")));
    }
    Ok(took)
}

/// Did the converter write about as much as it got? A filter may cost some samples at the ends, and a delay may add some. Much
/// less, or much more, is a lost end or a wrong rate, and the analysis would look for a signal that is not there.
fn whole_output(name: &str, got_s: f64, want_s: f64) -> Result<()> {
    let few = (want_s - 0.25).max(0.5 * want_s);
    if got_s < few || got_s > 1.2 * want_s + 0.5 {
        return Err(Error::Invalid(format!(
            "{name} wrote {got_s:.2} s of sound where {want_s:.2} s went in"
        )));
    }
    Ok(())
}

fn same_channels(name: &str, got: usize, want: usize) -> Result<()> {
    if got != want {
        return Err(Error::Invalid(format!(
            "{name} wrote {got} channel(s) where {want} went in"
        )));
    }
    Ok(())
}

/// A DSD file a converter wrote: the rate it was asked for, every channel, and the whole length.
pub(crate) fn check_dsd(
    name: &str,
    f: &DsdFile,
    rate: u32,
    channels: usize,
    secs: f64,
) -> Result<()> {
    if f.rate != rate {
        return Err(Error::Invalid(format!(
            "{name} was asked for DSD at {rate} Hz and wrote {} Hz",
            f.rate
        )));
    }
    same_channels(name, f.channels, channels)?;
    whole_output(name, f.samples as f64 / f.rate as f64, secs)
}

/// Class A CLI device: writes a DSF (`{input}`), runs the command, reads the output WAV (`{output}`).
pub struct CliDeviceA {
    pub name: String,
    pub command: String,
    pub dsd_rate: u32,
    pub gain_db: f64,
    pub input_kind: Kind,
    /// Extra DSD rates for the rate table.
    pub rates: Vec<u32>,
    last_fmt: Mutex<Option<AudioFormat>>,
}

impl CliDeviceA {
    pub fn new(
        name: impl Into<String>,
        command: impl Into<String>,
        dsd_rate: u32,
        gain_db: f64,
    ) -> Self {
        CliDeviceA {
            name: name.into(),
            command: command.into(),
            dsd_rate,
            gain_db,
            input_kind: Kind::Dsf,
            rates: vec![],
            last_fmt: Mutex::new(None),
        }
    }
}

impl Device for CliDeviceA {
    fn name(&self) -> &str {
        &self.name
    }
    fn dsd_rate(&self) -> u32 {
        self.dsd_rate
    }
    fn klass(&self) -> DeviceClass {
        DeviceClass::A
    }
    fn gain_db(&self) -> f64 {
        self.gain_db
    }
    fn extra_rates(&self) -> &[u32] {
        &self.rates
    }
    fn output_format(&self) -> Option<AudioFormat> {
        self.last_fmt.lock().unwrap().clone()
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            run_template(&self.command, i, o, rate, work, ctl)
        };
        self.convert(&start, dsd, tag, work, ctl)
    }
}

impl CliDeviceA {
    /// [`Device::dsd_to_pcm`] with the program started by `start`.
    pub(crate) fn convert(
        &self,
        start: &Start,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let ext = if self.input_kind == Kind::Dff {
            "dff"
        } else {
            "dsf"
        };
        let i = work.path(&format!("{tag}.{ext}"));
        let o = work.path(&format!("{tag}.wav"));
        dsd.write_to(&i, self.input_kind, ctl)?;
        start(&i, &o, None, work, ctl)?;
        let fmt = outformat::audio_format(&o)?;
        *self.last_fmt.lock().unwrap() = Some(fmt);
        let (mut y, fs) = PcmStream::open(&o)?.read_all()?;
        let _ = std::fs::remove_file(&i);
        let _ = std::fs::remove_file(&o);
        same_channels(&self.name, y.len(), dsd.channels())?;
        let shortest = y.iter().map(Vec::len).min().unwrap_or(0);
        whole_output(
            &self.name,
            shortest as f64 / fs as f64,
            dsd.samples() as f64 / dsd.rate as f64,
        )?;
        let g = 10f64.powf(self.gain_db / 20.0);
        if g != 1.0 {
            for ch in &mut y {
                ch.iter_mut().for_each(|v| *v *= g);
            }
        }
        Ok((y, fs))
    }
}

/// Class C CLI device: writes a DSF (`{input}`), runs the command, reads the output DSF/DFF (`{output}`).
pub struct CliDeviceC {
    pub name: String,
    pub command: String,
    pub dsd_rate: u32,
    pub target_rate: u32,
    pub gain_db: f64,
}

impl CliDeviceC {
    pub fn new(
        name: impl Into<String>,
        command: impl Into<String>,
        dsd_rate: u32,
        target_rate: u32,
        gain_db: f64,
    ) -> Self {
        CliDeviceC {
            name: name.into(),
            command: command.into(),
            dsd_rate,
            target_rate,
            gain_db,
        }
    }
}

impl Device for CliDeviceC {
    fn name(&self) -> &str {
        &self.name
    }
    fn dsd_rate(&self) -> u32 {
        self.dsd_rate
    }
    fn klass(&self) -> DeviceClass {
        DeviceClass::C
    }
    fn gain_db(&self) -> f64 {
        self.gain_db
    }
    fn target_rate(&self) -> Option<u32> {
        Some(self.target_rate)
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            run_template(&self.command, i, o, rate, work, ctl)
        };
        self.convert(&start, dsd, tag, work, ctl)
    }
}

impl CliDeviceC {
    /// [`Device::dsd_to_dsd`] with the program started by `start`.
    pub(crate) fn convert(
        &self,
        start: &Start,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let i = work.path(&format!("{tag}-in.dsf"));
        let o = work.path(&format!("{tag}-out.dsf"));
        dsd.write_to(&i, Kind::Dsf, ctl)?;
        start(&i, &o, Some(self.target_rate), work, ctl)?;
        let _ = std::fs::remove_file(&i);
        let f = DsdFile::open(&o)?;
        f.validate()?;
        let want = dsd.samples() as f64 / dsd.rate as f64;
        check_dsd(&self.name, &f, self.target_rate, dsd.channels(), want)?;
        Ok(DsdOut::from_one(f).with_gain_db(self.gain_db))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_or_a_link_that_is_already_there_is_never_used() {
        let base = private_dir(&std::env::temp_dir(), "audioproof-test-", 12).unwrap();
        // no random characters: the candidate path is known, as if another user had guessed it
        let taken = base.path().join("taken");
        std::fs::create_dir(&taken).unwrap();
        let e = private_dir(base.path(), "taken", 0).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        #[cfg(unix)]
        {
            let target = base.path().join("target");
            std::fs::create_dir(&target).unwrap();
            for (link, to) in [
                ("to-folder", &target),
                ("to-nothing", &base.path().join("no")),
            ] {
                std::os::unix::fs::symlink(to, base.path().join(link)).unwrap();
                assert!(private_dir(base.path(), link, 0).is_err(), "{link}");
            }
            assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
            assert!(!base.path().join("no").exists());
        }
        // the same call with a free name works, so the refusals above are about what was there
        assert!(private_dir(base.path(), "free", 0).is_ok());
    }

    #[test]
    fn a_work_folder_is_new_private_and_removed() {
        let base = private_dir(&std::env::temp_dir(), "audioproof-test-", 12).unwrap();
        let (mut a, b) = (
            Work::new(Some(base.path())).unwrap(),
            Work::new(Some(base.path())).unwrap(),
        );
        let (pa, pb) = (a.dir.path().to_path_buf(), b.dir.path().to_path_buf());
        assert_ne!(pa, pb);
        assert!(a.path("x.wav").starts_with(&pa));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in [&pa, &pb] {
                let mode = std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o700, "{}", p.display());
            }
        }
        std::fs::write(a.path("y.wav"), b"x").unwrap();
        drop((a, b));
        assert!(!pa.exists() && !pb.exists());
    }
}

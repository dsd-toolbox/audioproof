//! Analysis of a DSD file itself (port of `fileanalysis.py`): level, dynamic range by the
//! Pleasurize Music Foundation method, and the spectrum of the bitstream with ultrasonic band
//! levels. The file is read and decoded in pieces; memory is bounded by the piece size, not the length.

use crate::control::Control;
use crate::decode::decode_stream;
use crate::dsd::{sha256_path_with, DsdFile};
use crate::error::{Error, Result};
use crate::levels::{db_value, ref_dbfs};
use crate::modulator::DSD_BASE;
use dsd_signal::fft::{rfft, rfftfreq};
use dsd_signal::window::{get_window, Window};
use serde_json::{json, Value};
use std::path::Path;

pub const PCM_RATE: u32 = 44100;
pub const DR_BLOCK_S: f64 = 3.0;
pub const DR_TOP: f64 = 0.2;
/// Decode in chunks of this many seconds. Chunks are also capped at `MAX_CHUNK` bits per channel
/// (the Python caps at 2^26; here 2^24, 16 MB per channel, to hold the peak well under 500 MB).
pub const CHUNK_S: f64 = 20.0;
pub const MAX_CHUNK: usize = 1 << 24;
pub const MAX_WINDOW: usize = 1 << 25;
pub const MARGIN_OUT: usize = 4096;
/// Points of one spectrum segment at DSD64; see `psd_segment` for the other rates.
pub const PSD_NPERSEG: usize = 1 << 16;
/// Kaiser window of the spectrum above DSD64: side lobes more than 200 dB down.
const PSD_KAISER_BETA: f64 = 30.0;
pub const PSD_WINDOW_S: f64 = 5.0;
pub const PSD_MAX_S: f64 = 30.0;
/// Power of a 0 dB SACD sine (amplitude 0.5) in the +-1 bitstream.
pub const REF_POWER: f64 = 0.5 * 0.5 / 2.0;
pub const BANDS: [(&str, f64, Option<f64>); 4] = [
    ("20 Hz to 20 kHz", 20.0, Some(20000.0)),
    ("20 to 50 kHz", 20000.0, Some(50000.0)),
    ("50 to 100 kHz", 50000.0, Some(100000.0)),
    ("above 100 kHz", 100000.0, None),
];

/// Python's `round(x, 2)`: correctly rounded from the exact binary value.
pub fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap()
}

pub fn half_up(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// An amplitude in dB, minus infinity for zero.
pub fn db(x: f64) -> f64 {
    20.0 * x.log10()
}

/// Level and dynamic-range statistics of PCM that arrives in pieces.
pub struct StreamStats {
    n: usize,
    block_s: f64,
    top: f64,
    channels: usize,
    pending: Vec<Vec<f64>>,
    rms: Vec<Vec<f64>>,
    peak: Vec<Vec<f64>>,
    maxabs: Vec<f64>,
    sumsq: Vec<f64>,
    count: usize,
}

impl StreamStats {
    pub fn new(channels: usize, fs: u32, block_s: f64, top: f64) -> Self {
        StreamStats {
            n: (block_s * fs as f64).round_ties_even() as usize,
            block_s,
            top,
            channels,
            pending: vec![vec![]; channels],
            rms: vec![vec![]; channels],
            peak: vec![vec![]; channels],
            maxabs: vec![0.0; channels],
            sumsq: vec![0.0; channels],
            count: 0,
        }
    }

    /// `chunk[channel][sample]`.
    pub fn update(&mut self, chunk: &[Vec<f64>]) {
        if chunk[0].is_empty() {
            return;
        }
        self.count += chunk[0].len();
        for (i, c) in chunk.iter().enumerate() {
            self.maxabs[i] = c.iter().fold(self.maxabs[i], |m, v| m.max(v.abs()));
            self.sumsq[i] += c.iter().map(|v| v * v).sum::<f64>();
            self.pending[i].extend_from_slice(c);
            let full = self.pending[i].len() / self.n;
            for b in 0..full {
                let blk = &self.pending[i][b * self.n..(b + 1) * self.n];
                self.rms[i]
                    .push((2.0 * (blk.iter().map(|v| v * v).sum::<f64>() / self.n as f64)).sqrt());
                self.peak[i].push(blk.iter().fold(0.0f64, |m, v| m.max(v.abs())));
            }
            self.pending[i].drain(..full * self.n);
        }
    }

    /// Per channel, the `(rms, peak)` of every complete 3 s block seen so far.
    pub fn blocks(&self) -> Vec<(&[f64], &[f64])> {
        self.rms
            .iter()
            .zip(&self.peak)
            .map(|(r, p)| (r.as_slice(), p.as_slice()))
            .collect()
    }

    /// The PMF dynamic range of everything seen.
    pub fn dr(&self) -> Result<Value> {
        let nblocks = self.rms[0].len();
        if nblocks < 1 {
            return Err(Error::Invalid(format!(
                "the file is shorter than one {} s block",
                self.block_s
            )));
        }
        let mut per = vec![];
        let mut drs = vec![];
        for (rms, peak) in self.rms.iter().zip(&self.peak) {
            let k = ((self.top * nblocks as f64).ceil() as usize).max(1);
            let mut r = rms.clone();
            r.sort_by(f64::total_cmp);
            r.reverse();
            let top_rms = (r[..k].iter().map(|v| v * v).sum::<f64>() / k as f64).sqrt();
            let mut p = peak.clone();
            p.sort_by(f64::total_cmp);
            p.reverse();
            let p2 = p[if nblocks > 1 { 1 } else { 0 }];
            // silence has no range; sound in one block only has none that is a number, and gives null
            let d = if top_rms > 0.0 {
                db(p2) - db(top_rms)
            } else {
                0.0
            };
            drs.push(d);
            per.push(json!({"dr_db": d, "rms_top_dbfs": db_value(db(top_rms)), "peak2_dbfs": db_value(db(p2))}));
        }
        let mean = drs.iter().sum::<f64>() / drs.len() as f64;
        Ok(
            json!({"method": "Pleasurize Music Foundation DR, audioproof implementation", "blocks": nblocks, "block_s": self.block_s,
                  "top_share": self.top, "channels": per, "dr_db": round2(mean), "dr": mean.is_finite().then(|| half_up(mean))}),
        )
    }

    fn level_of(peak: f64, rms: f64) -> Value {
        let (p, r) = (db(peak), db(rms));
        let rf = ref_dbfs();
        json!({"peak_dbfs": db_value(round2(p)), "rms_dbfs": db_value(round2(r)), "peak_db_sacd": db_value(round2(p - rf)), "rms_db_sacd": db_value(round2(r - rf)), "crest_db": round2(p - r)})
    }

    pub fn levels(&self) -> Vec<Value> {
        (0..self.channels)
            .map(|i| Self::level_of(self.maxabs[i], (self.sumsq[i] / self.count as f64).sqrt()))
            .collect()
    }

    pub fn overall(&self) -> Value {
        let peak = db(self.maxabs.iter().cloned().fold(0.0, f64::max));
        let rms = db((self.sumsq.iter().sum::<f64>() / (self.count * self.channels) as f64).sqrt());
        let rf = ref_dbfs();
        json!({"peak_dbfs": db_value(round2(peak)), "rms_dbfs": db_value(round2(rms)), "peak_db_sacd": db_value(round2(peak - rf)), "rms_db_sacd": db_value(round2(rms - rf))})
    }
}

/// Points and window of one spectrum segment at `rate`.
///
/// The length grows with the rate, so a bin is 43 Hz wide at every rate. At DSD64 the window is Hann, as in the
/// Python version: the shaped noise above 20 kHz is far above what the window leaks. At the higher rates it is a
/// Kaiser window: the noise in 20 to 50 kHz can be near -150 dB at DSD256 and -180 dB at DSD512, and the side lobes
/// of a Hann window (2^16 points) put a loud tone in the audio band into it at about -125 dB.
fn psd_segment(rate: u32) -> (usize, Vec<f64>) {
    let mult = ((rate / DSD_BASE).max(1) as usize).ilog2();
    let n = PSD_NPERSEG << mult;
    let w = if mult == 0 {
        get_window(Window::Hann, n, true)
            .iter()
            .map(|&w| w as f32 as f64)
            .collect()
    } else {
        get_window(Window::Kaiser(PSD_KAISER_BETA), n, true)
    };
    (n, w)
}

/// Mean power spectral density of the bitstream, per channel, from evenly spaced windows, one
/// segment (`psd_segment`) at a time. Returns `(freqs, psd[channel][bin])`.
pub fn spectrum(
    f: &DsdFile,
    ctl: &dyn Control,
    progress: (f64, f64),
) -> Result<(Vec<f64>, Vec<Vec<f64>>)> {
    let (nseg, win) = psd_segment(f.rate);
    let nwin = ((PSD_MAX_S / PSD_WINDOW_S) as usize).max(1);
    let mut wlen = f
        .samples
        .min((PSD_WINDOW_S * f.rate as f64) as usize)
        .min(MAX_WINDOW);
    wlen = wlen.max(f.samples.min(nseg));
    let span = f.samples.saturating_sub(wlen) as f64;
    let mut starts: Vec<usize>;
    // numpy.linspace(0, span, nwin): start + i * step, last = span exactly
    let step = if nwin > 1 {
        span / (nwin - 1) as f64
    } else {
        0.0
    };
    starts = (0..nwin)
        .map(|i| if i == nwin - 1 { span } else { i as f64 * step }.floor() as usize / 8 * 8)
        .collect();
    starts.dedup();
    let scale = 1.0 / (f.rate as f64 * win.iter().map(|w| w * w).sum::<f64>());
    let nbin = nseg / 2 + 1;
    let mut acc = vec![vec![0.0f64; nbin]; f.channels];
    for (si, &s) in starts.iter().enumerate() {
        let k = (wlen / nseg).max(1);
        for (c, acc_c) in acc.iter_mut().enumerate() {
            let mut p = vec![0.0f64; nbin];
            for seg in 0..k {
                if ctl.cancelled() {
                    return Err(Error::Cancelled);
                }
                let bits = f.bits(c, s + seg * nseg, s + (seg + 1) * nseg)?;
                // a file shorter than one segment is padded with zeros (bits() already reads 0 outside the file)
                let x: Vec<f64> = bits
                    .iter()
                    .zip(&win)
                    .map(|(&b, &w)| b as f32 as f64 * w)
                    .collect();
                for (pv, z) in p.iter_mut().zip(rfft(&x, nseg)) {
                    *pv += z.re * z.re + z.im * z.im;
                }
            }
            for (a, pv) in acc_c.iter_mut().zip(&p) {
                let mut v = pv / k as f64 * scale;
                let _ = &mut v;
                *a += v;
            }
        }
        ctl.progress(
            progress.0 + (progress.1 - progress.0) * (si + 1) as f64 / starts.len() as f64,
            "Spectrum",
        );
    }
    let freqs = rfftfreq(nseg, 1.0 / f.rate as f64);
    for ch in acc.iter_mut() {
        for (i, v) in ch.iter_mut().enumerate() {
            if i >= 1 && i < nbin - 1 {
                *v *= 2.0; // one-sided (applied per start in Python, which is the same after summing)
            }
            *v /= starts.len() as f64;
        }
    }
    Ok((freqs, acc))
}

/// Band power in dB relative to a 0 dB SACD sine, per channel.
pub fn band_levels(freqs: &[f64], psd: &[Vec<f64>]) -> Vec<Value> {
    let df = freqs[1] - freqs[0];
    BANDS
        .iter()
        .map(|&(name, lo, hi)| {
            let dbs: Vec<Value> = psd
                .iter()
                .map(|ch| {
                    let p: f64 = freqs
                        .iter()
                        .zip(ch)
                        .filter(|(f, _)| **f >= lo && **f < hi.unwrap_or(f64::INFINITY))
                        .map(|(_, v)| v)
                        .sum::<f64>()
                        * df;
                    db_value(round2(10.0 * (p / REF_POWER).log10()))
                })
                .collect();
            json!({"band": name, "lo_hz": lo, "hi_hz": hi, "db": dbs})
        })
        .collect()
}

fn np_round(x: f64, dec: i32) -> f64 {
    let m = 10f64.powi(dec);
    (x * m).round_ties_even() / m
}

/// Log-spaced points for the plot: dB per Hz relative to a 0 dB SACD sine's power.
pub fn thin_spectrum(freqs: &[f64], psd: &[Vec<f64>]) -> Value {
    let (per_octave, fmin) = (24.0, 20.0);
    let top = (freqs[freqs.len() - 1] / fmin).log2() * per_octave;
    let count = top.ceil() as usize;
    let mut idx: Vec<usize> = (0..count)
        .map(|i| {
            let e = fmin * 2f64.powf(i as f64 / per_octave);
            freqs.partition_point(|&f| f < e)
        })
        .collect();
    idx.dedup();
    idx.retain(|&i| i > 0 && i < freqs.len());
    json!({"f": idx.iter().map(|&i| np_round(freqs[i], 1)).collect::<Vec<_>>(),
           "db": psd.iter().map(|p| idx.iter().map(|&i| np_round(10.0 * (p[i].max(1e-300) / REF_POWER).log10(), 2)).collect::<Vec<_>>()).collect::<Vec<_>>()})
}

/// Decode `f` to 44.1 kHz PCM chunk by chunk and hand each chunk (`[channel][sample]`) to `each`. Each
/// chunk is decoded with a margin of real samples on both sides that is thrown away, so the pieces
/// joined equal decoding the whole file at once. Progress is reported over `range`.
pub fn for_each_decoded(
    f: &DsdFile,
    ctl: &dyn Control,
    range: (f64, f64),
    mut each: impl FnMut(&[Vec<f64>]) -> Result<()>,
) -> Result<()> {
    let d = (f.rate / PCM_RATE) as usize;
    let chunk = d.max(((CHUNK_S * f.rate as f64) as usize).min(MAX_CHUNK) / d * d);
    let margin = MARGIN_OUT * d;
    let mut start = 0;
    while start < f.samples {
        let count = chunk.min(f.samples - start);
        let lm = start.min(margin);
        let rm = (f.samples - start - count).min(margin);
        let want = count.div_ceil(d);
        let mut out = vec![];
        for c in 0..f.channels {
            // per channel, not per chunk: a chunk of many channels takes seconds to decode
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            let bits = f.bits(c, start - lm, start + count + rm)?;
            let n = bits.len();
            let pieces = bits
                .chunks(1 << 20)
                .map(|c| c.to_vec())
                .collect::<Vec<_>>()
                .into_iter();
            let pcm: Vec<f64> = decode_stream(pieces, n, f.rate, PCM_RATE, 20000.0)?
                .flatten()
                .collect();
            out.push(pcm[lm / d..lm / d + want].to_vec());
        }
        each(&out)?;
        start += count;
        ctl.progress(
            range.0 + (range.1 - range.0) * ((start as f64) / f.samples as f64).min(1.0),
            "Decoding to 44.1 kHz PCM",
        );
    }
    Ok(())
}

/// Analyse one DSF or DFF. `ctl.progress(fraction, text)` is called as the work advances and
/// `ctl.cancelled()` is checked before each channel of a chunk, each piece hashed and each spectrum
/// segment. The decoded signal is never held whole.
pub fn analyse_file(
    path: &Path,
    ctl: &dyn Control,
    with_spectrum: bool,
    name: Option<&str>,
) -> Result<Value> {
    let f = DsdFile::open(path)?;
    f.validate()?;
    ctl.progress(0.0, "Reading");
    let mut st = StreamStats::new(f.channels, PCM_RATE, DR_BLOCK_S, DR_TOP);
    for_each_decoded(&f, ctl, (0.05, 0.75), |chunk| {
        st.update(chunk);
        Ok(())
    })?;
    ctl.progress(0.78, "Dynamic range");
    let mut res = json!({
        "kind": "file", "name": name, "sha256": sha256_path_with(path, ctl)?,
        "file": {"format": match f.kind { crate::dsd::Kind::Dsf => "DSF", crate::dsd::Kind::Dff => "DFF" }, "rate": f.rate, "channels": f.channels,
                 "seconds": round2(f.samples as f64 / f.rate as f64)},
        "levels": st.levels(), "level_overall": st.overall(), "pcm_rate": PCM_RATE,
        "not_run": {}, "versions": {"audioproof": env!("CARGO_PKG_VERSION"), "engine": "rust"}});
    match st.dr() {
        Ok(v) => res["dr"] = v,
        Err(e) => {
            res["dr"] = Value::Null;
            res["not_run"]["dr"] = json!(e.to_string());
        }
    }
    if with_spectrum {
        ctl.progress(0.85, "Spectrum");
        let (fr, p) = spectrum(&f, ctl, (0.85, 0.99))?;
        res["bands"] = Value::Array(band_levels(&fr, &p));
        res["spectrum"] = thin_spectrum(&fr, &p);
    }
    ctl.progress(1.0, "Finished");
    Ok(res)
}

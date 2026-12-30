//! The measurements of docs/footprint.md for class A (DSD in, PCM out), class B (PCM in, DSD out),
//! and class C (DSD in, DSD out) devices: a port of `measure.py`. DSD streams stay in temporary DSF
//! files and are decoded a piece at a time so memory stays bounded.

use crate::analyse as an;
use crate::analyse::argmax_abs;
use crate::control::Control;
use crate::decode::{to_rate, to_rate_with};
use crate::device::{failed_soon, Device, DeviceClass, DsdOut, Work};
use crate::dsd::{DsdFile, Kind};
use crate::encodefile::encode_to_file_by;
use crate::error::{Error, Result};
use crate::fileanalysis::round2;
use crate::floor::{self, slice};
use crate::levels::{amp_to_db, db_of, db_value, peak_dbfs, ref_dbfs};
use crate::memory::{is_killed_error, Gate};
use crate::modulator::Modulator;
use crate::onebit;
use crate::outformat;
use crate::repeat::Realisation;
use crate::rng::Pcg64;
use crate::signals as sg;
use crate::stereo;
use crate::stress;
use dsd_signal::conv::{fftconvolve, Mode};
use dsd_signal::fft::{irfft, rfft};
use dsd_signal::fir::firwin_bandpass;
use dsd_signal::linalg::lstsq;
use dsd_signal::window::Window;
use dsd_signal::Complex64;
use serde_json::{json, Map, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const REF_FS: f64 = 352800.0;
pub const REF_NFFT: usize = 1 << 18;
/// Version of the metric definitions in results.json (as in Python).
/// 3: tone levels (fundamental, multitone, J-Test carrier, linearity) in dBFS re the rms of a full-scale sine, as noise is.
/// 4: every figure refers to the level of the input.
/// 5: ringing, filter corners and group delay of class A without the noise of the stream; null where they cannot be read.
pub const ANALYSIS_VERSION: u32 = 5;
pub const DITHER_LSB: f64 = 4.656612873077393e-10; // 2^-31
pub const THIRD_OCTAVE: [f64; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0,
    500.0, 630.0, 800.0, 1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0,
    8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];
pub const EXTRA_HF: [f64; 11] = [
    20500.0, 21000.0, 21500.0, 22000.0, 23000.0, 24000.0, 26000.0, 28000.0, 30000.0, 35000.0,
    40000.0,
];

/// Duration settings of a profile.
#[derive(Clone, Debug)]
pub struct Profile {
    pub seg_s: f64,
    pub step_db: f64,
    pub fr_every: usize,
    pub noise_s: f64,
    pub mt_periods: usize,
    pub imd_s: f64,
    pub hold_s: f64,
    pub jtest_s: f64,
    pub tone_s: f64,
}

impl Profile {
    pub fn named(name: &str) -> Option<Profile> {
        match name {
            "quick" | "gate" => Some(Profile {
                seg_s: 1.5,
                step_db: 6.0,
                fr_every: 2,
                noise_s: 6.0,
                mt_periods: 3,
                imd_s: 2.0,
                hold_s: 5.0,
                jtest_s: 12.0,
                tone_s: 2.0,
            }),
            // for tests: every test of the class B path in a few minutes
            "tiny" => Some(Profile {
                seg_s: 1.0,
                step_db: 30.0,
                fr_every: 8,
                noise_s: 3.0,
                mt_periods: 2,
                imd_s: 1.0,
                hold_s: 2.5,
                jtest_s: 3.0,
                tone_s: 1.0,
            }),
            "full" => Some(Profile {
                seg_s: 2.5,
                step_db: 3.0,
                fr_every: 1,
                noise_s: 15.0,
                mt_periods: 8,
                imd_s: 4.0,
                hold_s: 60.0,
                jtest_s: 24.0,
                tone_s: 4.0,
            }),
            _ => None,
        }
    }
}

/// The tests of a device run, in run order.
pub const STEPS: [&str; 20] = [
    "reference_floor",
    "levels",
    "thdn_freq",
    "frequency_response",
    "impulse",
    "noise",
    "imd",
    "multitone",
    "tone_15k",
    "jtest",
    "polarity",
    "stability",
    "crosstalk",
    "imd_sweep",
    "alias_tones",
    "image_rejection",
    "overload",
    "stress",
    "rate_null",
    "rate_table",
];

/// The tests a profile runs when none are named (the gate profile runs four).
pub fn profile_tests(profile: &str) -> Option<Vec<&'static str>> {
    (profile == "gate").then(|| vec!["reference_floor", "levels", "noise", "alias_tones"])
}

enum Skip {
    /// The test does not exist for this device: another class, an output rate it cannot be made for, or nothing asked.
    NotFor(String),
    /// The test exists, and this device's output could not be measured with it.
    NotRun(String),
    Fail(Error),
}
impl From<Error> for Skip {
    fn from(e: Error) -> Self {
        Skip::Fail(e)
    }
}
type T = std::result::Result<(), Skip>;

pub(crate) fn nfft_for(fs: f64, base: usize) -> usize {
    ((base as f64 * fs / REF_FS).round_ties_even() as usize).max(1 << 12)
}

fn tail(y: &[f64], n: usize) -> &[f64] {
    if y.len() >= n {
        &y[y.len() - n..]
    } else {
        y
    }
}

fn grid_rate(in_rate: u32) -> u32 {
    let mut r = 44100;
    while r < in_rate {
        r *= 2;
    }
    r
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// `(num, den, sp, half)` of the class B impulse and step records.
pub fn grid_layout(in_rate: u32) -> (usize, usize, usize, usize) {
    let g = grid_rate(in_rate) as u64;
    let d = gcd(g, in_rate as u64);
    let (num, den) = ((g / d) as usize, (in_rate as u64 / d) as usize);
    let sp = 8192usize.div_ceil(den) * den;
    (num, den, sp, sp / 2 / den * den)
}

fn f(v: &Value, k: &str) -> f64 {
    db_of(&v[k]).unwrap_or(f64::NAN)
}

pub(crate) fn tpdf(n: usize, rng: &mut Pcg64) -> Vec<f64> {
    let a: Vec<f64> = (0..n).map(|_| rng.random()).collect();
    let b: Vec<f64> = (0..n).map(|_| rng.random()).collect();
    a.iter()
        .zip(&b)
        .map(|(x, y)| (x - y) * DITHER_LSB)
        .collect()
}

fn tone(f0: f64, level: f64, fs: u32, n: usize) -> Vec<f64> {
    sg::sine(f0, level, fs as f64, n, 0.0)
}

pub(crate) fn cfreq(f: f64) -> f64 {
    sg::coherent_freq(f, REF_FS, REF_NFFT)
}

fn tm(x: &[f64], fs: f64, f0: f64, n: usize) -> Value {
    an::tone_metrics(x, fs, f0, n, (20.0, 20000.0), 9, None)
}

/// Plot offset so a coherent tone peaks at its dBFS amplitude (as in `measure.py::_plot_offset_db`).
fn plot_offset_db(n: usize, win: an::Win) -> f64 {
    match win {
        an::Win::Rect => an::SINE_REF_DB,
        an::Win::Bh7 => {
            let w = an::bh7(n);
            let s1: f64 = w.iter().sum();
            let s2: f64 = w.iter().map(|v| v * v).sum();
            10.0 * (n as f64 * s2 / (s1 * s1)).log10() + an::SINE_REF_DB
        }
    }
}

fn spectrum_arrays(
    p: &[f64],
    fs: f64,
    n: usize,
    fmin: f64,
    fmax: Option<f64>,
    win: an::Win,
) -> Value {
    let hi = fmax.unwrap_or(fs / 2.0);
    let off = plot_offset_db(n, win);
    let mut fl = Vec::new();
    let mut pl = Vec::new();
    for (i, &pv) in p.iter().enumerate() {
        let hz = i as f64 * fs / n as f64;
        if hz >= fmin && hz <= hi {
            fl.push(hz);
            pl.push(an::db_drawn(pv) + off);
        }
    }
    if fl.len() > 2000 {
        let k = fl.len().div_ceil(2000);
        // the last group may be smaller; it is drawn as well
        let f2: Vec<f64> = fl
            .chunks(k)
            .map(|c| c.iter().sum::<f64>() / c.len() as f64)
            .collect();
        let p2: Vec<f64> = pl
            .chunks(k)
            .map(|c| c.iter().copied().fold(f64::NEG_INFINITY, f64::max))
            .collect();
        return json!({"f": f2, "db": p2});
    }
    json!({"f": fl, "db": pl})
}

fn spectrum_for_plot(y: &[f64], fs: f64, n: usize, fmin: f64, fmax: Option<f64>) -> Value {
    let p = an::power_spectrum(y, n, an::Win::Bh7);
    spectrum_arrays(&p, fs, n, fmin, fmax, an::Win::Bh7)
}

/// Power-average a spectrum in log-spaced buckets (`measure.py::_thin`).
fn thin_log(f: &[f64], p_db: &[f64], per_octave: f64, f_min: f64) -> (Vec<f64>, Vec<f64>) {
    let mut fk = Vec::new();
    let mut pk = Vec::new();
    for (&hz, &d) in f.iter().zip(p_db) {
        if hz > 0.0 {
            fk.push(hz);
            pk.push(10f64.powf(d / 10.0));
        }
    }
    if fk.is_empty() {
        return (vec![], vec![]);
    }
    let lo = f_min.max(fk[0]);
    let hi = fk[fk.len() - 1];
    let nb = ((hi / lo).log2().max(0.0) * per_octave) as usize + 2;
    let ratio = (hi / lo).powf(1.0 / (nb - 1).max(1) as f64);
    let edges: Vec<f64> = (0..nb).map(|i| lo * ratio.powi(i as i32)).collect();
    let mut out_f = Vec::new();
    let mut out_p = Vec::new();
    let mut cur_idx = usize::MAX;
    let mut sum_log_f = 0.0;
    let mut sum_p = 0.0;
    let mut cnt = 0usize;
    let flush = |of: &mut Vec<f64>, op: &mut Vec<f64>, slf: f64, sp: f64, c: usize| {
        if c > 0 {
            of.push((slf / c as f64).exp());
            op.push(10.0 * (sp / c as f64).max(1e-300).log10());
        }
    };
    for (&hz, &pw) in fk.iter().zip(&pk) {
        let idx = edges.partition_point(|&e| e < hz);
        if idx != cur_idx {
            flush(&mut out_f, &mut out_p, sum_log_f, sum_p, cnt);
            cur_idx = idx;
            sum_log_f = 0.0;
            sum_p = 0.0;
            cnt = 0;
        }
        sum_log_f += hz.ln();
        sum_p += pw;
        cnt += 1;
    }
    flush(&mut out_f, &mut out_p, sum_log_f, sum_p, cnt);
    (out_f, out_p)
}

/// Fit a straight line `y = slope * x + intercept` (ordinary least squares).
fn polyfit1(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    let mx = x.iter().sum::<f64>() / n;
    let my = y.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for (&xi, &yi) in x.iter().zip(y) {
        let dx = xi - mx;
        num += dx * (yi - my);
        den += dx * dx;
    }
    let slope = if den > 0.0 { num / den } else { 0.0 };
    (slope, my - slope * mx)
}

/// Unwrap phase in radians (`numpy.unwrap`).
fn unwrap(ph: &[f64]) -> Vec<f64> {
    let mut out = ph.to_vec();
    for i in 1..out.len() {
        let mut d = out[i] - out[i - 1];
        while d > PI {
            d -= 2.0 * PI;
        }
        while d < -PI {
            d += 2.0 * PI;
        }
        out[i] = out[i - 1] + d;
    }
    out
}

/// Median of a slice.
fn median_f64(vals: &[f64]) -> f64 {
    let mut v = vals.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n == 0 {
        f64::NAN
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// Encode `x[channel][sample]` at `fs` through the reference modulator into a temporary DsdOut.
fn ref_encode_dsd(
    x: &[Vec<f64>],
    fs: u32,
    dsd_rate: u32,
    modulator: Modulator,
    tag: &str,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<(DsdOut, Value)> {
    let mut files = Vec::with_capacity(x.len());
    let mut last_info = None;
    for (i, c) in x.iter().enumerate() {
        let path = work.path(&format!("{tag}-ref-{i}.dsf"));
        let n = c.len();
        let src = move || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
            Box::new(c.chunks(1 << 16).map(|p| p.to_vec()))
        };
        last_info = Some(encode_to_file_by(
            modulator,
            &src,
            n,
            fs,
            dsd_rate,
            None,
            1.0,
            Kind::Dsf,
            &path,
            ctl,
        )?);
        files.push(DsdFile::open(&path)?);
    }
    let info = last_info.unwrap();
    let meta = json!({"ntf": info.ntf, "order": info.order, "hinf": info.hinf, "fallbacks": info.fallbacks, "overload": info.overload_samples});
    Ok((DsdOut::from_mono(files), meta))
}

/// Below this a noise figure is digital silence: the figures of a chain with a modulator in it stay above -250 dBFS.
const SILENCE_DBFS: f64 = -250.0;

/// A hold with THD+N at or below this is not called broken for being worse than the hold at 0 dB SACD. It is the limit `modcheck`
/// has for the peak level. A sound modulator needs it: ours reads -176 dB at 0 dB SACD and -145 dB at the peak level at DSD128.
const SOUND_THDN_DB: f64 = -125.0;

/// Mark every level of a hold as stable or not (`is_stable`). A loop that clipping keeps bounded can be broken without ever giving
/// 28 equal bits, so its sound counts as well: THD+N at the start or the end that is above -40 dB, or more than 20 dB worse
/// than at the level `base` and above [`SOUND_THDN_DB`], is not stable. A figure that is missing is not stable either.
fn judge_stability(levels: &mut Map<String, Value>, base: &str) {
    let worst = |s: &Value| -> f64 {
        ["thdn_start_db", "thdn_end_db"]
            .iter()
            .map(|k| db_of(&s[*k]).unwrap_or(f64::INFINITY))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let limit = levels
        .get(base)
        .map_or(-40.0, |s| (worst(s) + 20.0).clamp(SOUND_THDN_DB, -40.0));
    for s in levels.values_mut() {
        let stable = s["saturated"].as_bool() == Some(false) && worst(s) <= limit;
        s["is_stable"] = json!(stable);
    }
}

/// The audio band of a record at 44.1 or 48 kHz, and how many samples of the record one of its samples stands for.
pub(crate) fn audio_band(y: &[f64], fs: u32) -> Result<(Vec<f64>, usize)> {
    let base = if fs % 44_100 == 0 { 44_100 } else { 48_000 };
    if fs <= base || fs % base != 0 {
        return Ok((y.to_vec(), 1));
    }
    Ok((to_rate(y, fs, base, 20_000.0)?, (fs / base) as usize))
}

/// The sample at which one impulse in a record comes out, looked for from sample `from` on, and whether it points up.
///
/// The noise a modulator shapes above the audio band can be louder than the impulse (seen at DSD64), and its highest peak lies
/// anywhere. So the impulse is found, and its sign read, in the audio band alone. Its place there is good to a fraction of a
/// sample; of the record itself only the two samples on either side are looked at.
pub(crate) fn impulse_peak(y: &[f64], fs: u32, from: usize) -> Result<(usize, bool)> {
    let (audio, m) = audio_band(y, fs)?;
    let first = from / m;
    let near = first + argmax_abs(audio.get(first..).unwrap_or(&[]));
    if m == 1 {
        return Ok((near, audio.get(near).is_some_and(|v| *v > 0.0)));
    }
    // the band-limited curve between the samples of the audio band
    let at = |i: usize| -> f64 {
        let t = i as f64 / m as f64;
        (near.saturating_sub(32)..(near + 33).min(audio.len()))
            .map(|k| {
                let d = t - k as f64;
                let sinc = if d == 0.0 {
                    1.0
                } else {
                    (PI * d).sin() / (PI * d)
                };
                audio[k] * sinc * (0.5 + 0.5 * (PI * d / 34.0).cos())
            })
            .sum()
    };
    let (lo, hi) = (
        (near.saturating_sub(1) * m).max(from),
        ((near + 1) * m + 1).min(y.len()),
    );
    let (mut best, mut top) = (lo, 0.0f64);
    for i in lo..hi {
        let v = at(i);
        if v.abs() > top.abs() {
            (best, top) = (i, v);
        }
    }
    let start = best.saturating_sub(2).max(from);
    let fine = start + argmax_abs(y.get(start..(best + 3).min(y.len())).unwrap_or(&[]));
    Ok((fine, top > 0.0))
}

/// (DSD rate, PCM rate a class B device reads) to the level of the device there in dB (what is left after a declared gain), or why it
/// cannot be read.
type Levels = Arc<Mutex<HashMap<(u32, u32), std::result::Result<f64, String>>>>;

/// The level of a 1 kHz tone at 0 dB SACD at the end of a record, against the input, or why it cannot be read.
fn read_level(y: &[f64], fs: u32, f: f64) -> std::result::Result<f64, String> {
    let n = nfft_for(fs as f64, REF_NFFT);
    let y = tail(y, n);
    if y.len() < n {
        return Err("the output is too short to read the level of the converter".into());
    }
    let t = tm(y, fs as f64, f, n);
    let level = t["fundamental_dbfs"].as_f64().map(|v| v - ref_dbfs());
    // noise alone has some energy at 1 kHz too, but no tone that stands above the rest
    let stands_out = t["sinad_db"].as_f64().is_some_and(|v| v > 20.0);
    level
        .filter(|l| l.is_finite() && *l > LOWEST_LEVEL_DB && stands_out)
        .ok_or_else(|| {
            "the 1 kHz tone at 0 dB SACD is not in the output at a level that can be read, so no figure can be given".into()
        })
}

/// The lowest level of the 1 kHz tone, against the input, at which a device is still measured.
const LOWEST_LEVEL_DB: f64 = -40.0;

/// A run through a class A, B, or C device.
pub struct Chain<'a> {
    dev: &'a dyn Device,
    in_rate: u32,
    dsd_rate: u32,
    pub(crate) work: Work,
    ctl: &'a dyn Control,
    /// Which draw of the test signals goes through the device.
    pub(crate) real: Realisation,
    /// The device delay, measured once for all tests of a run.
    lat: SharedDelay,
    /// The level of the device at each pair of rates, measured once for all tests of a run.
    levels: Levels,
    pub ntf: Map<String, Value>,
    /// The PCM rate a class A device wrote for DSD at its main rate; the rate table asks for others.
    out_rate: Option<u32>,
}

impl<'a> Chain<'a> {
    pub fn new(dev: &'a dyn Device, in_rate: u32, ctl: &'a dyn Control) -> Result<Self> {
        Ok(Chain {
            dev,
            in_rate,
            dsd_rate: dev.dsd_rate(),
            work: Work::new(None)?,
            ctl,
            real: Realisation(0),
            lat: Arc::default(),
            levels: Levels::default(),
            ntf: Map::new(),
            out_rate: None,
        })
    }

    pub fn dsd_rate(&self) -> u32 {
        self.dsd_rate
    }

    fn is_dsd_in(&self) -> bool {
        self.dev.klass().is_dsd_in()
    }

    /// `x` with the record start of this realisation: dithered silence in front, which [`Self::run`] and
    /// [`Self::run_segments`] cut from the answer again.
    fn led<'x>(&self, x: &'x [Vec<f64>], rate: u32) -> Cow<'x, [Vec<f64>]> {
        let lead = self.real.lead(rate);
        if lead == 0 {
            return Cow::Borrowed(x);
        }
        let quiet = tpdf(lead, &mut Pcg64::seed(self.real.seed(13)));
        Cow::Owned(x.iter().map(|c| [&quiet[..], &c[..]].concat()).collect())
    }

    /// DSD through a class A or C device. The DSD a class C device wrote is decoded by the reference decoder at
    /// `decode_rate`.
    fn play_dsd(
        &mut self,
        dsd: &DsdOut,
        tag: &str,
        decode_rate: u32,
        passband: f64,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        if self.dev.klass() != DeviceClass::C {
            let (y, fs) = self.dev.dsd_to_pcm(dsd, tag, &mut self.work, self.ctl)?;
            if dsd.rate == self.dev.dsd_rate() {
                self.out_rate = Some(fs);
            }
            return Ok((y, fs));
        }
        let out = self.dev.dsd_to_dsd(dsd, tag, &mut self.work, self.ctl)?;
        let mut ys = Vec::with_capacity(out.channels());
        for c in 0..out.channels() {
            ys.push(out.decode(c, decode_rate, passband, self.ctl)?);
        }
        Ok((ys, decode_rate))
    }

    /// A DSF file as it is through a class A device: the first channel of the answer with the level the device gives it, and its rate.
    /// The file is deleted.
    fn play_file(&mut self, p: &Path, tag: &str) -> Result<(Vec<f64>, u32)> {
        let dsd = DsdOut::from_one(DsdFile::open(p)?);
        let (ys, fs) = self.play_dsd(&dsd, tag, REF_FS as u32, 20000.0)?;
        let y = ys.into_iter().next();
        Ok((
            y.ok_or_else(|| Error::Format("the output has no channel".into()))?,
            fs,
        ))
    }

    /// PCM `x[channel]` at `in_rate` through the device (and reference modulator for A/C, or reference decoder for B).
    /// The DSD in the answer is what the device got for class A and C, and what it wrote for class B; the lead of a later
    /// record start is still in it.
    ///
    /// Everything that comes back is referred to the level of the input: the level of the device is measured first and taken out.
    /// A converter that turns the level down turns its noise, its aliases and its images down as well, and looked better for it.
    pub fn run(
        &mut self,
        x: &[Vec<f64>],
        tag: &str,
        in_rate: Option<u32>,
        decode_rate: u32,
        passband: f64,
    ) -> Result<(Vec<Vec<f64>>, u32, DsdOut)> {
        let level = self.level_at(in_rate.unwrap_or(self.in_rate))?;
        let (mut ys, fs, mut dsd) = self.run_raw(x, tag, in_rate, decode_rate, passband)?;
        refer(&mut ys, level);
        if !self.is_dsd_in() {
            dsd.add_gain_db(-level);
        }
        Ok((ys, fs, dsd))
    }

    /// The level of the device at the present DSD rate, in dB: a 1 kHz tone at 0 dB SACD, what comes out against what went in.
    /// A gain that was declared for the device is taken out of it already, so this is the deviation from the declaration.
    pub fn level(&mut self) -> Result<f64> {
        self.level_at(self.in_rate)
    }

    /// [`Self::level`] for PCM at the rate `ir`. Only a class B device reads PCM; the others are fed by the reference modulator.
    pub(crate) fn level_at(&mut self, ir: u32) -> Result<f64> {
        let ir = if self.is_dsd_in() { self.in_rate } else { ir };
        let key = (self.dsd_rate, ir);
        let shared = self.levels.clone();
        let mut known = shared.lock().unwrap(); // a second test that needs it waits for the first
        if let Some(l) = known.get(&key) {
            return l.clone().map_err(Error::Invalid);
        }
        let f = cfreq(1000.0);
        let x = self
            .real
            .tone(f, ref_dbfs(), ir, (1.6 * ir as f64) as usize);
        let tag = format!("level_{}_{ir}", self.dsd_rate);
        let (y, fs, _) = match self.run_raw(&[x], &tag, Some(ir), REF_FS as u32, 20000.0) {
            Ok(r) => r,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                // a converter that hangs or crashes here is not started, and waited for, again by every test
                let e = e.to_string();
                known.insert(key, Err(e.clone()));
                return Err(Error::Invalid(e));
            }
        };
        let found = read_level(y.first().map_or(&[][..], |y| y), fs, f);
        known.insert(key, found.clone());
        found.map_err(Error::Invalid)
    }

    /// Does the device convert two channels? Asked when it did not convert one.
    fn takes_stereo(&mut self) -> Result<bool> {
        let ir = self.in_rate;
        let f = cfreq(1000.0);
        let x = tone(f, ref_dbfs(), ir, (1.6 * ir as f64) as usize);
        let two = [x.clone(), x];
        match self.run_raw(&two, "two_channels", None, REF_FS as u32, 20000.0) {
            Ok((ys, fs, _)) => Ok(ys.len() == 2 && ys.iter().all(|y| read_level(y, fs, f).is_ok())),
            Err(Error::Cancelled) => Err(Error::Cancelled),
            Err(_) => Ok(false),
        }
    }

    /// [`Self::run`] with the level as the device wrote it.
    fn run_raw(
        &mut self,
        x: &[Vec<f64>],
        tag: &str,
        in_rate: Option<u32>,
        decode_rate: u32,
        passband: f64,
    ) -> Result<(Vec<Vec<f64>>, u32, DsdOut)> {
        let r = in_rate.unwrap_or(self.in_rate);
        let x = self.led(x, r);
        let (mut ys, fs, dsd) = match self.dev.klass() {
            DeviceClass::A | DeviceClass::C => {
                let modulator = self.dev.modulator();
                let (dsd, info) = ref_encode_dsd(
                    &x,
                    r,
                    self.dsd_rate,
                    modulator,
                    tag,
                    &mut self.work,
                    self.ctl,
                )?;
                self.ntf.insert(tag.to_string(), info);
                let (y, fs) = self.play_dsd(&dsd, tag, decode_rate, passband)?;
                (y, fs, dsd)
            }
            DeviceClass::B => {
                let out =
                    self.dev
                        .pcm_to_dsd_at(self.dsd_rate, &x, r, tag, &mut self.work, self.ctl)?;
                let mut ys = vec![];
                for c in 0..out.channels() {
                    ys.push(out.decode(c, decode_rate, passband, self.ctl)?);
                }
                (ys, decode_rate, out)
            }
        };
        let lead = self.real.lead(fs);
        for y in &mut ys {
            y.drain(..lead.min(y.len()));
        }
        Ok((ys, fs, dsd))
    }

    /// Mono PCM through the device, keeping only the given output ranges `(from, to, keep_last)` of the decoded record.
    pub fn run_segments(
        &mut self,
        x: &[f64],
        tag: &str,
        decode_rate: u32,
        segs: &[(usize, usize, usize)],
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        if self.is_dsd_in() {
            let (mut ys, fs, _) = self.run(&[x.to_vec()], tag, None, decode_rate, 20000.0)?;
            let y = ys.remove(0);
            let sc = fs as f64 / decode_rate as f64;
            let out = segs
                .iter()
                .map(|&(a, b, k)| {
                    let lo = ((a as f64 * sc) as usize).min(y.len());
                    let hi = ((b as f64 * sc) as usize).min(y.len());
                    let keep_from = hi
                        .saturating_sub(if k == usize::MAX {
                            hi
                        } else {
                            // up, as the number that is needed is rounded: at 48 kHz it does not divide evenly
                            (k as f64 * sc).ceil() as usize
                        })
                        .max(lo);
                    y[keep_from..hi].to_vec()
                })
                .collect();
            return Ok((out, fs));
        }
        let level = self.level()?;
        let x = [x.to_vec()];
        let x = self.led(&x, self.in_rate);
        let out = self
            .dev
            .pcm_to_dsd(&x, self.in_rate, tag, &mut self.work, self.ctl)?;
        let lead = self.real.lead(decode_rate);
        let segs: Vec<(usize, usize, usize)> = segs
            .iter()
            .map(|&(a, b, k)| (a + lead, b + lead, k))
            .collect();
        let mut v = out.decode_segments(0, decode_rate, 20000.0, &segs, self.ctl)?;
        refer(&mut v, level);
        Ok((v, decode_rate))
    }

    pub fn run1(
        &mut self,
        x: &[f64],
        tag: &str,
        in_rate: Option<u32>,
        decode_rate: u32,
    ) -> Result<(Vec<f64>, u32, DsdOut)> {
        let (mut y, fs, o) = self.run(&[x.to_vec()], tag, in_rate, decode_rate, 20000.0)?;
        Ok((y.remove(0), fs, o))
    }

    /// The device delay in seconds: the peak of one impulse in dithered silence.
    pub fn latency(&mut self) -> Result<f64> {
        Ok(self.delay_and_rate()?.0)
    }

    /// The delay, and the rate the device writes. A test that finds the delay known has played nothing yet, so its own `out_rate`
    /// can be empty.
    fn delay_and_rate(&mut self) -> Result<(f64, u32)> {
        let shared = self.lat.clone();
        let mut known = shared.lock().unwrap(); // a second test that needs it waits for the first
        if let Some(k) = *known {
            return Ok(k);
        }
        let ir = self.in_rate;
        let (n, at) = ((1.2 * ir as f64) as usize, (0.3 * ir as f64) as usize);
        let mut x = tpdf(n, &mut Pcg64::seed(self.real.seed(5)));
        x[at] += 10f64.powf(ref_dbfs() / 20.0);
        let (mut y, fs, _) = self.run_raw(&[x], "latency", None, REF_FS as u32, 20000.0)?;
        let y = y.remove(0);
        let k0 = (0.1 * fs as f64) as usize;
        let (best, _) = impulse_peak(&y, fs, k0)?;
        // the highest value of noise is some five times its rms; one impulse in dithered silence is hundreds of times higher
        let (audio, m) = audio_band(&y, fs)?;
        let audio = &audio[(k0 / m).min(audio.len())..];
        let rms = (audio.iter().map(|v| v * v).sum::<f64>() / audio.len().max(1) as f64).sqrt();
        let top = audio.iter().fold(0.0f64, |t, v| t.max(v.abs()));
        if top.is_nan() || top <= 20.0 * rms {
            return Err(Error::Invalid(
                "the test impulse is not in the output: the delay cannot be read".into(),
            ));
        }
        let l = best as f64 / fs as f64 - at as f64 / ir as f64;
        *known = Some((l, fs));
        Ok((l, fs))
    }
}

/// Take the level of the device out of its output.
fn refer(ys: &mut [Vec<f64>], level_db: f64) {
    let g = 10f64.powf(-level_db / 20.0);
    ys.iter_mut().flatten().for_each(|v| *v *= g);
}

/// The delay of the device in seconds and the rate of the output it was read from, for all tests of a run.
type SharedDelay = Arc<Mutex<Option<(f64, u32)>>>;

/// The floor of each modulator design (DSD rate, order, gain, input rate), made once for all tests of a run.
pub(crate) type DesignFloors =
    Arc<Mutex<HashMap<(u32, usize, u64, u32), Arc<Mutex<Option<Value>>>>>>;

struct Ctx<'a, 'b> {
    ch: &'b mut Chain<'a>,
    dev: &'a dyn Device,
    prof: &'b Profile,
    in_rate: u32,
    ctl: &'a dyn Control,
    m: Map<String, Value>,
    plots: Map<String, Value>,
    notes: Vec<String>,
    df_cache: DesignFloors,
}

impl Ctx<'_, '_> {
    fn is_a(&self) -> bool {
        self.dev.klass().is_dsd_in()
    }

    fn attach_design(&mut self, tag: &str, row: &mut Value) -> Result<()> {
        if !self.is_a() {
            return Ok(());
        }
        let Some(info) = self.ch.ntf.get(tag).cloned() else {
            return Ok(());
        };
        let order = info["order"].as_u64().unwrap_or(8) as usize;
        let hinf = info["hinf"].as_f64().unwrap_or(1.45);
        let rate = self.ch.dsd_rate();
        let key = (rate, order, hinf.to_bits(), self.in_rate);
        let slot = self
            .df_cache
            .lock()
            .unwrap()
            .entry(key)
            .or_default()
            .clone();
        let mut slot = slot.lock().unwrap(); // the same design at work in another test: wait for its result
        let df = match &*slot {
            Some(v) => v.clone(),
            None => {
                let (ir, used) = (self.in_rate, self.dev.reference());
                // the loop that looks ahead takes longer, and its runs differ by less
                let runs = match used.modulator {
                    Modulator::Usual => floor::DESIGN_FLOOR_RUNS,
                    Modulator::LookAhead => floor::DESIGN_FLOOR_RUNS / 2,
                };
                let v = floor::design_floor_with(rate, order, hinf, ir, runs, used, self.ctl)?;
                slot.insert(v).clone()
            }
        };
        row["design"] = info["ntf"].clone();
        row["design_floor"] = df;
        if info["overload"].as_u64().unwrap_or(0) > 0 {
            self.notes.push(format!("The reference modulator overloaded on the {} stimulus even at {}: that row is not valid.", tag.replace('_', " "), info["ntf"].as_str().unwrap_or("")));
        }
        Ok(())
    }

    fn levels(&mut self) -> T {
        let (ir, prof) = (self.in_rate, self.prof.clone());
        let f_tone = cfreq(1000.0);
        let real = self.ch.real;
        let (start, stop, step) = (ref_dbfs(), -126.0 - 0.2, -prof.step_db);
        let delta = (start + step) - start;
        let len = ((stop - start) / step).ceil().max(0.0) as usize;
        let seg = (prof.seg_s * ir as f64) as usize;
        let (mut x, mut marks) = (vec![], vec![]);
        for i in 0..len {
            let l = start + i as f64 * delta;
            x.extend(real.tone(f_tone, l, ir, seg));
            marks.push((l, i * seg, (i + 1) * seg));
        }
        let fs = REF_FS as u32;
        let fsf = fs as f64;
        let scale = fsf / ir as f64;
        let n = nfft_for(fsf, REF_NFFT);
        let at = |v: usize| (v as f64 * scale) as usize;
        // the -60 dB step is read whole (three windows), every other step by its last n samples: only those are kept
        let lowi0 = {
            let mut best = (0, f64::MAX);
            for (i, m) in marks.iter().enumerate() {
                let d = (m.0 - (ref_dbfs() - 60.0)).abs();
                if d < best.1 {
                    best = (i, d);
                }
            }
            best.0
        };
        let segs: Vec<(usize, usize, usize)> = marks
            .iter()
            .enumerate()
            .map(|(i, &(_, a, b))| (at(a), at(b), if i == lowi0 { usize::MAX } else { n }))
            .collect();
        let (kept, fs) = self.ch.run_segments(&x, "levels", fs, &segs)?;
        let fsf = fs as f64;
        let n = nfft_for(fsf, REF_NFFT);
        drop(x);
        let mut rows: Vec<Value> = vec![];
        for (&(l, _, _), seg) in marks.iter().zip(&kept) {
            let sy = tail(seg, n);
            let mut m = tm(sy, fsf, f_tone, n);
            m["level_dbfs"] = json!(l);
            m["error_db"] = db_value(f(&m, "fundamental_dbfs") - l);
            rows.push(m);
        }
        let (ypk, fspk, _) = self.ch.run1(
            &real.tone(f_tone, peak_dbfs(), ir, seg),
            "levels_peak",
            None,
            REF_FS as u32,
        )?;
        let npk = nfft_for(fspk as f64, REF_NFFT);
        let mut pk = tm(tail(&ypk, npk), fspk as f64, f_tone, npk);
        pk["level_dbfs"] = json!(peak_dbfs());
        pk["error_db"] = db_value(f(&pk, "fundamental_dbfs") - peak_dbfs());
        let first_closest = |target: f64| -> usize {
            let mut best = (0, f64::MAX);
            for (i, r) in rows.iter().enumerate() {
                let d = (f(r, "level_dbfs") - target).abs();
                if d < best.1 {
                    best = (i, d);
                }
            }
            best.0
        };
        let refi = first_closest(ref_dbfs());
        let rf = &rows[refi];
        let mut rows_all = Vec::with_capacity(rows.len() + 1);
        rows_all.push(pk.clone());
        rows_all.extend(rows.iter().cloned());
        self.plots.insert(
            "levels".into(),
            json!({
                "level": rows_all.iter().map(|r| r["level_dbfs"].clone()).collect::<Vec<_>>(),
                "thdn_db": rows_all.iter().map(|r| r["thdn_db"].clone()).collect::<Vec<_>>(),
                "thd_db": rows_all.iter().map(|r| r["thd_db"].clone()).collect::<Vec<_>>(),
                "error_db": rows_all.iter().map(|r| r["error_db"].clone()).collect::<Vec<_>>(),
                "thdn_a_db": rows_all.iter().map(|r| r["thdn_a_db"].clone()).collect::<Vec<_>>(),
            }),
        );
        let pick = |v: &Value, ks: &[&str]| -> Value {
            Value::Object(ks.iter().map(|k| (k.to_string(), v[*k].clone())).collect())
        };
        self.m.insert(
            "tone_0dbsacd".into(),
            pick(
                rf,
                &[
                    "thd_db",
                    "thdn_db",
                    "thdn_a_db",
                    "sinad_db",
                    "thd_percent",
                    "thdn_percent",
                    "largest_harmonic",
                ],
            ),
        );
        let mut tpk = pick(&pk, &["thd_db", "thdn_db", "sinad_db"]);
        self.attach_design("levels_peak", &mut tpk)?;
        self.m.insert("tone_peak".into(), tpk);
        self.m
            .insert("gain_error_db".into(), json!(self.ch.level()?));
        let lowi = first_closest(ref_dbfs() - 60.0);
        let mut dr = an::dynamic_range_windows(&kept[lowi], fsf, f_tone, n, 3, (20.0, 20000.0));
        self.plots.insert(
            "spectrum_1k".into(),
            spectrum_for_plot(tail(&kept[0], n), fsf, n, 10.0, None),
        );
        if dr["dr_spread_flag"] == json!(true) {
            self.notes.push(format!("The -60 dB step gave dynamic-range figures that differ by {:.1} dB between windows of one run (A-weighted). The device's low-level noise may depend on its recent history, so a single figure can differ between runs; the headline is the last window.", f(&dr, "dr_spread_db")));
            let lead = (0.5 * ir as f64) as usize;
            let r = (0.05 * ir as f64) as usize;
            let mut t = real.tone(f_tone, ref_dbfs() - 60.0, ir, seg);
            for (k, v) in t.iter_mut().take(r).enumerate() {
                *v *= 0.5 - 0.5 * (PI * k as f64 / r as f64).cos();
            }
            let mut xi = vec![0.0; lead];
            xi.extend(t);
            let (yi, fsi, _) = self
                .ch
                .run1(&xi, "levels_60db_isolated", None, REF_FS as u32)?;
            let iso = an::dynamic_range(tail(&yi, n), fsi as f64, f_tone, n, (20.0, 20000.0));
            self.notes.push(format!("A separate -60 dB tone, ramped in from silence, gave {:.1} dB (A-weighted) without the steps before it; it is reported as dynamic_range.isolated and the headline is unchanged.", f(&iso, "dr_a_db")));
            dr["isolated"] = iso;
        }
        self.m.insert("dynamic_range".into(), dr);
        let mut lowest = Value::Null;
        for r in &rows {
            if f(r, "error_db").abs() > 0.5 {
                break;
            }
            lowest = r["level_dbfs"].clone();
        }
        let mut err_at = Map::new();
        for r in std::iter::once(&pk).chain(rows.iter()) {
            let l = f(r, "level_dbfs") as i64; // int() truncates toward zero
            if [-6, -66, -90, -102, -114, -126].contains(&l) {
                err_at.insert(l.to_string(), r["error_db"].clone());
            }
        }
        self.m.insert(
            "linearity".into(),
            json!({"lowest_level_within_0p5_db": lowest, "error_at": err_at}),
        );
        // the figures above stay in the result; the test counts as failed
        match self.m["dynamic_range"]["not_measured"].as_str() {
            Some(why) => Err(Skip::Fail(Error::Invalid(why.to_string()))),
            None => Ok(()),
        }
    }

    fn thdn_freq(&mut self) -> T {
        let ir = self.in_rate;
        let fl = [20.0, 100.0, 1000.0, 5000.0, 10000.0, 15000.0, 20000.0];
        let seg = (self.prof.seg_s * ir as f64) as usize;
        let mut x = vec![];
        for &fq in &fl {
            x.extend(tone(cfreq(fq), ref_dbfs(), ir, seg));
        }
        let (y, fs, _) = self.ch.run1(&x, "thdn_freq", None, REF_FS as u32)?;
        let fsf = fs as f64;
        let n = nfft_for(fsf, REF_NFFT);
        let sc = fsf / ir as f64;
        let (mut thdn, mut wide, mut bound, mut thdn_vec) =
            (Map::new(), Map::new(), Map::new(), Vec::new());
        for (i, &fq) in fl.iter().enumerate() {
            let sy = tail(
                &y[(i as f64 * seg as f64 * sc) as usize
                    ..((i + 1) as f64 * seg as f64 * sc) as usize],
                n,
            );
            let m = an::tone_metrics(sy, fsf, cfreq(fq), n, (20.0, 20000.0), 9, Some(80000.0));
            let k = format!("{}", fq as i64);
            thdn_vec.push(m["thdn_db"].clone());
            thdn.insert(k.clone(), m["thdn_db"].clone());
            wide.insert(
                k.clone(),
                m.get("thd_wide_db").cloned().unwrap_or(Value::Null),
            );
            bound.insert(
                k,
                m.get("thd_wide_bound_db").cloned().unwrap_or(Value::Null),
            );
        }
        self.plots
            .insert("thdn_freq".into(), json!({"f": fl, "thdn_db": thdn_vec}));
        thdn.insert("bandwidth".into(), json!("20 Hz to 20 kHz"));
        wide.insert("note".into(), json!("harmonics 2 to 9 below 80 kHz or 0.45 x the output rate, counted when 10 dB above the local noise (None: none found; the bound is then 'no worse than'); the 20 kHz band cannot see the harmonics of tones at 10 kHz and above"));
        self.m
            .insert("thdn_vs_frequency".into(), Value::Object(thdn));
        self.m
            .insert("thd_wide_vs_frequency".into(), Value::Object(wide));
        self.m
            .insert("thd_wide_vs_frequency_bound".into(), Value::Object(bound));
        Ok(())
    }

    fn fr(&mut self, profile_quick: bool) -> T {
        let ir = self.in_rate;
        let mut freqs: Vec<f64> = THIRD_OCTAVE
            .iter()
            .step_by(self.prof.fr_every)
            .cloned()
            .collect();
        freqs.extend(EXTRA_HF.iter().filter(|&&v| v < ir as f64 / 2.0));
        if self.is_a() {
            freqs.retain(|&v| v < 22050.0 * 0.99);
        }
        freqs.push(1000.0);
        freqs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        freqs.dedup();
        let seg = 2 * nfft_for(ir as f64, REF_NFFT);
        let mut x = vec![];
        for &fq in &freqs {
            x.extend(tone(cfreq(fq), ref_dbfs(), ir, seg));
        }
        let fs = REF_FS as u32;
        let fsf = fs as f64;
        let n = nfft_for(fsf, REF_NFFT);
        let sc = fsf / ir as f64;
        let segs: Vec<(usize, usize, usize)> = (0..freqs.len())
            .map(|i| {
                (
                    (i as f64 * seg as f64 * sc) as usize,
                    ((i + 1) as f64 * seg as f64 * sc) as usize,
                    n,
                )
            })
            .collect();
        let (kept, fs) = self.ch.run_segments(&x, "fr", fs, &segs)?;
        let fsf = fs as f64;
        let n = nfft_for(fsf, REF_NFFT);
        drop(x);
        let mut lv = vec![];
        for (&fq, sy) in freqs.iter().zip(&kept) {
            let sy = tail(sy, n);
            let fc = cfreq(fq);
            let p = an::power_spectrum(sy, n, an::Win::Bh7);
            let k = an::tone_bin(fc, n, fsf);
            lv.push(an::db_drawn(an::lobe_power(
                &p,
                k,
                an::LOBE.min(1.max(k.saturating_sub(1))),
            )));
        }
        let i1k = freqs.iter().position(|&v| v == 1000.0).unwrap();
        let mag: Vec<f64> = lv.iter().map(|v| v - lv[i1k]).collect();
        self.plots
            .insert("fr".into(), json!({"f": freqs, "mag_db": mag}));
        let mut r = an::response_metrics(&freqs, &mag, 1000.0, (20.0, 20000.0));
        r["method"] = json!(if profile_quick {
            "stepped coherent tones (reduced)"
        } else {
            "stepped coherent tones"
        });
        r["tones"] = json!(freqs.len());
        self.m.insert("frequency_response".into(), r);
        Ok(())
    }

    fn latency_s(&mut self) -> Result<f64> {
        let lat = self.ch.latency()?;
        if !self.m.contains_key("latency") {
            self.m.insert("latency".into(), json!({"seconds": lat, "method": "peak of a single impulse in dithered silence, searched from 0.1 s on"}));
            if lat.abs() >= 1e-4 {
                self.notes.push(format!("The device delays its output by {:.2} ms. The impulse, step, overload and polarity tests are shifted by it, so their results do not depend on it.", lat * 1000.0));
            }
        }
        Ok(lat)
    }

    fn impulse(&mut self, not_run: &mut Map<String, Value>) -> T {
        let a_mode = self.is_a();
        let ir = self.in_rate;
        let lat = self.latency_s()?;
        if self.ch.dev.klass() == DeviceClass::A {
            self.one_bit(lat, not_run)?;
            return self.step_response(lat, 1, 1);
        }
        let rin = if a_mode { REF_FS as u32 } else { ir };
        let unit_rate = if a_mode { REF_FS as u32 } else { grid_rate(ir) };
        let (num, den, sp, half) = if a_mode {
            (1, 1, 8192, 4096)
        } else {
            grid_layout(ir)
        };
        let nj = 64;
        let mut x = vec![0.0; sp * (nj + 1)];
        let mut ts = vec![];
        for j in 0..nj {
            let o = if a_mode { j % 8 } else { 0 };
            let pos = half + j * sp + o;
            x[pos] = 10f64.powf(ref_dbfs() / 20.0);
            if j > 0 {
                assert!(pos * num % den == 0);
                ts.push((pos * num / den, o));
            }
        }
        let (y, fs, _) = self.ch.run1(&x, "impulse", Some(rin), unit_rate)?;
        if unit_rate % fs != 0 {
            not_run.insert("impulse".into(), json!(format!("output rate {fs} Hz is not on the 44.1 kHz grid: the impulse, filter and group-delay measurements interleave the output samples on a 352.8 kHz grid (resample the device output to 44.1, 88.2, 176.4 or 352.8 kHz)")));
        } else {
            self.impulse_response(&y, fs, &ts, unit_rate, lat);
        }
        self.step_response(lat, num, den)
    }

    /// Class A: from single bits turned round in the DSD, see [`crate::onebit`].
    fn one_bit(&mut self, lat: f64, not_run: &mut Map<String, Value>) -> T {
        let (dsd, fs) = (self.ch.dsd_rate, self.ch.delay_and_rate()?.1);
        let plan = match onebit::Plan::new(dsd, fs) {
            Ok(p) => p,
            Err(e) => {
                not_run.insert("impulse".into(), json!(e.to_string()));
                return Ok(());
            }
        };
        let [a, b] = ["onebit_plain", "onebit_turned"]
            .map(|t| (self.ch.work.path(&format!("{t}_in.dsf")), t));
        let bits = plan.write(&a.0, &b.0, self.ctl)?;
        let (plain, fa) = self.ch.play_file(&a.0, a.1)?;
        let (turned, fb) = self.ch.play_file(&b.0, b.1)?;
        if (fa, fb) != (fs, fs) {
            not_run.insert(
                "impulse".into(),
                json!(format!(
                    "the output rate changes from run to run: {fs}, {fa} and {fb} Hz"
                )),
            );
            return Ok(());
        }
        let r = match onebit::response(&plan, &bits, &plain, &turned, lat) {
            Ok(r) => r,
            Err(e) => {
                not_run.insert("impulse".into(), json!(e.to_string()));
                return Ok(());
            }
        };
        let gain: f64 = r.h.iter().sum();
        let h: Vec<f64> = r.h.iter().map(|v| v / gain).collect();
        let floor = r.floor_db();
        let per_sample = r.fs / fs as f64;
        // one place for the ringing at each level that is above the floor
        let at = |db: f64| {
            let m = an::impulse_metrics(&h, r.fs, db);
            let bits = |k: &str| f(&m, k) / per_sample;
            (floor <= db).then(|| {
                json!({"below_db": db, "pre_samples": bits("pre_ringing_samples"), "post_samples": bits("post_ringing_samples"),
                       "pre_ms": m["pre_ringing_ms"], "post_ms": m["post_ringing_ms"]})
            })
        };
        let ringing: Vec<Value> = [-60.0, -80.0, -100.0].into_iter().filter_map(at).collect();
        let m = an::impulse_metrics(&h, r.fs, floor.max(-60.0));
        let ok = floor <= -60.0;
        let figure = |v: Value| if ok { v } else { Value::Null };
        let mut im = json!({
            "measurable": ok, "floor_used_db": db_value(floor), "output_rate": fs,
            "method": "single bits turned round in a DSD stream, on the grid of the DSD rate",
            "ringing": ringing,
            "pre_ringing_samples": figure(json!(f(&m, "pre_ringing_samples") / per_sample)),
            "post_ringing_samples": figure(json!(f(&m, "post_ringing_samples") / per_sample)),
        });
        for k in [
            "pre_ringing_ms",
            "post_ringing_ms",
            "pre_energy_fraction",
            "symmetry",
            "filter_type",
        ] {
            im[k] = figure(m[k].clone());
        }
        if !ok {
            im["not_measurable_reason"] = json!(format!("the output is too noisy: the response to a single bit can be read down to {floor:.0} dB only, and -60 dB are needed"));
        }
        let center = h
            .iter()
            .enumerate()
            .fold(
                (0, 0.0f64),
                |b, (i, v)| if v.abs() > b.1 { (i, v.abs()) } else { b },
            )
            .0;
        if ok {
            self.plots.insert(
                "impulse".into(),
                json!({"fs": r.fs, "h": h, "center": center, "output_rate": fs}),
            );
        }
        self.m.insert("impulse".into(), im);
        self.filter_figures(&h, r.fs, fs, true, ok, r.response_floor_db());
        Ok(())
    }

    fn impulse_response(
        &mut self,
        y: &[f64],
        fs: u32,
        ts: &[(usize, usize)],
        unit_rate: u32,
        lat: f64,
    ) {
        let a_mode = self.is_a();
        let r = (unit_rate / fs) as isize;
        let dly = (lat * fs as f64).round_ties_even() as isize;
        let span = 256.max(4096 / r);
        let size = (2 * span * r) as usize;
        let (mut acc, mut cnt) = (vec![0.0; size], vec![0.0; size]);
        for &(t, o) in ts {
            let o = o as isize;
            let m0 = (t as isize - o) / r + dly;
            if m0 - span < 0 || m0 + span > y.len() as isize {
                continue;
            }
            for m in m0 - span..m0 + span {
                let k = (m - m0) * r - o + span * r;
                if k >= 0 && (k as usize) < size {
                    acc[k as usize] += y[m as usize];
                    cnt[k as usize] += 1.0;
                }
            }
        }
        let a = 10f64.powf(ref_dbfs() / 20.0);
        let h: Vec<f64> = acc
            .iter()
            .zip(&cnt)
            .map(|(s, c)| if *c > 0.0 { s / c } else { 0.0 } / a)
            .collect();
        let h = h[16..h.len() - 16].to_vec();
        let fs_eff = unit_rate as f64;
        let center = h
            .iter()
            .enumerate()
            .fold(
                (0, 0.0f64),
                |b, (i, &v)| if v.abs() > b.1 { (i, v.abs()) } else { b },
            )
            .0;
        self.plots.insert(
            "impulse".into(),
            json!({"fs": fs_eff, "h": h, "center": center, "output_rate": fs}),
        );
        let mut im = an::impulse_metrics(&h, fs_eff, -60.0);
        im["output_rate"] = json!(fs);
        let ok = f(&im, "floor_used_db") <= -60.0 + 1e-6;
        im["measurable"] = json!(ok);
        if !ok {
            im["not_measurable_reason"] = json!(format!("the noise of the DSD stream in this record is above the -60 dB threshold ({:.0} dB), so the filter cannot be read at this output rate", f(&im, "floor_used_db")));
        }
        if !a_mode {
            self.notes.push("The impulse, step, filter and group-delay measurements of a modulator include the reference decoder's own filter, so they describe the reference decoder, not the device. They are kept in results.json under reference_decoder_only and are not shown in the report tables or plots.".into());
        }
        im["method"] = json!(if a_mode && r > 1 {
            "samples of eight alignments interleaved at 352.8 kHz"
        } else {
            "output samples"
        });
        if !ok {
            for k in [
                "pre_ringing_samples",
                "post_ringing_samples",
                "pre_ringing_ms",
                "post_ringing_ms",
                "pre_energy_fraction",
                "symmetry",
                "filter_type",
            ] {
                im[k] = Value::Null;
            }
            self.plots.remove("impulse");
        }
        self.m.insert("impulse".into(), im);
        self.filter_figures(&h, fs_eff, fs, a_mode, ok, f64::NAN);
    }

    /// Corners and group delay from an impulse response `h`. When it could not be read (`ok` is false) there is no figure and no
    /// plot: what the noise says about them looks like a figure and is none.
    fn filter_figures(
        &mut self,
        h: &[f64],
        fs_eff: f64,
        fs: u32,
        a_mode: bool,
        ok: bool,
        floor_db: f64,
    ) {
        let n = if fs_eff > 1e6 { 1 << 20 } else { 1 << 17 };
        let (fr, mag, _) = an::response_from_impulse(h, fs_eff, n);
        let r1k = an::interp(1000.0, &fr, &mag);
        let rel: Vec<f64> = mag.iter().map(|v| v - r1k).collect();
        let first_below = |th: f64, from: f64| -> Value {
            // a corner below what the measurement can show is not one
            if !ok || floor_db > -th {
                return Value::Null;
            }
            fr.iter()
                .zip(&rel)
                .find(|(f, r)| **f > from && **r < -th)
                .map_or(Value::Null, |(f, _)| json!(f))
        };
        let fsum = json!({
            "measurable": ok,
            "minus_0p1_db_hz": first_below(0.1, 15000.0),
            "minus_3_db_hz": first_below(3.0, 15000.0),
            "minus_60_db_hz": first_below(60.0, 15000.0),
            "output_nyquist_hz": if a_mode { json!(fs as f64 / 2.0) } else { Value::Null },
            "stopband_edge_hz": if a_mode { json!(fs as f64 - 20000.0) } else { Value::Null },
        });
        self.m.insert("filter_summary".into(), fsum);
        if !ok {
            self.m.insert(
                "group_delay_us".into(),
                json!({"at_1k": null, "at_10k": null, "at_20k": null, "measurable": false}),
            );
            return;
        }
        let top = fr
            .iter()
            .position(|f| *f > REF_FS / 2.0)
            .unwrap_or(fr.len());
        let (fl, ml) = thin_log(&fr[1..top], &mag[1..top], 24.0, 10.0);
        self.plots
            .insert("filter".into(), json!({"f": fl, "mag_db": ml}));
        let (f2, gd) = an::group_delay_us(h, fs_eff, n);
        let gd_pts: Vec<(f64, f64)> = f2
            .iter()
            .zip(&gd)
            .filter(|(f, _)| **f > 20.0 && **f < 20000.0)
            .map(|(&f, &g)| (f, g))
            .collect();
        let step_g = (gd_pts.len() / 800).max(1);
        let fg: Vec<f64> = gd_pts.iter().step_by(step_g).map(|p| p.0).collect();
        let gg: Vec<f64> = gd_pts.iter().step_by(step_g).map(|p| p.1).collect();
        self.plots
            .insert("group_delay".into(), json!({"f": fg, "gd_us": gg}));
        let gdm = json!({"at_1k": an::interp(1000.0, &f2, &gd), "at_10k": an::interp(10000.0, &f2, &gd), "at_20k": an::interp(20000.0, &f2, &gd), "measurable": true});
        self.m.insert("group_delay_us".into(), gdm);
    }

    fn step_response(&mut self, lat: f64, num: usize, den: usize) -> T {
        let ir = self.in_rate;
        // a class A device gives its own output rate, so the 44.1 kHz grid of the class B path does not apply
        let (num, den) = if self.is_a() { (1, 1) } else { (num, den) };
        let per = 16384usize.div_ceil(2 * den) * 2 * den;
        let hi = 10f64.powf(ref_dbfs() / 20.0);
        let mut one = vec![0.0; per / 2];
        one.extend(vec![hi; per / 2]);
        let sx: Vec<f64> = (0..9).flat_map(|_| one.clone()).collect();
        let dec_r = if self.is_a() {
            REF_FS as u32
        } else {
            grid_rate(ir)
        };
        let (ys, fs2, _) = self.ch.run1(&sx, "step", None, dec_r)?;
        let fs2f = fs2 as f64;
        let (pre, post) = (400usize, (0.01 * fs2f) as usize);
        let dly = (lat * fs2f).round_ties_even() as isize;
        let a_mode = self.is_a();
        let edges: Vec<isize> = (1..9)
            .map(|i| {
                let at = per / 2 + i * per;
                let out = if a_mode {
                    (at as f64 * (fs2f / ir as f64)) as usize
                } else {
                    at * num / den
                };
                out as isize + dly
            })
            .filter(|&c| c - pre as isize >= 0 && c + post as isize <= ys.len() as isize)
            .collect();
        if edges.is_empty() {
            return Err(Skip::NotRun(
                "the device delay is longer than the step record".into(),
            ));
        }
        let mut sy = vec![0.0; pre + post];
        for &c in &edges {
            for (k, v) in sy.iter_mut().enumerate() {
                *v += ys[c as usize - pre + k];
            }
        }
        let sy: Vec<f64> = sy.iter().map(|v| v / edges.len() as f64 / hi).collect();
        self.plots
            .insert("step".into(), json!({"fs": fs2, "s": sy, "center": pre}));
        let mut st = an::step_metrics(&sy[pre - 20..], fs2f);
        st["note"] = json!(format!("average of {} rising edges", edges.len()));
        self.m.insert("step".into(), st);
        Ok(())
    }

    /// A noise figure below [`SILENCE_DBFS`] is right for a device that answers with exact silence, as a good decoder does
    /// on the idle pattern. It is also what a signal that never reached the device looks like, so the result says it.
    fn flag_silence(&mut self) {
        let silent = self
            .m
            .get("noise_idle_pattern_a_weighted_dbfs")
            .and_then(db_of)
            .filter(|v| *v < SILENCE_DBFS);
        if let Some(v) = silent {
            self.notes.push(format!("The DSD idle pattern read {v:.0} dBFS (A-weighted). That is digital silence, below any noise the arithmetic can show, and says nothing about the device's noise floor."));
        }
    }

    fn noise(&mut self) -> T {
        let a_mode = self.is_a();
        let ir = self.in_rate;
        let n_in = (self.prof.noise_s * ir as f64) as usize;
        let x = tpdf(n_in, &mut Pcg64::seed(self.ch.real.seed(7)));
        let (y, fs, out) = self.ch.run1(&x, "noise", None, REF_FS as u32)?;
        let fsf = fs as f64;
        self.m.insert("noise_input".into(), json!(if a_mode {
            "32-bit-level TPDF-dithered silence (about -194.85 dBFS over 20 kHz, below every converter here) through the reference modulator"
        } else {
            "32-bit-level TPDF-dithered silence (about -194.85 dBFS over 20 kHz, below every converter here)"
        }));
        self.m.insert("noise_reference".into(), json!("dBFS re the rms of a full-scale sine (AES17, ASR); a full-scale square would read +3 dB"));
        if a_mode {
            // DSD idle pattern (repeating 0x69)
            let nb = (self.prof.noise_s * self.ch.dsd_rate() as f64) as usize / 8;
            let path = self.ch.work.path("noise_idle.dsf");
            let mut w =
                crate::dsd::DsdWriter::create(&path, Kind::Dsf, 1, self.ch.dsd_rate(), nb * 8)?;
            let byte_bits: Vec<i8> = (0..8)
                .map(|b| if (0x69 >> (7 - b)) & 1 == 1 { 1 } else { -1 })
                .collect();
            let block: Vec<i8> = byte_bits.iter().copied().cycle().take(1 << 16).collect();
            let mut left = nb * 8;
            while left > 0 {
                let take = left.min(block.len());
                w.write(&[&block[..take]])?;
                left -= take;
            }
            w.finish()?;
            let idle = DsdOut::from_one(DsdFile::open(&path)?);
            let (mut yi, fi) = self
                .ch
                .play_dsd(&idle, "noise_idle", REF_FS as u32, 20000.0)?;
            refer(&mut yi, self.ch.level()?);
            let nif = ((1u64 << 18) as f64 * fi as f64 / REF_FS) as usize;
            let (oi, _, _) = an::noise_floor(
                &yi[0][(0.5 * fi as f64) as usize..],
                fi as f64,
                nif.max(1 << 12),
                4,
                &[(20.0, 20000.0), (20000.0, 40000.0), (40000.0, 96000.0)],
            );
            self.m.insert(
                "noise_idle_pattern_a_weighted_dbfs".into(),
                oi["a_weighted_dbfs"].clone(),
            );
        }
        self.flag_silence();
        let y = &y[(0.5 * fsf) as usize..];
        let mut n = if y.len() as f64 > (1u64 << 20) as f64 * 4.5 * fsf / REF_FS {
            1usize << 20
        } else {
            1 << 18
        };
        n = ((n as f64 * fsf / REF_FS) as usize).max(1 << 12);
        let (o, fr, p) = an::noise_floor(
            y,
            fsf,
            n,
            8,
            &[(20.0, 20000.0), (20000.0, 40000.0), (40000.0, 96000.0)],
        );
        self.m.insert("noise".into(), o);
        self.m.insert("dc".into(), an::dc_offset(y));
        let pd_db: Vec<f64> = p[1..]
            .iter()
            .map(|&v| an::db_drawn(v / (fsf / n as f64)) + an::SINE_REF_DB)
            .collect();
        let (fl, pl) = thin_log(&fr[1..], &pd_db, 48.0, 10.0);
        // the noise of the 24-bit words a decoder writes, at the level of the input like the rest; DSD has no words
        let ref24 = if self.dev.klass() == DeviceClass::A {
            let written = self.ch.level()? - self.dev.gain_db();
            Some(an::db(2f64.powi(-46) / 4.0 / (fsf / 2.0)) + an::SINE_REF_DB - written)
        } else {
            None
        };
        self.plots.insert(
            "noise".into(),
            json!({"f": fl, "dbfs_hz": pl, "fs": fs, "ref_24bit_tpdf": ref24}),
        );
        if !a_mode {
            let rate = out.rate;
            let ur = if rate <= 2822400 { 705600 } else { 1411200 };
            let yu = out.decode(0, ur, 20000.0, self.ctl)?;
            drop(out);
            let yu = &yu[(0.5 * ur as f64) as usize..];
            let nu = 1usize << 18;
            self.m.insert(
                "ultrasonic".into(),
                an::ultrasonic_peak(yu, ur as f64, nu, 8, 20000.0, None, &an::ULTRASONIC_BANDS),
            );
            let (ou, fu, pu) = an::noise_floor(
                yu,
                ur as f64,
                nu,
                8,
                &[
                    (20.0, 20000.0),
                    (20000.0, 40000.0),
                    (40000.0, 96000.0),
                    (96000.0, 192000.0),
                ],
            );
            self.m.insert("noise_wide".into(), ou["bands"].clone());
            let pud_db: Vec<f64> = pu[1..]
                .iter()
                .map(|&v| an::db_drawn(v / (ur as f64 / nu as f64)) + an::SINE_REF_DB)
                .collect();
            let (flu, plu) = thin_log(&fu[1..], &pud_db, 48.0, 10.0);
            self.plots.insert(
                "noise_wide".into(),
                json!({"f": flu, "dbfs_hz": plu, "decode_rate": ur}),
            );
            let (yz, fz, _) = self
                .ch
                .run1(&vec![0.0; n_in], "noise_zero", None, REF_FS as u32)?;
            let (oz, _, _) = an::noise_floor(
                &yz[(0.5 * fz as f64) as usize..],
                fz as f64,
                n,
                4,
                &[(20.0, 20000.0), (20000.0, 40000.0), (40000.0, 96000.0)],
            );
            self.m
                .insert("noise_zero_input".into(), oz["a_weighted_dbfs"].clone());
        } else {
            self.notes
                .push("Ultrasonic noise is limited by the device output rate.".into());
        }
        Ok(())
    }

    fn imd(&mut self) -> T {
        let ir = self.in_rate;
        let n_in = (self.prof.imd_s * ir as f64) as usize;
        let (f1, f2) = (cfreq(60.0), cfreq(7000.0));
        let t: Vec<f64> = (0..n_in).map(|k| k as f64 / ir as f64).collect();
        let real = self.ch.real;
        let ph = |f0: f64| real.phase(f0, ir as f64);
        let a = 10f64.powf(ref_dbfs() / 20.0);
        let (p1, p2) = (ph(f1), ph(f2));
        let x: Vec<f64> = t
            .iter()
            .map(|&t| {
                (4.0 * (2.0 * PI * f1 * t + p1).sin() + (2.0 * PI * f2 * t + p2).sin()) / 5.0 * a
            })
            .collect();
        let (y, fs, _) = self.ch.run1(&x, "imd_smpte", None, REF_FS as u32)?;
        let n = nfft_for(fs as f64, REF_NFFT);
        self.m.insert(
            "imd_smpte".into(),
            an::imd_smpte(tail(&y, n), fs as f64, n, f1, f2, 4),
        );
        self.plots.insert(
            "imd_smpte".into(),
            spectrum_for_plot(tail(&y, n), fs as f64, n, 10.0, Some(20000.0)),
        );
        let (g1, g2) = (cfreq(19000.0), cfreq(20000.0));
        let (p1, p2) = (ph(g1), ph(g2));
        let x: Vec<f64> = t
            .iter()
            .map(|&t| ((2.0 * PI * g1 * t + p1).sin() + (2.0 * PI * g2 * t + p2).sin()) / 2.0 * a)
            .collect();
        let (y, fs, _) = self.ch.run1(&x, "imd_ccif", None, REF_FS as u32)?;
        self.m.insert(
            "imd_ccif".into(),
            an::imd_ccif(tail(&y, n), fs as f64, n, g1, g2),
        );
        let fmax = if fs < 100000 {
            fs as f64 / 2.0
        } else {
            40000.0
        };
        self.plots.insert(
            "imd_ccif".into(),
            spectrum_for_plot(tail(&y, n), fs as f64, n, 10.0, Some(fmax)),
        );
        Ok(())
    }

    fn multitone(&mut self) -> T {
        let ir = self.in_rate;
        let periods = self.prof.mt_periods;
        let delay = self.ch.real.multitone_delay(ir as f64);
        let (x1, _, bins) = sg::multitone_delayed(ref_dbfs(), None, Some(ir as f64), delay);
        let mut x = vec![0.0; ir as usize];
        for _ in 0..periods + 2 {
            x.extend_from_slice(&x1);
        }
        let (mut y, mut fs, _) = if self.is_a() {
            self.ch.run1(&x, "multitone", None, REF_FS as u32)?
        } else {
            self.ch
                .run(&[x], "multitone", None, 44100, 21500.0)
                .map(|(mut y, fs, o)| (y.remove(0), fs, o))?
        };
        let out_fs = fs;
        let n_exact = (1u64 << 20) as f64 * fs as f64 / REF_FS;
        if (n_exact - n_exact.round()).abs() > 1e-6 || ((1u64 << 20) * fs as u64) % 352800 != 0 {
            return Err(Skip::NotRun(format!("output rate {fs} Hz is not on the 44.1 kHz grid: the multitone period is not a whole number of samples (resample the device output to 44.1, 88.2, 176.4 or 352.8 kHz)")));
        }
        if self.is_a() && fs != 44100 {
            y = to_rate_with(&y, fs, 44100, 21500.0, self.dev.stop_band())?;
            fs = 44100;
        }
        let fsf = fs as f64;
        let n = ((1u64 << 20) as f64 * fsf / REF_FS).round() as usize;
        let y = &y[(1.0 * fsf) as usize + n..];
        let mut r = an::multitone_metrics(y, fsf, n, &bins, periods, None, 20000.0);
        let strip = |v: &Value| -> Value {
            Value::Object(
                v.as_object()
                    .unwrap()
                    .iter()
                    .filter(|(k, _)| *k != "per_tone_snr_db")
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            )
        };
        let headline = strip(&r["averaged"]);
        let avg1 = strip(&r["avg1"]);
        let _ = r.take();
        let navg = periods.min((y.len() / n).max(1));
        let mut acc = vec![0.0; n / 2 + 1];
        for i in 0..navg {
            let p = an::power_spectrum(&y[i * n..], n, an::Win::Rect);
            for (a, b) in acc.iter_mut().zip(p) {
                *a += b;
            }
        }
        for a in &mut acc {
            *a /= navg as f64;
        }
        let mut pmt = spectrum_arrays(&acc, fsf, n, 10.0, Some(22050.0), an::Win::Rect);
        pmt["tone_f"] = json!(bins
            .iter()
            .map(|&b| b as f64 * fsf / n as f64)
            .collect::<Vec<_>>());
        pmt["tone_db"] = json!(bins
            .iter()
            .map(|&b| an::db_drawn(acc[b]) + an::SINE_REF_DB)
            .collect::<Vec<_>>());
        self.plots.insert("multitone".into(), pmt);
        self.m.insert("multitone".into(), json!({"headline": headline, "avg1": avg1, "averages": periods, "output_rate": out_fs, "analysis_rate": fs,
            "range_note": "tones and residual up to 20 kHz; rectangular window on whole periods; every record decimated to 44.1 kHz first"}));
        Ok(())
    }

    fn tone15(&mut self) -> T {
        let ir = self.in_rate;
        let n_in = (self.prof.tone_s * ir as f64) as usize;
        let f15 = cfreq(15000.0);
        let (y, fs, _) =
            self.ch
                .run1(&tone(f15, -12.0, ir, n_in), "tone15", None, REF_FS as u32)?;
        let n = nfft_for(fs as f64, REF_NFFT);
        self.m.insert(
            "tone_15k".into(),
            an::spur_report(tail(&y, n), fs as f64, f15, n, -100.0),
        );
        self.plots.insert(
            "tone_15k".into(),
            spectrum_for_plot(tail(&y, n), fs as f64, n, 10.0, None),
        );
        Ok(())
    }

    fn jtest(&mut self) -> T {
        let n_in = (self.prof.jtest_s * 44100.0) as usize;
        let x = sg::jtest(n_in, 24, -3.0);
        let (y, fs, _) = self.ch.run1(&x, "jtest", Some(44100), REF_FS as u32)?;
        let y = &y[(0.5 * fs as f64) as usize..];
        let n = nfft_for(fs as f64, REF_NFFT);
        let mut jm = an::jtest_metrics(y, fs as f64, n, 3, 24, Some(44100.0), 6.0, -3.0);
        self.attach_design("jtest", &mut jm)?;
        self.m.insert("jtest".into(), jm);
        self.plots.insert(
            "jtest".into(),
            spectrum_for_plot(&y[..n.min(y.len())], fs as f64, n, 9000.0, Some(13000.0)),
        );
        Ok(())
    }

    fn polarity(&mut self) -> T {
        let ir = self.in_rate;
        let lat = self.latency_s()?;
        let p = sg::polarity_pulse(32768, ref_dbfs());
        let (y, fs, _) = self.ch.run1(&p, "polarity", None, REF_FS as u32)?;
        // read in the audio band: ultrasonic noise can be louder than the pulse
        let (y, m) = audio_band(&y, fs)?;
        let fs = fs as f64 / m as f64;
        let sc = fs / ir as f64;
        let c = ((p.len() / 2) as f64 * sc + (lat * fs).round_ties_even()) as isize;
        let seg = slice(&y, c - 200, c + 200 + (20.0 * sc) as isize);
        if c < 200 || seg.is_empty() {
            return Err(Skip::NotRun(format!(
                "the device delay read as {:.0} ms, outside the test signal",
                lat * 1000.0
            )));
        }
        self.m.insert(
            "polarity".into(),
            json!(an::polarity(seg, &p[p.len() / 2 - 4..p.len() / 2 + 14])),
        );
        Ok(())
    }

    /// The hold: three long tones, each modulated to a file and scanned from it a piece at a time; only the first and last
    /// stretch are decoded. Nothing of the hold is kept in memory.
    fn stability(&mut self) -> T {
        if self.is_a() {
            return Err(Skip::NotFor("class B only".into()));
        }
        let ir = self.in_rate;
        let hold = (self.prof.hold_s * ir as f64) as usize;
        let mut out = Map::new();
        for (f0, lv, label) in [
            (1000.0, ref_dbfs(), "0 dB SACD"),
            (1000.0, peak_dbfs(), "+3.1 dB SACD (peak)"),
            (20000.0, peak_dbfs(), "20 kHz at peak"),
        ] {
            let fc = cfreq(f0);
            let x = tone(fc, lv, ir, hold);
            let o = self
                .ch
                .dev
                .pcm_to_dsd(&[x], ir, "stability", &mut self.ch.work, self.ctl)?;
            let rate = o.rate as usize;
            let mut scan = an::StabilityScan::with_rows(28, rate);
            let start = (0.5 * rate as f64) as usize;
            o.for_each_piece(0, start, o.samples(), self.ctl, |b| scan.feed(b))?;
            let mut s = scan.report().map_err(Skip::Fail)?;
            let d = ((1u64 << 18) as f64 / REF_FS * rate as f64) as usize;
            let reach = d + (1 << 22);
            let y0 = o.decode_range(
                0,
                start,
                (start + reach).min(o.samples()),
                REF_FS as u32,
                20000.0,
                self.ctl,
            )?;
            let y1 = o.decode_range(
                0,
                o.samples().saturating_sub(reach),
                o.samples(),
                REF_FS as u32,
                20000.0,
                self.ctl,
            )?;
            let n = REF_NFFT;
            let m0 = tm(slice(&y0, 5000, 5000 + n as isize), REF_FS, fc, n);
            let m1 = tm(slice(&y1, -(n as isize) - 5000, -5000), REF_FS, fc, n);
            s["thdn_start_db"] = m0["thdn_db"].clone();
            s["thdn_end_db"] = m1["thdn_db"].clone();
            s["thdn_drift_db"] = json!(f(&m1, "thdn_db") - f(&m0, "thdn_db"));
            out.insert(label.into(), s);
            if f0 == 1000.0 && lv == peak_dbfs() {
                let (top, bottom, mean) = scan.rows();
                if !top.is_empty() {
                    self.plots.insert("density".into(), json!({"t": (0..top.len()).collect::<Vec<_>>(), "max": top, "min": bottom, "mean": mean}));
                }
            }
        }
        judge_stability(&mut out, "0 dB SACD");
        self.m.insert(
            "stability".into(),
            json!({"hold_s": self.prof.hold_s, "levels": out}),
        );
        Ok(())
    }

    /// What the two channels of the output have to do with each other, see [`stereo`].
    fn channels(&mut self) -> Result<Value> {
        let x = stereo::check_signal(self.in_rate);
        let (ys, fs, _) = self
            .ch
            .run_raw(&x, "channels", None, REF_FS as u32, 20000.0)?;
        stereo::check_outputs(&ys, fs)
    }

    /// Crosstalk and match of two channels, and before it the check that they are the right ones. A fault there fails the test.
    fn crosstalk(&mut self) -> T {
        let mut check = self.channels()?;
        let problem = stereo::problem(&check);
        if check["order"] != "as_given" {
            // the figures would compare the wrong channels
            self.m.insert("channels".into(), check);
            return Err(Error::Invalid(problem.unwrap_or_default()).into());
        }
        let ir = self.in_rate;
        let seg = (self.prof.seg_s * ir as f64) as usize + (0.8 * ir as f64) as usize;
        let mut rng = Pcg64::seed(11);
        let mut out = Map::new();
        for fq in [1000.0, 10000.0] {
            let f0 = cfreq(fq);
            let tn = tone(f0, ref_dbfs(), ir, seg);
            let quiet = tpdf(seg, &mut rng);
            let (y, fs, _) = self.ch.run(
                &[tn.clone(), quiet.clone()],
                &format!("crosstalk_{}_l", fq as i64),
                None,
                REF_FS as u32,
                20000.0,
            )?;
            let n = nfft_for(fs as f64, REF_NFFT);
            let (ld, rs) = (tail(&y[0], n).to_vec(), tail(&y[1], n).to_vec());
            let (y2, fs2, _) = self.ch.run(
                &[quiet.clone(), tn.clone()],
                &format!("crosstalk_{}_r", fq as i64),
                None,
                REF_FS as u32,
                20000.0,
            )?;
            let (rd, ls) = (tail(&y2[1], n).to_vec(), tail(&y2[0], n).to_vec());
            let (both, fs3, _) = self.ch.run(
                &[tn.clone(), tn],
                &format!("match_{}", fq as i64),
                None,
                REF_FS as u32,
                20000.0,
            )?;
            if fq == 1000.0 {
                // true: no dither, or the same one in both channels
                check["same_output_for_same_input"] = json!(both[0] == both[1]);
            }
            let bm = an::channel_match(tail(&both[0], n), tail(&both[1], n), fs3 as f64, f0, n);
            out.insert(format!("{}", fq as i64), json!({"left_to_right_db": db_value(an::crosstalk(&ld, &rs, fs as f64, f0, n)), "right_to_left_db": db_value(an::crosstalk(&rd, &ls, fs2 as f64, f0, n)),
                "gain_diff_db": bm["gain_diff_db"], "phase_diff_deg": bm["phase_diff_deg"]}));
        }
        self.m.insert("crosstalk".into(), Value::Object(out));
        self.m.insert("channels".into(), check);
        problem.map_or(Ok(()), |p| Err(Error::Invalid(p).into()))
    }

    fn imd_sweep(&mut self) -> T {
        let ir = self.in_rate;
        let n_in = (self.prof.imd_s * ir as f64) as usize + (0.8 * ir as f64) as usize;
        let t: Vec<f64> = (0..n_in).map(|k| k as f64 / ir as f64).collect();
        let a = 10f64.powf(ref_dbfs() / 20.0);
        let centres = [10000.0, 12000.0, 14000.0, 16000.0, 18000.0, 19500.0];
        let mut ccif = vec![];
        for &c in &centres {
            let (g1, g2) = (cfreq(c - 500.0), cfreq(c + 500.0));
            let x: Vec<f64> = t
                .iter()
                .map(|&t| ((2.0 * PI * g1 * t).sin() + (2.0 * PI * g2 * t).sin()) / 2.0 * a)
                .collect();
            let (y, fs, _) =
                self.ch
                    .run1(&x, &format!("imd_ccif_{}", c as i64), None, REF_FS as u32)?;
            let n = nfft_for(fs as f64, REF_NFFT);
            ccif.push(f(
                &an::imd_ccif(tail(&y, n), fs as f64, n, g1, g2),
                "imd_db",
            ));
        }
        let (f1, f2) = (cfreq(60.0), cfreq(7000.0));
        let levels_db = [-60.0, -40.0, -20.0, -10.0, 0.0];
        let mut smpte = vec![];
        for l in levels_db {
            let amp = 10f64.powf((ref_dbfs() + l) / 20.0);
            let x: Vec<f64> = t
                .iter()
                .map(|&t| (4.0 * (2.0 * PI * f1 * t).sin() + (2.0 * PI * f2 * t).sin()) / 5.0 * amp)
                .collect();
            let (y, fs, _) =
                self.ch
                    .run1(&x, &format!("imd_smpte_{}", l as i64), None, REF_FS as u32)?;
            let n = nfft_for(fs as f64, REF_NFFT);
            smpte.push(f(
                &an::imd_smpte(tail(&y, n), fs as f64, n, f1, f2, 4),
                "imd_db",
            ));
        }
        let argmax = |v: &[f64]| {
            v.iter()
                .enumerate()
                .fold((0, f64::MIN), |b, (i, &x)| if x > b.1 { (i, x) } else { b })
                .0
        };
        let (ci, si) = (argmax(&ccif), argmax(&smpte));
        let by_c: Map<String, Value> = centres
            .iter()
            .zip(&ccif)
            .map(|(c, v)| (format!("{}", *c as i64), json!(v)))
            .collect();
        let by_l: Map<String, Value> = levels_db
            .iter()
            .zip(&smpte)
            .map(|(c, v)| (format!("{}", *c as i64), json!(v)))
            .collect();
        self.plots.insert("imd_sweep".into(), json!({"ccif_centre": centres, "ccif_db": ccif, "smpte_level": levels_db, "smpte_db": smpte}));
        self.m.insert("imd_sweep".into(), json!({"ccif_worst_db": ccif[ci], "ccif_worst_centre_hz": centres[ci] as i64, "ccif_by_centre": by_c,
            "smpte_worst_db": smpte[si], "smpte_by_level_db_sacd": by_l}));
        Ok(())
    }

    fn alias_tones(&mut self) -> T {
        if !self.is_a() {
            return Err(Skip::NotFor("class A only".into()));
        }
        let f_tone = cfreq(1000.0);
        let (_, pfs, _) = self.ch.run1(
            &tone(
                f_tone,
                ref_dbfs(),
                self.in_rate,
                (2.2 * self.in_rate as f64) as usize,
            ),
            "alias_probe",
            None,
            REF_FS as u32,
        )?;
        let out_rate = pfs as f64;
        if out_rate >= REF_FS {
            self.m.insert("stopband_status".into(), json!({
                "measurable": false,
                "output_rate": out_rate,
                "reason": format!("at {} kHz output no test tone above the output's Nyquist frequency fits in the 352.8 kHz test signal", out_rate / 1000.0),
            }));
            return Err(Skip::NotFor("output rate of 352.8 kHz or more: no test tone above its Nyquist frequency can be made".into()));
        }
        let fin = if out_rate <= 44100.0 {
            88200u32
        } else {
            352800u32
        };
        let nyq = out_rate / 2.0;
        let lo = out_rate - 20000.0;
        let step_hz = 2.0 * REF_FS / REF_NFFT as f64;
        let mut tones = Vec::new();
        for d in [0.0, 2000.0, 4000.0, 6000.0, 8000.0, 10000.0] {
            let mut fc = cfreq(lo + d);
            while fc < lo + d - 1e-9 {
                fc += step_hz;
            }
            if fc < fin as f64 / 2.0 * 0.9 {
                tones.push(fc);
            }
        }
        if tones.is_empty() {
            let why = format!("output rate {} kHz: the tones would start at {} kHz, above what the 352.8 kHz test signal can carry", out_rate / 1000.0, lo / 1000.0);
            self.m.insert(
                "stopband_status".into(),
                json!({"measurable": false, "output_rate": out_rate, "reason": why}),
            );
            return Err(Skip::NotFor(why));
        }
        let real = self.ch.real;
        let ref_rms = ref_dbfs() - 3.0103;
        let mut rows = Vec::new();
        for ft in tones {
            let fc = cfreq(ft);
            let (y, fs, _) = self.ch.run1(
                &real.tone(fc, ref_dbfs(), fin, (2.2 * fin as f64) as usize),
                &format!("alias_{}", ft as i64),
                Some(fin),
                REF_FS as u32,
            )?;
            let n = nfft_for(fs as f64, REF_NFFT);
            let p = an::power_spectrum(tail(&y, n), n, an::Win::Bh7);
            let fr = an::freqs(n, fs as f64);
            let i = an::tone_bin(out_rate - fc, n, fs as f64);
            rows.push(json!({"tone_hz": fc, "alias_hz": fr[i], "image_db": db_value(an::db(an::lobe_power(&p, i, an::LOBE)) - ref_rms)}));
        }
        let mut worst = &rows[0];
        for r in &rows {
            if f(r, "image_db") > f(worst, "image_db") {
                worst = r;
            }
        }
        self.plots.insert(
            "alias".into(),
            json!({
                "tone": rows.iter().map(|r| r["tone_hz"].clone()).collect::<Vec<_>>(),
                "image_db": rows.iter().map(|r| r["image_db"].clone()).collect::<Vec<_>>(),
                "nyquist": nyq,
            }),
        );
        let mut fsum = self.m.remove("filter_summary").unwrap_or_else(|| json!({}));
        fsum["stopband_worst_db"] = worst["image_db"].clone();
        fsum["stopband_edge_hz"] = json!(out_rate - 20000.0);
        fsum["stopband_tested_hz"] = json!([rows[0]["tone_hz"], rows[rows.len() - 1]["tone_hz"]]);
        fsum["stopband_method"] = json!("worst image of tones from the output rate minus 20 kHz upward, read at the folded frequency (output rate minus tone, 20 kHz or lower), re the tone; includes the device's own noise, so it is an upper bound on the filter's stopband level: the true level is this or deeper");
        self.m.insert("filter_summary".into(), fsum);
        self.m.insert(
            "alias_tones".into(),
            json!({
                "output_rate": pfs,
                "worst_image_db": worst["image_db"],
                "worst_tone_hz": worst["tone_hz"],
                "worst_image_hz": worst["alias_hz"],
                "rows": rows,
                "note": "image level relative to the input tone; includes the device noise floor",
            }),
        );
        Ok(())
    }

    fn image_rejection(&mut self, not_run: &mut Map<String, Value>) -> T {
        if self.is_a() {
            return Err(Skip::NotFor("class B only".into()));
        }
        let ir = self.in_rate as f64;
        if 0.6 * ir >= 0.4 * REF_FS {
            not_run.insert(
                "image_rejection".into(),
                json!(format!(
                    "input rate {} kHz: its images lie above the reference decoder's analysis band",
                    ir / 1000.0
                )),
            );
            return Ok(());
        }
        let nyq = ir / 2.0;
        let mut tones: Vec<f64> = vec![];
        for frac in [0.80, 0.90, 0.95, 0.99] {
            let fc = cfreq(frac * nyq);
            if fc < nyq && !tones.contains(&fc) {
                tones.push(fc);
            }
        }
        let real = self.ch.real;
        let ref_rms = ref_dbfs() - 3.0103;
        let mut rows = vec![];
        for &ft in &tones {
            let (y, fs, _) = self.ch.run1(
                &real.tone(ft, ref_dbfs(), self.in_rate, (2.2 * ir) as usize),
                &format!("image_{}", ft as i64),
                None,
                REF_FS as u32,
            )?;
            let n = nfft_for(fs as f64, REF_NFFT);
            let p = an::power_spectrum(tail(&y, n), n, an::Win::Bh7);
            let fr = an::freqs(n, fs as f64);
            let i = an::tone_bin(ir - ft, n, fs as f64);
            rows.push(json!({"tone_hz": ft, "image_hz": fr[i], "image_db": db_value(an::db(an::lobe_power(&p, i, an::LOBE)) - ref_rms)}));
        }
        let mut worst = &rows[0];
        for r in &rows {
            if f(r, "image_db") > f(worst, "image_db") {
                worst = r;
            }
        }
        let rn = format!("DSD{}", self.dev.dsd_rate() / 44100 / 64 * 64);
        self.plots.insert(
            "image_rejection".into(),
            json!({
                "tone": rows.iter().map(|r| r["tone_hz"].clone()).collect::<Vec<_>>(),
                "image_db": rows.iter().map(|r| r["image_db"].clone()).collect::<Vec<_>>(),
                "nyquist": nyq,
            }),
        );
        self.m.insert("image_rejection".into(), json!({"input_rate": ir, "output_rate": self.dev.dsd_rate() as f64, "output_rate_name": rn, "worst_image_db": worst["image_db"],
            "worst_tone_hz": worst["tone_hz"], "worst_image_hz": worst["image_hz"], "rows": rows,
            "note": "image level relative to the input tone, read at the input rate minus the tone; includes the device's own noise floor, so it is an upper bound on the image"}));
        Ok(())
    }

    fn overload(&mut self) -> T {
        let ir = self.in_rate;
        let f0 = cfreq(1000.0);
        let quiet_db = ref_dbfs() - 60.0;
        let burst_db = if self.is_a() { peak_dbfs() } else { 0.0 };
        let (pre, burst_s, post) = (1.0, 0.05, 0.6);
        let (n1, nb, n2) = (
            (pre * ir as f64) as usize,
            (burst_s * ir as f64) as usize,
            (post * ir as f64) as usize,
        );
        let x: Vec<f64> = (0..n1 + nb + n2)
            .map(|k| {
                let t = k as f64 / ir as f64;
                let amp = if k >= n1 && k < n1 + nb {
                    10f64.powf(burst_db / 20.0)
                } else {
                    10f64.powf(quiet_db / 20.0)
                };
                amp * (2.0 * PI * f0 * t).sin()
            })
            .collect();
        let (y, fs, _) = self.ch.run1(&x, "overload", None, REF_FS as u32)?;
        let fsf = fs as f64;
        let taps = ((0.0116 * fsf).round_ties_even() as usize) | 1;
        let bp = firwin_bandpass(taps, 300.0, 20000.0, fsf, Window::Kaiser(8.0));
        let yb = fftconvolve(&y, &bp, Mode::Same);
        let win = (0.005 * fsf).round_ties_even() as usize;
        let nwin = yb.len() / win;
        let mut rms = vec![0.0; nwin];
        for i in 0..nwin {
            let seg = &yb[i * win..(i + 1) * win];
            let mut basis = Vec::with_capacity(win * 3);
            for k in i * win..(i + 1) * win {
                let tt = k as f64 / fsf;
                basis.extend([(2.0 * PI * f0 * tt).sin(), (2.0 * PI * f0 * tt).cos(), 1.0]);
            }
            let c = lstsq(&basis, win, 3, seg);
            let mut s = 0.0;
            for (k, v) in seg.iter().enumerate() {
                let fit = basis[3 * k] * c[0] + basis[3 * k + 1] * c[1] + c[2];
                s += (v - fit) * (v - fit);
            }
            rms[i] = (s / win as f64).sqrt();
        }
        let t_w: Vec<f64> = (0..nwin)
            .map(|i| (i as f64 + 0.5) * win as f64 / fsf)
            .collect();
        let lat = self.latency_s()?;
        let (t_b0, t_b1) = (
            n1 as f64 / ir as f64 + lat,
            (n1 + nb) as f64 / ir as f64 + lat,
        );
        let base: Vec<f64> = (0..nwin)
            .filter(|&i| t_w[i] > 0.3 && t_w[i] < t_b0 - 0.03)
            .map(|i| rms[i])
            .collect();
        let base_rms = median_f64(&base);
        let last = t_w[nwin - 1];
        let after: Vec<usize> = (0..nwin)
            .filter(|&i| t_w[i] > t_b1 && t_w[i] < last - 0.03)
            .collect();
        let thr = base_rms * 10f64.powf(3.0 / 20.0);
        let bad = after.iter().rfind(|&&i| rms[i] > thr);
        let rec_ms = bad.map_or(0.0, |&i| (t_w[i] + 0.5 * win as f64 / fsf - t_b1) * 1000.0);
        let peak_excess = if after.is_empty() {
            0.0
        } else {
            20.0 * (after.iter().map(|&i| rms[i]).fold(0.0, f64::max) / base_rms).log10()
        };
        self.plots.insert(
            "overload".into(),
            json!({
                "t_ms": t_w.iter().map(|t| (t - t_b1) * 1000.0).collect::<Vec<_>>(),
                "rms_db": rms.iter().map(|r| 20.0 * r.max(1e-300).log10()).collect::<Vec<_>>(),
                "base_db": 20.0 * base_rms.max(1e-300).log10(),
                "burst_start_ms": (t_b0 - t_b1) * 1000.0,
            }),
        );
        let mut ov = json!({"burst_level_dbfs": burst_db, "burst_ms": burst_s * 1000.0, "recovery_ms": rec_ms, "residual_peak_over_baseline_db": db_value(peak_excess),
            "method": "1 kHz at -60 dB SACD, 50 ms burst; residual (300 Hz-20 kHz, 1 kHz fitted out) in 5 ms windows back within 3 dB of its pre-burst level; resolution about 10 ms (5 ms windows, the recovery is read to the end of the last window that is out)"});
        self.attach_design("overload", &mut ov)?;
        self.m.insert("overload_recovery".into(), ov);
        Ok(())
    }

    /// Signals at full scale and above, and whether the converter comes back, see [`stress`].
    fn stress(&mut self, every_rate: bool) -> T {
        if self.dev.klass() == DeviceClass::A {
            return Err(Skip::NotFor("class B and C only".into()));
        }
        if !self.dev.takes_full_scale() {
            return Err(Skip::NotFor("this device is for signals up to the peak level (+3.1 dB SACD): the built-in modulator has no overload protection".into()));
        }
        if self.dev.source_dsd_rate().is_some() {
            return Err(Skip::NotFor("the converter gets DSD from the built-in modulator, which cannot hold these signals: measure it as class C".into()));
        }
        if self.in_rate < 44_100 || self.in_rate % 20 != 0 {
            return Err(Skip::NotRun(format!(
                "the signals cannot be made at a PCM rate of {} Hz",
                self.in_rate
            )));
        }
        let lat = self.latency_s()?;
        let r = stress::run(self.ch, self.dev, self.in_rate, every_rate, lat, self.ctl)?;
        self.m.insert("stress".into(), r);
        Ok(())
    }

    fn rate_null(&mut self) -> T {
        if self.dev.klass() != DeviceClass::C {
            return Err(Skip::NotFor("class C only".into()));
        }
        let target_rate = self
            .dev
            .target_rate()
            .ok_or_else(|| Skip::NotRun("class C target rate missing".into()))?;
        let ir = self.in_rate;
        let periods = self.prof.mt_periods.max(1);
        let (x1, _, bins) = sg::multitone_standard(ref_dbfs(), None, Some(ir as f64));
        let mut x = vec![0.0; ir as usize];
        for _ in 0..periods + 2 {
            x.extend_from_slice(&x1);
        }
        // as the device wrote it: this test finds the gain itself and reports it
        let (mut yd, mut fs, bits_in) =
            self.ch
                .run_raw(&[x], "rate_null", None, REF_FS as u32, 20000.0)?;
        let mut yd = yd.remove(0);
        let ref_dsd =
            self.dev
                .reference_convert(&bits_in, target_rate, &mut self.ch.work, self.ctl)?;
        let mut yr = ref_dsd.decode(0, fs, 20000.0, self.ctl)?;
        let n_exact = (1u64 << 20) as f64 * fs as f64 / REF_FS;
        if (n_exact - n_exact.round()).abs() > 1e-6 || ((1u64 << 20) * fs as u64) % 352800 != 0 {
            return Err(Skip::NotRun(format!("output rate {fs} Hz is not on the 44.1 kHz grid: the multitone period is not a whole number of samples")));
        }
        if fs != 44100 {
            let stop = self.dev.stop_band();
            yd = to_rate_with(&yd, fs, 44100, 21500.0, stop)?;
            yr = to_rate_with(&yr, fs, 44100, 21500.0, stop)?;
            fs = 44100;
        }
        let fsf = fs as f64;
        let n = ((1u64 << 20) as f64 * fsf / REF_FS).round() as usize;
        let k0 = fs as usize + n;
        if yd.len() < k0 + n || yr.len() < k0 + n {
            return Err(Skip::NotRun(
                "the device output is too short for one whole multitone period".into(),
            ));
        }
        let d: Vec<Complex64> = rfft(&yd[k0..k0 + n], n)
            .into_iter()
            .map(|v| v / n as f64)
            .collect();
        let r: Vec<Complex64> = rfft(&yr[k0..k0 + n], n)
            .into_iter()
            .map(|v| v / n as f64)
            .collect();
        let f_hz: Vec<f64> = (0..=n / 2).map(|k| k as f64 * fsf / n as f64).collect();
        let band: Vec<bool> = f_hz
            .iter()
            .map(|&hz| (20.0..=20000.0).contains(&hz))
            .collect();
        let tb: Vec<usize> = bins
            .iter()
            .copied()
            .filter(|&b| b < f_hz.len() && (20.0..=20000.0).contains(&f_hz[b]))
            .collect();
        let cc_spec: Vec<Complex64> = d
            .iter()
            .zip(&r)
            .zip(&band)
            .map(|((&dv, &rv), &inb)| {
                if inb {
                    dv * rv.conj()
                } else {
                    Complex64::new(0.0, 0.0)
                }
            })
            .collect();
        let cc = irfft(&cc_spec, n);
        let lag_i = cc
            .iter()
            .enumerate()
            .fold((0usize, -1.0f64), |b, (i, &v)| {
                if v.abs() > b.1 {
                    (i, v.abs())
                } else {
                    b
                }
            })
            .0;
        let lag = if lag_i > n / 2 {
            lag_i as isize - n as isize
        } else {
            lag_i as isize
        };
        let w: Vec<f64> = f_hz.iter().map(|&hz| 2.0 * PI * hz).collect();
        let mut mags = Vec::with_capacity(tb.len());
        let mut phases = Vec::with_capacity(tb.len());
        let mut wt = Vec::with_capacity(tb.len());
        for &b in &tb {
            let ang = w[b] * lag as f64 / fsf;
            let rat = d[b] / r[b] * Complex64::new(ang.cos(), ang.sin());
            mags.push(rat.norm());
            phases.push(rat.arg());
            wt.push(w[b]);
        }
        let ph = unwrap(&phases);
        let (slope, icpt) = polyfit1(&wt, &ph);
        let g = median_f64(&mags);
        let mut p_sig = 0.0;
        let mut p_res = 0.0;
        for (i, &inb) in band.iter().enumerate() {
            if !inb {
                continue;
            }
            let ang = icpt + slope * w[i] - w[i] * lag as f64 / fsf;
            let model = r[i] * g * Complex64::new(ang.cos(), ang.sin());
            p_sig += d[i].norm_sqr();
            p_res += (d[i] - model).norm_sqr();
        }
        self.m.insert("rate_null".into(), json!({
            "null_db": db_value(an::db(p_res / p_sig)),
            "delay_us": -(slope - lag as f64 / fsf) * 1e6,
            "gain_db": db_value(amp_to_db(g)),
            "inverted": icpt.cos() < 0.0,
            "target_rate": target_rate,
            "analysis_rate": fs,
            "band_hz": [20, 20000],
            "method": "32-tone multitone, one whole period; both outputs decoded by the reference decoder, aligned in delay and gain at the 20 Hz to 20 kHz tone frequencies, subtracted; residual power over signal power in 20 Hz to 20 kHz",
            "limit_note": "the residual includes the in-band noise of both modulators, so it cannot be lower than the sum of the two noise floors",
        }));
        Ok(())
    }

    fn rate_table(&mut self) -> T {
        let rates: Vec<u32> = self.dev.extra_rates().to_vec();
        if rates.is_empty() {
            return Err(Skip::NotFor(
                "no extra DSD rates requested (suite key rates = [5644800, 11289600])".into(),
            ));
        }
        if self.dev.klass() == DeviceClass::C {
            return Err(Skip::NotFor("not for class C".into()));
        }
        let base_rate = self.ch.dsd_rate;
        let ir = self.in_rate;
        let f_tone = cfreq(1000.0);
        let mut out = Map::new();
        for r in rates {
            self.ch.dsd_rate = r;
            let mut x = tone(f_tone, ref_dbfs(), ir, (2.2 * ir as f64) as usize);
            x.extend(tone(
                f_tone,
                ref_dbfs() - 60.0,
                ir,
                (2.2 * ir as f64) as usize,
            ));
            let (y, fs, _) = self
                .ch
                .run1(&x, &format!("rate_{r}_tone"), None, REF_FS as u32)?;
            let n = nfft_for(fs as f64, REF_NFFT);
            let h = y.len() / 2;
            let m = tm(tail(&y[..h], n), fs as f64, f_tone, n);
            let dr = an::dynamic_range(tail(&y[h..], n), fs as f64, f_tone, n, (20.0, 20000.0));
            let mut row = json!({
                "thdn_db": m["thdn_db"],
                "thd_db": m["thd_db"],
                "sinad_db": m["sinad_db"],
                "thdn_a_db": m["thdn_a_db"],
                "dr_a_db": dr["dr_a_db"],
                "level_db": self.ch.level()?,
            });
            if !self.is_a() {
                let pk_out = self.dev.pcm_to_dsd_at(
                    r,
                    &[tone(f_tone, peak_dbfs(), ir, 4 * ir as usize)],
                    ir,
                    &format!("rate_{r}_pk"),
                    &mut self.ch.work,
                    self.ctl,
                )?;
                let mut scan = an::StabilityScan::new(28);
                pk_out.for_each_piece(
                    0,
                    (0.5 * pk_out.rate as f64) as usize,
                    pk_out.samples(),
                    self.ctl,
                    |b| scan.feed(b),
                )?;
                let sr = scan.report()?;
                row["stability_peak"] = json!({"saturated": sr["saturated"]});
                drop(pk_out);
                let xs = tpdf(5 * ir as usize, &mut Pcg64::seed(7));
                let mut nz_out = self.dev.pcm_to_dsd_at(
                    r,
                    &[xs],
                    ir,
                    &format!("rate_{r}_nz"),
                    &mut self.ch.work,
                    self.ctl,
                )?;
                nz_out.add_gain_db(-self.ch.level()?);
                let ur = if nz_out.rate <= 2822400 {
                    705600
                } else {
                    1411200
                };
                let yu = nz_out.decode(0, ur, 20000.0, self.ctl)?;
                row["ultrasonic"] = an::ultrasonic_peak(
                    &yu[(0.5 * ur as f64) as usize..],
                    ur as f64,
                    1 << 18,
                    4,
                    20000.0,
                    None,
                    &an::ULTRASONIC_BANDS,
                );
                let yref = nz_out.decode(0, REF_FS as u32, 20000.0, self.ctl)?;
                let (on, _, _) = an::noise_floor(
                    &yref[(0.5 * REF_FS) as usize..],
                    REF_FS,
                    REF_NFFT,
                    4,
                    &[(20.0, 20000.0), (20000.0, 40000.0), (40000.0, 96000.0)],
                );
                row["noise_a_dbfs"] = on["a_weighted_dbfs"].clone();
            }
            let used = self.dev.reference();
            row["reference_floor"] = floor::reference_floor_with(r, 88200, used, self.ctl)?;
            let rname = format!("DSD{}", r / 44100 / 64 * 64);
            out.insert(rname, row);
        }
        self.ch.dsd_rate = base_rate;
        self.m.insert("rates".into(), Value::Object(out));
        Ok(())
    }
}

/// Post-processing after the last test (port of `measure.py::finish_result`):
/// - Class A: attaches `metrics.output_format` from the device's recorded WAV/FLAC format.
/// - Class B: moves `impulse`, `filter_summary`, `group_delay_us`, and `step` under
///   `metrics.reference_decoder_only` and removes them from `plots`.
pub fn finish_result(mut res: Value, dev: &dyn Device) -> Value {
    if dev.klass().is_dsd_in() {
        if let Some(fmt) = dev.output_format() {
            let gain_err = res["metrics"]["level"]["deviation_db"].as_f64();
            let gain_err = gain_err.unwrap_or(0.0);
            res["metrics"]["output_format"] = outformat::summary(&fmt, gain_err - dev.gain_db());
        }
    } else if let Some(m) = res["metrics"].as_object_mut() {
        let mut moved = Map::new();
        for k in ["impulse", "filter_summary", "group_delay_us", "step"] {
            if let Some(v) = m.remove(k) {
                moved.insert(k.to_string(), v);
            }
        }
        if !moved.is_empty() {
            m.insert("reference_decoder_only".into(), Value::Object(moved));
        }
        if let Some(p) = res["plots"].as_object_mut() {
            for k in ["impulse", "filter", "group_delay", "step"] {
                p.remove(k);
            }
        }
    }
    res
}

/// The tests that take longest, longest first (class A, quick profile).
const LONGEST: [&str; 10] = [
    "levels",
    "stability",
    "stress",
    "reference_floor",
    "frequency_response",
    "imd_sweep",
    "crosstalk",
    "multitone",
    "noise",
    "jtest",
];

/// What one test leaves behind.
struct Step {
    m: Map<String, Value>,
    plots: Map<String, Value>,
    ntf: Map<String, Value>,
    not_run: Map<String, Value>,
    notes: Vec<String>,
    failed: bool,
    not_for: bool,
    seconds: f64,
    out_rate: Option<u32>,
}

#[allow(clippy::too_many_arguments)] // the settings of the run, and what its tests share
fn run_step(
    dev: &dyn Device,
    profile: &str,
    prof: &Profile,
    in_rate: u32,
    name: &str,
    real: Realisation,
    lat: &SharedDelay,
    levels: &Levels,
    floors: &DesignFloors,
    memory: Option<&Arc<Gate>>,
    ctl: &dyn Control,
) -> Result<Step> {
    let t0 = Instant::now();
    let mut ch = Chain::new(dev, in_rate, ctl)?;
    ch.lat = lat.clone();
    ch.levels = levels.clone();
    ch.real = real;
    ch.work.memory = memory.cloned();
    let mut ctx = Ctx {
        ch: &mut ch,
        dev,
        prof,
        in_rate,
        ctl,
        m: Map::new(),
        plots: Map::new(),
        notes: vec![],
        df_cache: floors.clone(),
    };
    let mut not_run = Map::new();
    let r: T = match name {
        "reference_floor" => {
            floor::reference_floor_with(dev.dsd_rate(), 88200, dev.reference(), ctl)
                .map(|v| {
                    ctx.m.insert("reference_floor".into(), v);
                })
                .map_err(Skip::Fail)
        }
        "levels" => ctx.levels(),
        "thdn_freq" => ctx.thdn_freq(),
        "frequency_response" => ctx.fr(profile == "quick"),
        "impulse" => ctx.impulse(&mut not_run),
        "noise" => ctx.noise(),
        "imd" => ctx.imd(),
        "multitone" => ctx.multitone(),
        "tone_15k" => ctx.tone15(),
        "jtest" => ctx.jtest(),
        "polarity" => ctx.polarity(),
        "stability" => ctx.stability(),
        "crosstalk" => ctx.crosstalk(),
        "imd_sweep" => ctx.imd_sweep(),
        "alias_tones" => ctx.alias_tones(),
        "image_rejection" => ctx.image_rejection(&mut not_run),
        "overload" => ctx.overload(),
        "stress" => ctx.stress(profile == "full"),
        "rate_null" => ctx.rate_null(),
        "rate_table" => ctx.rate_table(),
        _ => Ok(()),
    };
    let (mut failed, mut not_for) = (false, false);
    match r {
        Ok(()) => {}
        Err(Skip::NotFor(s)) => {
            not_run.insert(name.to_string(), json!(s));
            not_for = true;
        }
        Err(Skip::NotRun(s)) => {
            not_run.insert(name.to_string(), json!(s));
        }
        Err(Skip::Fail(Error::Cancelled)) => return Err(Error::Cancelled),
        Err(Skip::Fail(e)) => {
            not_run.insert(name.to_string(), json!(format!("failed: {e}")));
            failed = true;
        }
    }
    let Ctx {
        m, plots, notes, ..
    } = ctx;
    Ok(Step {
        m,
        plots,
        ntf: std::mem::take(&mut ch.ntf),
        not_run,
        notes,
        failed,
        not_for,
        seconds: round2(t0.elapsed().as_secs_f64() * 10.0) / 10.0,
        out_rate: ch.out_rate,
    })
}

/// Run the tests of `profile` (or just those named in `only`) on `dev` (class A, B, or C) and return
/// the result object matching the Python engine: `metrics`, `plots`, `not_run`, `errors`, `notes`,
/// `timing_s`, `reference_chain_ntf`.
pub fn measure_device(
    dev: &dyn Device,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    ctl: &dyn Control,
) -> Result<Value> {
    measure_device_jobs(dev, profile, in_rate, only, 1, ctl)
}

/// Can the DSD rates of this device be measured? The test signals repeat on the 44.1 kHz grid, so only its multiples can.
/// [`measure_device_jobs`] asks this itself; ask it first for every device of a list, so that one does not cost the others.
pub fn check_dsd_rates(dev: &dyn Device) -> Result<()> {
    let own = [Some(dev.dsd_rate()), dev.target_rate()];
    let all = own
        .into_iter()
        .flatten()
        .chain(dev.extra_rates().iter().copied());
    for r in all {
        if r % 44_100 != 0 {
            return Err(Error::Invalid(format!(
                "{}: a DSD rate of {r} Hz: only multiples of 44.1 kHz can be measured here (modcheck judges modulators at 512x48 and 1024x48)",
                dev.name()
            )));
        }
    }
    Ok(())
}

/// [`measure_device`] with `jobs` tests at a time, or fewer when the memory does not allow it: `jobs` in the result then has both
/// numbers. The figures are the same for every number of jobs; the memory grows with it.
pub fn measure_device_jobs(
    dev: &dyn Device,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    jobs: usize,
    ctl: &dyn Control,
) -> Result<Value> {
    let floors = DesignFloors::default();
    measure_once(
        dev,
        profile,
        in_rate,
        only,
        jobs,
        Realisation(0),
        &floors,
        ctl,
    )
}

/// One run with the test signals of the realisation `real`.
#[allow(clippy::too_many_arguments)] // the settings of the run, and what several runs share
pub(crate) fn measure_once(
    dev: &dyn Device,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    jobs: usize,
    real: Realisation,
    floors: &DesignFloors,
    ctl: &dyn Control,
) -> Result<Value> {
    let prof = Profile::named(profile)
        .ok_or_else(|| Error::Invalid(format!("unknown profile {profile}")))?;
    // a name with a typing error would run nothing and still look like a pass
    if let Some(o) = only {
        let unknown = o.iter().find(|n| !STEPS.contains(&n.as_str()));
        if o.is_empty() || unknown.is_some() {
            return Err(Error::Invalid(format!(
                "{}; the tests are {}",
                unknown.map_or("no test is named".into(), |n| format!(
                    "no test has the name {n}"
                )),
                STEPS.join(", ")
            )));
        }
    }
    check_dsd_rates(dev)?;
    let default = profile_tests(profile);
    let want = |name: &str| match (only, &default) {
        (Some(o), _) => o.iter().any(|s| s == name),
        (None, Some(d)) => d.contains(&name),
        // it does not exist for class A, and stays out of the list of tests there
        _ => name != "stress" || dev.klass() != DeviceClass::A,
    };
    let list: Vec<&str> = STEPS.iter().cloned().filter(|s| want(s)).collect();
    // the longest tests first, so that none is left alone at the end
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by_key(|&i| LONGEST.iter().position(|n| *n == list[i]).unwrap_or(99));
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let (lat, levels) = (Arc::default(), Levels::default());
    let gate = Arc::new(Gate::new());
    let asked = jobs.clamp(1, list.len().max(1));
    let workers = gate.workers(asked);
    let memory = (workers > 1).then_some(&gate);
    // the level first: a converter that takes stereo only is named once, and not by every test
    let mut ntf = Map::new();
    if list.iter().any(|t| *t != "reference_floor") {
        let mut ch = Chain::new(dev, in_rate, ctl)?;
        ch.levels = levels.clone();
        ch.real = real;
        ch.work.memory = memory.cloned(); // its need is the first that is known
        let t0 = Instant::now();
        match ch.level() {
            Ok(_) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                let soon = failed_soon(t0.elapsed());
                if soon
                    && !is_killed_error(&e)
                    && !dev.fed_in_stereo()
                    && Chain::new(dev, in_rate, ctl)?.takes_stereo()?
                {
                    return Err(Error::StereoOnly(format!(
                        "{} converts two channels, but not one: measure it with --channels 2 (channels = 2 in a suite file). With one channel: {e}",
                        dev.name()
                    )));
                }
            }
        }
        ntf = ch.ntf;
    }
    let results: Mutex<Vec<Option<Result<Step>>>> = Mutex::new(list.iter().map(|_| None).collect());
    let work = || {
        while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
            let r = if ctl.cancelled() {
                Err(Error::Cancelled)
            } else {
                run_step(
                    dev, profile, &prof, in_rate, list[i], real, &lat, &levels, floors, memory, ctl,
                )
            };
            results.lock().unwrap()[i] = Some(r);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            ctl.progress(n as f64 / list.len() as f64, list[i]);
        }
    };
    std::thread::scope(|s| {
        for _ in 1..workers {
            s.spawn(work);
        }
        work();
    });
    let mut m = Map::new();
    m.insert("analysis_version".into(), json!(ANALYSIS_VERSION));
    m.insert("device_class".into(), json!(dev.klass().as_str()));
    m.insert("dsd_rate".into(), json!(dev.dsd_rate()));
    // what the converter does to the level, in every result that has a figure
    if let Some(Ok(l)) = levels.lock().unwrap().get(&(dev.dsd_rate(), in_rate)) {
        let declared = 0.0 - dev.gain_db();
        m.insert(
            "level".into(),
            json!({"measured_db": l + declared, "declared_db": declared, "deviation_db": l}),
        );
    }
    let mut plots = Map::new();
    let (mut not_run, mut errors, mut timing) = (Map::new(), vec![], Map::new());
    let mut notes: Vec<String> = vec![];
    let (mut out_rate, mut not_for) = (None, Vec::<String>::new());
    for (name, r) in list.iter().zip(results.into_inner().unwrap()) {
        let s = r.expect("every test has a result")?;
        out_rate = out_rate.or(s.out_rate);
        for (k, v) in s.m {
            // two tests write parts of the filter summary
            match (m.get_mut(&k), v) {
                (Some(Value::Object(a)), Value::Object(b)) => a.extend(b),
                (_, v) => {
                    m.insert(k, v);
                }
            }
        }
        plots.extend(s.plots);
        ntf.extend(s.ntf);
        not_run.extend(s.not_run);
        for n in s.notes {
            if !notes.contains(&n) {
                notes.push(n);
            }
        }
        if s.failed {
            errors.push(name.to_string());
        }
        if s.not_for {
            not_for.push(name.to_string());
        }
        timing.insert(name.to_string(), json!(s.seconds));
    }
    ctl.progress(1.0, "Finished");
    // what the figures were measured with; `gate` compares only results where all of it is the same
    let run = json!({"profile": profile, "in_rate": in_rate, "tests": list, "source_dsd_rate": dev.source_dsd_rate(),
        "output_rate": out_rate});
    let fail = m.get("stress").map(|s| s["fail"].clone());
    let mut res = json!({"run": run, "metrics": m, "plots": plots, "not_run": not_run, "not_applicable": not_for, "errors": errors, "notes": notes, "timing_s": timing, "reference_chain_ntf": ntf});
    let fewer = (workers < asked).then_some(workers);
    let at_once = gate.held_back(asked).or(fewer);
    if let Some(n) = at_once {
        res["jobs"] = json!({"asked": asked, "at_once": n});
    }
    // faults of the device in plain words. In capitals the key is the first one of the file, and it is there only with a fault
    if let Some(fail) = fail.filter(|f| f.as_array().is_some_and(|f| !f.is_empty())) {
        res["FAIL"] = fail;
    }
    Ok(finish_result(res, dev))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plot_keeps_the_top_of_the_spectrum() {
        // 4999 bins from 1 to 4999 Hz are drawn in groups of three; the last group has one
        let mut p = vec![1e-20; 5000];
        p[4999] = 1.0;
        let v = spectrum_arrays(&p, 10_000.0, 10_000, 1.0, None, an::Win::Bh7);
        let last = |k: &str| v[k].as_array().unwrap().last().unwrap().as_f64().unwrap();
        assert_eq!(last("f"), 4999.0);
        assert!(last("db") > -50.0, "{}", last("db"));
    }

    /// Another test may have measured the delay before the impulse test starts. The output rate has to be the one of the device then
    /// as well, not the 352.8 kHz that stands for "not known".
    #[test]
    fn the_filter_figures_do_not_depend_on_which_test_runs_first() {
        let dev = crate::device::ReferenceDevice::new_class_a(2_822_400, 88_200);
        let prof = Profile::named("tiny").unwrap();
        let (lat, levels, floors) = (Arc::default(), Levels::default(), DesignFloors::default());
        let impulse = || {
            let real = Realisation::default();
            let c = &crate::control::NoControl;
            let s = run_step(
                &dev, "tiny", &prof, 88_200, "impulse", real, &lat, &levels, &floors, None, c,
            );
            let s = s.unwrap();
            (s.m, s.not_run)
        };
        let (first, second) = (impulse(), impulse());
        assert!(lat.lock().unwrap().is_some());
        assert_eq!(first.0["impulse"]["measurable"], true, "{first:?}");
        assert_eq!(first, second);
    }

    #[test]
    fn a_loop_that_clipping_keeps_bounded_is_not_stable() {
        let level = |saturated: bool, start: f64, end: f64| json!({"saturated": saturated, "thdn_start_db": start, "thdn_end_db": end});
        let judge = |peak: Value| {
            let mut m = Map::new();
            m.insert("ref".into(), level(false, -120.0, -119.0));
            m.insert("peak".into(), peak);
            judge_stability(&mut m, "ref");
            assert_eq!(m["ref"]["is_stable"], true);
            m["peak"]["is_stable"].as_bool().unwrap()
        };
        assert!(judge(level(false, -118.0, -105.0)));
        // SINAD of 6 to 11 dB, and no run of 28 equal bits
        assert!(!judge(level(false, -11.0, -6.0)));
        assert!(!judge(level(false, -118.0, -90.0)));
        assert!(!judge(level(true, -118.0, -118.0)));
        assert!(!judge(
            json!({"saturated": false, "thdn_start_db": null, "thdn_end_db": -118.0})
        ));
        // a sound modulator is up to 31 dB worse at the peak level: ours at DSD64, DSD128 (both measured) and DSD256 (docs/high-rates.md)
        for (base, peak) in [(-146.9, -129.2), (-175.7, -144.9), (-177.8, -149.1)] {
            let mut m = Map::new();
            m.insert("ref".into(), level(false, base, base));
            m.insert("peak".into(), level(false, peak, peak));
            judge_stability(&mut m, "ref");
            assert_eq!(m["peak"]["is_stable"], true, "{base} {peak}");
        }
        // a device that is broken at every level is not stable by comparison with itself
        let mut m = Map::new();
        m.insert("ref".into(), level(false, -30.0, -30.0));
        judge_stability(&mut m, "ref");
        assert_eq!(m["ref"]["is_stable"], false);
    }

    #[test]
    fn an_impulse_is_found_under_louder_ultrasonic_noise() {
        // a band-limited impulse, and tones from 60 to 150 kHz whose sum is ten times as high
        for (fs, at) in [(352_800u32, 105_840usize), (384_000, 115_200)] {
            let y: Vec<f64> = (0..fs as usize)
                .map(|i| {
                    let t = i as f64 - at as f64;
                    let x = PI * t * 40_000.0 / fs as f64;
                    let pulse = if t == 0.0 { 1.0 } else { x.sin() / x };
                    let loud: f64 = (0..20)
                        .map(|k| {
                            let f = 60_000.0 + 4_700.0 * k as f64;
                            (2.0 * PI * f * i as f64 / fs as f64 + k as f64).sin()
                        })
                        .sum();
                    0.05 * pulse + 0.05 * loud
                })
                .collect();
            assert!(argmax_abs(&y).abs_diff(at) > 100, "the noise hides it");
            let (found, up) = impulse_peak(&y, fs, 1000).unwrap();
            assert!(found.abs_diff(at) <= 2, "{found} for {at} at {fs} Hz");
            assert!(up);
            let down: Vec<f64> = y.iter().map(|v| -v).collect();
            assert!(!impulse_peak(&down, fs, 1000).unwrap().1);
        }
        assert_eq!(impulse_peak(&[], 352_800, 0).unwrap(), (0, false));
    }
}

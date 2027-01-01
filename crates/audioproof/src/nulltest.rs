//! Real-music null test: align two outputs, subtract, and measure what is left
//! (port of `nulltest/{align,analyse,verdict}.py`).
//!
//! The two tracks are in memory; the analysis itself runs in blocks and needs little more.

use crate::error::{Error, Result};
use crate::outformat::{self, AudioFormat, BAND_HZ, TPDF_COST_DB};
use crate::pcm::PcmStream;
use dsd_signal::conv::{fftconvolve, Mode};
use dsd_signal::fft::{irfft, rfft};
use dsd_signal::fminbound::fminbound;
use dsd_signal::special::i0;
use dsd_signal::window::hann;
use dsd_signal::Complex64;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::fs::File;
use std::io::Write;
use std::path::Path;

pub const FRAC_HALF: usize = 256;
pub const FRAC_ATTEN: f64 = 160.0;
pub const BLOCK: usize = 1 << 21;
pub const FLOOR_DB: f64 = -400.0;
pub const BAND_LO_HZ: f64 = 20.0;
pub const MIN_CORRELATION: f64 = 0.5;
pub const SEG_LEN: usize = 1 << 19;
/// The delay has to be the same all through the track, to this many samples. A larger step means that a converter lost or added
/// samples on the way, and no single delay aligns the two. In a track under half a minute every piece the delay is read from can
/// span the place of the loss; then the null depth alone shows it.
pub const MAX_DELAY_SPREAD: f64 = 0.5;

/// A power in dB, not below [`FLOOR_DB`]. Not a number stays that: it is no silence.
pub fn db(x: f64) -> f64 {
    if x.is_nan() {
        x
    } else if x <= 0.0 {
        FLOOR_DB
    } else {
        (10.0 * x.log10()).max(FLOOR_DB)
    }
}

/// Options for [`compare`].
#[derive(Clone, Debug)]
pub struct NullOptions {
    pub trim_start: f64,
    pub trim_end: f64,
    pub start: f64,
    pub duration: Option<f64>,
    pub rate: Option<u32>,
    pub max_delay: f64,
    pub polarity_auto: bool,
    pub gain_match: bool,
    pub diff_gain_db: f64,
    pub band_hz: f64,
    /// Judge the result against these limits (`limits` in the result). Without them it is described, not judged.
    pub limits: Option<NullLimits>,
}

/// What two outputs may differ in and still pass. The comparison takes gain, delay and polarity away before it looks at the
/// rest, so they need limits of their own. The defaults are for two builds that should do the same.
#[derive(Clone, Debug)]
pub struct NullLimits {
    /// Largest fitted gain, up or down, in dB.
    pub gain_db: f64,
    /// Largest delay, either way, in microseconds.
    pub delay_us: f64,
    /// May the polarity be inverted?
    pub inverted: bool,
    /// Smallest null depth in the audio band, in dB.
    pub depth_db: f64,
    /// Largest difference in length, in milliseconds. Only the shorter length is compared.
    pub length_ms: f64,
}

impl NullLimits {
    /// A limit that is not a number would never be exceeded, and a negative one always.
    fn check(&self) -> Result<()> {
        for (what, v, least) in [
            ("gain", self.gain_db, 0.0),
            ("delay", self.delay_us, 0.0),
            ("length difference", self.length_ms, 0.0),
            ("null depth", self.depth_db, f64::NEG_INFINITY),
        ] {
            if v.is_nan() || v < least {
                return Err(Error::Invalid(format!("{v} is no limit for the {what}")));
            }
        }
        Ok(())
    }
}

impl Default for NullLimits {
    fn default() -> Self {
        Self {
            gain_db: SAME_GAIN_DB,
            delay_us: 0.001,
            inverted: false,
            depth_db: 100.0,
            length_ms: 0.0,
        }
    }
}

/// A fitted gain up to this is the arithmetic of the fit, not a gain.
const SAME_GAIN_DB: f64 = 1e-6;

/// Hold a result of [`compare`] against limits: every limit that is exceeded, in words, and `pass`.
pub fn judge(channels: &[Value], trust: &Value, length_ms: f64, lim: &NullLimits) -> Result<Value> {
    lim.check()?;
    // a figure that is missing exceeds its limit: nothing measured is never a pass
    let over = |v: f64, most: f64| v.is_nan() || most.is_nan() || v > most;
    let mut exceeded = vec![];
    if over(length_ms.abs(), lim.length_ms) {
        exceeded.push(format!(
            "the lengths differ by {length_ms:.3} ms, at most {} ms",
            lim.length_ms
        ));
    }
    if trust["untrustworthy"] != false {
        exceeded.push("the alignment cannot be trusted".to_string());
    }
    for c in channels {
        let n = &c["channel"];
        let of = |k: &str| c[k].as_f64().unwrap_or(f64::NAN);
        let (gain, delay, depth) = (of("gain_db"), of("delay_us"), of("null_depth_db"));
        if over(gain.abs(), lim.gain_db) {
            exceeded.push(format!(
                "channel {n}: gain {gain:.6} dB, at most {} dB",
                lim.gain_db
            ));
        }
        if over(delay.abs(), lim.delay_us) {
            exceeded.push(format!(
                "channel {n}: delay {delay:.4} us, at most {} us",
                lim.delay_us
            ));
        }
        if c["polarity_inverted"] != false && !lim.inverted {
            exceeded.push(format!("channel {n}: the polarity is inverted"));
        }
        if over(-depth, -lim.depth_db) {
            exceeded.push(format!(
                "channel {n}: null depth {depth:.1} dB, at least {} dB",
                lim.depth_db
            ));
        }
    }
    Ok(
        json!({"max_gain_db": lim.gain_db, "max_delay_us": lim.delay_us, "inverted_allowed": lim.inverted, "min_depth_db": lim.depth_db, "max_length_ms": lim.length_ms,
        "pass": exceeded.is_empty(), "exceeded": exceeded}),
    )
}

impl Default for NullOptions {
    fn default() -> Self {
        Self {
            trim_start: 0.5,
            trim_end: 0.5,
            start: 0.0,
            duration: None,
            rate: None,
            max_delay: 0.5,
            polarity_auto: true,
            gain_match: true,
            diff_gain_db: 0.0,
            band_hz: 20000.0,
            limits: None,
        }
    }
}

/// An in-memory audio track (`channels x samples`) for tests and aligned comparison.
pub struct ArrayTrack {
    pub data: Vec<Vec<f64>>,
    pub rate: u32,
}

impl ArrayTrack {
    pub fn from_wav(path: &Path) -> Result<(Self, AudioFormat)> {
        let s = PcmStream::open(path)?;
        let fmt = outformat::audio_format(path)?;
        let (data, rate) = s.read_all()?;
        Ok((Self { data, rate }, fmt))
    }
    pub fn channels(&self) -> usize {
        self.data.len()
    }
    pub fn length(&self) -> usize {
        self.data.first().map_or(0, |c| c.len())
    }
    pub fn read(&self, ch: usize, start: isize, stop: isize) -> Vec<f64> {
        let n = (stop - start).max(0) as usize;
        let mut out = vec![0.0; n];
        let lo = start.max(0) as usize;
        let hi = (stop.max(0) as usize).min(self.length());
        if hi > lo {
            let dst = (lo as isize - start) as usize;
            out[dst..dst + (hi - lo)].copy_from_slice(&self.data[ch][lo..hi]);
        }
        out
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-15 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Kaiser-windowed sinc fractional delay taps (`align.py::frac_filter`).
pub fn frac_filter(f: f64, half: usize, atten: f64) -> Vec<f64> {
    let beta = 0.1102 * (atten - 8.7);
    let i0b = i0(beta);
    let h: Vec<f64> = (-(half as isize) + 1..=half as isize)
        .map(|k| {
            let t = f - k as f64;
            let u = (1.0 - (t / half as f64).powi(2)).max(0.0).sqrt();
            sinc(t) * i0(beta * u) / i0b
        })
        .collect();
    let s: f64 = h.iter().sum();
    h.into_iter().map(|v| v / s).collect()
}

pub fn shifted(track: &ArrayTrack, ch: usize, start: isize, stop: isize, delay: f64) -> Vec<f64> {
    let di = delay.floor() as isize;
    let f = delay - di as f64;
    if f.abs() < 1e-12 {
        return track.read(ch, start + di, stop + di);
    }
    let x = track.read(
        ch,
        start + di - FRAC_HALF as isize + 1,
        stop + di + FRAC_HALF as isize,
    );
    let mut h = frac_filter(f, FRAC_HALF, FRAC_ATTEN);
    h.reverse();
    fftconvolve(&x, &h, Mode::Valid)
}

fn bandlimit(x: &[f64], rate: f64, band: (f64, f64)) -> Vec<f64> {
    let n = x.len();
    let mut spec = rfft(x, n);
    for (k, v) in spec.iter_mut().enumerate() {
        let hz = k as f64 * rate / n as f64;
        if hz < band.0 || hz > band.1 {
            *v = Complex64::new(0.0, 0.0);
        }
    }
    irfft(&spec, n)
}

fn coarse_delay(
    a: &[f64],
    b_track: &ArrayTrack,
    ch: usize,
    s: isize,
    max_lag: isize,
    rate: f64,
    band: (f64, f64),
) -> (isize, f64, f64) {
    let n = a.len();
    let b = b_track.read(ch, s - max_lag, s + n as isize + max_lag);
    let ba = bandlimit(a, rate, band);
    let bb = bandlimit(&b, rate, band);
    let wa: Vec<f64> = ba.windows(2).map(|w| w[1] - w[0]).collect();
    let wb: Vec<f64> = bb.windows(2).map(|w| w[1] - w[0]).collect();
    let mut war = wa.clone();
    war.reverse();
    let c = fftconvolve(&wb, &war, Mode::Valid);
    let mut cs = vec![0.0; wb.len() + 1];
    for i in 0..wb.len() {
        cs[i + 1] = cs[i] + wb[i] * wb[i];
    }
    let e_max = (0..c.len())
        .map(|j| cs[j + wa.len()] - cs[j])
        .fold(0.0f64, f64::max);
    let ea: f64 = wa.iter().map(|v| v * v).sum();
    let mut best = (0usize, -1.0f64, 0.0f64);
    for (j, &cv) in c.iter().enumerate() {
        let eb = (cs[j + wa.len()] - cs[j]).max(1e-12 * e_max);
        let r = cv / (eb * ea).sqrt();
        if r.abs() > best.1 {
            best = (j, r.abs(), cv);
        }
    }
    let pol = if best.2 > 0.0 {
        1.0
    } else if best.2 < 0.0 {
        -1.0
    } else {
        1.0
    };
    (best.0 as isize - max_lag, pol, best.1)
}

fn fine_delay(
    a: &[f64],
    b_track: &ArrayTrack,
    ch: usize,
    s: isize,
    d0: isize,
    rate: f64,
    band: (f64, f64),
) -> (f64, f64) {
    let n = a.len();
    let b = b_track.read(ch, s + d0, s + d0 + n as isize);
    let w = hann(n, false);
    let aw: Vec<f64> = a.iter().zip(&w).map(|(x, y)| x * y).collect();
    let bw: Vec<f64> = b.iter().zip(&w).map(|(x, y)| x * y).collect();
    let fa = rfft(&aw, n);
    let fb = rfft(&bw, n);
    let hi = band.1.min(0.45 * rate);
    let mut cross = Vec::new();
    let mut om = Vec::new();
    for (k, (&ak, &bk)) in fa.iter().zip(&fb).enumerate() {
        let hz = k as f64 * rate / n as f64;
        if hz >= band.0 && hz <= hi {
            cross.push(ak.conj() * bk);
            om.push(2.0 * PI * k as f64 / n as f64);
        }
    }
    let j = |tau: f64| -> f64 {
        cross
            .iter()
            .zip(&om)
            .map(|(c, &o)| (c * Complex64::new((o * tau).cos(), (o * tau).sin())).re)
            .sum()
    };
    let mut best = (0.0f64, -1.0f64);
    for i in 0..=80 {
        let t = -1.0 + 2.0 * i as f64 / 80.0;
        let v = j(t).abs();
        if v > best.1 {
            best = (t, v);
        }
    }
    let tau = fminbound(|t| -j(t).abs(), best.0 - 0.05, best.0 + 0.05, 1e-9).x;
    let pol = if j(tau) >= 0.0 { 1.0 } else { -1.0 };
    (tau, pol)
}

fn median(vals: &[f64]) -> f64 {
    let mut v = vals.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// Estimate delay, spread, polarity, and peak correlation between two tracks on channel `ch`.
#[allow(clippy::too_many_arguments)]
pub fn estimate_delay(
    a: &ArrayTrack,
    b: &ArrayTrack,
    ch: usize,
    n0: usize,
    n1: usize,
    rate: f64,
    max_delay_s: f64,
    band: (f64, f64),
) -> Result<Value> {
    let max_lag = (max_delay_s * rate).round_ties_even() as isize;
    let avail = n1 as isize - n0 as isize - 2 * max_lag - 2 * FRAC_HALF as isize;
    let n = (SEG_LEN as isize).min(avail);
    if n < 4096 {
        return Err(Error::Invalid(
            "the analysed range is too short to estimate a delay; lower --max-delay or trim less"
                .into(),
        ));
    }
    let n = n as usize;
    let span = (n1 as isize - n0 as isize - n as isize - 2 * max_lag).max(0) as usize;
    let reads: Vec<(isize, Vec<f64>, f64)> = (0..8)
        .map(|i| {
            let s = n0 as isize + max_lag + (span as f64 * (i as f64 + 0.5) / 8.0) as isize;
            let seg = a.read(ch, s, s + n as isize);
            let e: f64 = seg.iter().map(|v| v * v).sum();
            (s, seg, e)
        })
        .collect();
    let mut reads = crate::levels::in_order(reads, |x| -x.2);
    reads.truncate(4);
    let reads = crate::levels::in_order(reads, |x| x.0 as f64);
    let mut ds = Vec::new();
    let mut pols = Vec::new();
    let mut peaks = Vec::new();
    for (s, seg, e) in &reads {
        if *e == 0.0 {
            continue;
        }
        let (d0, _, pk) = coarse_delay(seg, b, ch, *s, max_lag, rate, band);
        let (tau, p1) = fine_delay(seg, b, ch, *s, d0, rate, band);
        ds.push(d0 as f64 + tau);
        pols.push(p1);
        peaks.push(pk);
    }
    if ds.is_empty() {
        return Err(Error::Invalid(
            "the music is silent in every segment tried; nothing to align".into(),
        ));
    }
    let pol = if pols.iter().sum::<f64>() >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let mut delay = median(&ds);
    if (delay - delay.round()).abs() < 1e-3 {
        let (s, ref seg, _) = reads[0];
        let m = seg.len().min(1 << 16);
        let a0 = &seg[..m];
        let resid = |dl: f64| -> f64 {
            let bv = shifted(b, ch, s, s + m as isize, dl);
            let ab: f64 = a0.iter().zip(&bv).map(|(x, y)| x * pol * y).sum();
            let bb: f64 = bv.iter().map(|y| y * y).sum();
            let g = ab / bb.max(1e-300);
            a0.iter()
                .zip(&bv)
                .map(|(x, y)| (x - g * pol * y).powi(2))
                .sum()
        };
        if resid(delay.round()) <= resid(delay) * 1.0001 {
            delay = delay.round();
        }
    }
    let dmin = ds.iter().copied().fold(f64::INFINITY, f64::min);
    let dmax = ds.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Ok(json!({
        "delay_samples": delay,
        "spread_samples": dmax - dmin,
        "polarity": pol,
        "segments": ds.len(),
        "peak_correlation": median(&peaks),
        "estimates": ds,
    }))
}

pub fn third_octave_bands(fmax: f64, fmin: f64) -> Vec<(f64, f64, f64)> {
    let mut out = Vec::new();
    let mut n = -17i32;
    loop {
        let c = 1000.0 * 2f64.powf(n as f64 / 3.0);
        let lo = c * 2f64.powf(-1.0 / 6.0);
        let hi = c * 2f64.powf(1.0 / 6.0);
        if hi > fmax {
            break;
        }
        if lo >= fmin {
            out.push((c, lo, hi));
        }
        n += 1;
    }
    out
}

struct Psd {
    nfft: usize,
    hop: usize,
    win: Vec<f64>,
    win_pow: f64,
    acc: Vec<f64>,
    frames: usize,
}

impl Psd {
    fn new(nfft: usize) -> Self {
        let win = hann(nfft, false);
        let win_pow = nfft as f64 * win.iter().map(|v| v * v).sum::<f64>();
        Self {
            nfft,
            hop: nfft / 2,
            win,
            win_pow,
            acc: vec![0.0; nfft / 2 + 1],
            frames: 0,
        }
    }
    fn add(&mut self, x: &[f64]) {
        if x.len() < self.nfft {
            return;
        }
        let nf = (x.len() - self.nfft) / self.hop + 1;
        let mut buf = vec![0.0; self.nfft];
        for i in 0..nf {
            let s = i * self.hop;
            for j in 0..self.nfft {
                buf[j] = x[s + j] * self.win[j];
            }
            let spec = rfft(&buf, self.nfft);
            for (a, c) in self.acc.iter_mut().zip(spec) {
                *a += c.norm_sqr();
            }
            self.frames += 1;
        }
    }
    fn power(&self) -> Vec<f64> {
        let denom = self.frames.max(1) as f64 * self.win_pow;
        let mut p: Vec<f64> = self.acc.iter().map(|v| v / denom).collect();
        let len = p.len();
        for v in &mut p[1..len - 1] {
            *v *= 2.0;
        }
        p
    }
}

fn write_wav_f32_header(f: &mut File, channels: u16, rate: u32, frames: u32) -> Result<()> {
    let raw = frames * channels as u32 * 4;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + raw).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&3u16.to_le_bytes())?;
    f.write_all(&channels.to_le_bytes())?;
    f.write_all(&rate.to_le_bytes())?;
    f.write_all(&(rate * channels as u32 * 4).to_le_bytes())?;
    f.write_all(&(channels * 4).to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&raw.to_le_bytes())?;
    Ok(())
}

pub fn tier(depth_db: f64) -> (&'static str, &'static str) {
    if depth_db >= 300.0 {
        (
            "identical",
            "identical after alignment: the two outputs match to floating-point rounding",
        )
    } else if depth_db >= 100.0 {
        ("d100", "depth band 100 dB or more")
    } else if depth_db >= 80.0 {
        ("d80", "depth band 80 to 100 dB")
    } else if depth_db >= 60.0 {
        ("d60", "depth band 60 to 80 dB")
    } else if depth_db >= 40.0 {
        ("d40", "depth band 40 to 60 dB")
    } else if depth_db >= 20.0 {
        ("d20", "depth band 20 to 40 dB, which usually means different filters or phase (see the bands)")
    } else {
        (
            "d0",
            "depth band under 20 dB: check the alignment and the level match first",
        )
    }
}

pub fn verdict(channels: &[Value], trust: &Value) -> Value {
    if trust["untrustworthy"].as_bool() == Some(true) {
        return json!({
            "tier": "untrustworthy",
            "headline": format!("The alignment could not be trusted, so no depth band is given: {}.", trust["reason"].as_str().unwrap_or("")),
            "details": ["Check that both devices decoded the same source and channels, and that --max-delay covers the delay."],
            "depth_db": Value::Null,
            "channel": channels[0]["channel"],
        });
    }
    let worst = channels
        .iter()
        .min_by(|a, b| {
            a["null_depth_db"]
                .as_f64()
                .unwrap()
                .total_cmp(&b["null_depth_db"].as_f64().unwrap())
        })
        .unwrap();
    let depth = worst["null_depth_db"].as_f64().unwrap();
    let (mut tid, mut text) = tier(depth);
    let same = |c: &Value| {
        c["polarity_inverted"] == false
            && c["gain_db"]
                .as_f64()
                .is_some_and(|g| g.abs() <= SAME_GAIN_DB)
    };
    if tid == "identical" && !channels.iter().all(same) {
        // the shape is the same, the output is not
        (tid, text) = (
            "d100",
            "the same signal, but not at the same level or polarity",
        );
    }
    let head = if tid == "identical" {
        "Identical after alignment: the difference is zero to floating-point rounding.".to_string()
    } else {
        format!(
            "Difference {:.0} dB relative to the music (null depth {depth:.0} dB): {text}.",
            -depth
        )
    };
    let mut details = Vec::new();
    for c in channels {
        if c["polarity_inverted"].as_bool() == Some(true) {
            details.push(format!(
                "Channel {}: device B has inverted polarity; it was flipped before subtracting.",
                c["channel"]
            ));
        }
        let g = c["gain_db"].as_f64().unwrap_or(0.0);
        if g.abs() >= 0.0005 {
            let dir = if g < 0.0 { "above" } else { "below" };
            details.push(format!(
                "Channel {}: the fitted gain of device B is {:.3} dB {dir} that of device A.",
                c["channel"],
                g.abs()
            ));
        }
    }
    json!({"tier": tid, "headline": head, "details": details, "depth_db": depth, "channel": worst["channel"]})
}

pub fn apply_format_limit(
    mut v: Value,
    ch: &Value,
    formats: &[(&str, &AudioFormat, f64)],
) -> Value {
    let mut hits = Vec::new();
    let band_hi = ch["null_band_hz"][1]
        .as_f64()
        .unwrap_or(BAND_HZ)
        .min(BAND_HZ);
    let diff = ch["diff_rms_audio_dbfs"].as_f64().unwrap_or(FLOOR_DB);
    for &(name, fmt, gain_db) in formats {
        if !fmt.limits_result() {
            continue;
        }
        let lsb = 2f64.powi(1 - fmt.bits as i32);
        let noise = 10.0
            * (lsb * lsb / 12.0 * (band_hi / (fmt.rate as f64 / 2.0)).min(1.0)).log10()
            + gain_db;
        if diff >= noise - 6.0 && diff <= noise + TPDF_COST_DB + 6.0 {
            hits.push((name, fmt.bits, noise));
        }
    }
    if hits.is_empty() {
        return v;
    }
    let &(name, bits, noise) = hits.iter().max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
    let ceiling = ch["music_rms_audio_dbfs"].as_f64().unwrap_or(0.0) - noise;
    v["format_limited"] = json!(hits.iter().map(|h| h.0).collect::<Vec<_>>());
    v["details"].as_array_mut().unwrap().push(json!(format!(
        "{name} wrote {bits}-bit integer PCM; rounding noise alone is about {noise:.0} dBFS, capping null depth at about {ceiling:.0} dB."
    )));
    v
}

/// Compare two same-rate tracks block-by-block and return the null-test JSON result.
pub fn compare(
    a: &ArrayTrack,
    b: &ArrayTrack,
    opts: &NullOptions,
    diff_wav: Option<&Path>,
) -> Result<Value> {
    if a.channels() != b.channels() {
        return Err(Error::Invalid(format!(
            "the devices gave {} and {} channels; the null test needs the same layout",
            a.channels(),
            b.channels()
        )));
    }
    if a.rate != b.rate {
        return Err(Error::Invalid(format!(
            "tracks have different sample rates ({} and {} Hz); resample to a common rate first",
            a.rate, b.rate
        )));
    }
    for (name, t) in [("A", a), ("B", b)] {
        if t.data.iter().flatten().any(|v| !v.is_finite()) {
            return Err(Error::Invalid(format!(
                "track {name} has a sample that is not a number or is infinite"
            )));
        }
    }
    let fc = a.rate;
    let fcf = fc as f64;
    let length = a.length().min(b.length());
    let mut n0 = (opts.start.max(opts.trim_start) * fcf).round_ties_even() as usize;
    let mut n1 = length.saturating_sub((opts.trim_end * fcf).round_ties_even() as usize);
    if let Some(dur) = opts.duration {
        n1 = n1.min(((opts.start + dur) * fcf).round_ties_even() as usize);
    }
    let fmax = 0.45 * fcf;
    let band_hi = opts.band_hz.min(fmax);
    let nfft = (1usize << (0.75 * fcf).log2().round() as u32).max(1 << 15);
    let hop = nfft / 2;
    let block = BLOCK.div_ceil(hop) * hop;
    let mut ests = Vec::new();
    for ch in 0..a.channels() {
        ests.push(estimate_delay(
            a,
            b,
            ch,
            n0,
            n1,
            fcf,
            opts.max_delay,
            (BAND_LO_HZ, band_hi),
        )?);
    }
    let d_min = ests
        .iter()
        .map(|e| e["delay_samples"].as_f64().unwrap())
        .fold(f64::INFINITY, f64::min);
    let d_max = ests
        .iter()
        .map(|e| e["delay_samples"].as_f64().unwrap())
        .fold(f64::NEG_INFINITY, f64::max);
    n0 = n0.max((FRAC_HALF as isize + 1 - d_min.floor() as isize).max(0) as usize);
    n1 = n1.min(a.length()).min(
        b.length()
            .saturating_sub(d_max.ceil() as usize + FRAC_HALF + 1),
    );
    if n1 <= n0 || n1 - n0 < 4 * nfft {
        return Err(Error::Invalid(
            "too little audio is left after trimming and alignment; reduce --trim-start/--trim-end"
                .into(),
        ));
    }
    let total = n1 - n0;
    let mut thirds = third_octave_bands(fmax, 17.0);
    // the last whole band can end below the audio band's edge (17.96 kHz at 44.1 and 48 kHz): what is left is a band as well
    if let Some(&(_, _, top)) = thirds.last() {
        if top < band_hi {
            thirds.push(((top * fmax).sqrt(), top, fmax));
        }
    }
    let mut bands = Vec::new();
    for (c, lo, hi) in thirds {
        // the lowest band holds 20 Hz, the edge that is stated: only its part above that counts
        let lo = lo.max(BAND_LO_HZ);
        if lo < band_hi && band_hi < hi {
            bands.push(((lo * band_hi).sqrt(), lo, band_hi));
            bands.push(((band_hi * hi).sqrt(), band_hi, hi));
        } else {
            bands.push((c, lo, hi));
        }
    }
    let win = hann(nfft, false);
    let sel_max = (0..=nfft / 2)
        .take_while(|&k| k as f64 * fcf / nfft as f64 <= band_hi)
        .count();
    let nch = a.channels();
    let mut gains = vec![1.0; nch];
    let mut pols = vec![1.0; nch];
    let mut corrs = vec![0.0; nch];
    for ch in 0..nch {
        let dl = ests[ch]["delay_samples"].as_f64().unwrap();
        let (mut aa, mut bb, mut ab) = (0.0f64, 0.0f64, 0.0f64);
        let mut s = n0;
        let mut ba = vec![0.0; nfft];
        let mut bbuf = vec![0.0; nfft];
        while s < n1 {
            let e = (s + block).min(n1);
            let ext = (e + hop).min(n1);
            let xa = a.read(ch, s as isize, ext as isize);
            let xb = shifted(b, ch, s as isize, ext as isize, dl);
            if xa.len() >= nfft {
                let nf = (xa.len() - nfft) / hop + 1;
                for i in 0..nf {
                    let o = i * hop;
                    for j in 0..nfft {
                        ba[j] = xa[o + j] * win[j];
                        bbuf[j] = xb[o + j] * win[j];
                    }
                    let fa = rfft(&ba, nfft);
                    let fb = rfft(&bbuf, nfft);
                    for k in 0..sel_max {
                        aa += fa[k].norm_sqr();
                        bb += fb[k].norm_sqr();
                        ab += (fa[k] * fb[k].conj()).re;
                    }
                }
            }
            s = e;
        }
        let raw_sign = if ab >= 0.0 { 1.0 } else { -1.0 };
        pols[ch] = if opts.polarity_auto { raw_sign } else { 1.0 };
        corrs[ch] = if aa > 0.0 && bb > 0.0 {
            ab / (aa * bb).sqrt()
        } else {
            0.0
        };
        gains[ch] = if opts.gain_match && bb > 0.0 {
            ab.abs() / bb
        } else {
            1.0
        };
    }
    let mut wavf = if let Some(p) = diff_wav {
        let mut f = File::create(p)?;
        write_wav_f32_header(&mut f, nch as u16, fc, total as u32)?;
        Some(f)
    } else {
        None
    };
    let wgain = 10f64.powf(opts.diff_gain_db / 20.0);
    let mut dd = vec![0.0; nch];
    let mut ea = vec![0.0; nch];
    let mut pk_d = vec![0.0f64; nch];
    let mut pk_a = vec![0.0f64; nch];
    let mut pa: Vec<Psd> = (0..nch).map(|_| Psd::new(nfft)).collect();
    let mut pd: Vec<Psd> = (0..nch).map(|_| Psd::new(nfft)).collect();
    let mut sec_a: Vec<BTreeMap<usize, (f64, usize)>> = (0..nch).map(|_| BTreeMap::new()).collect();
    let mut sec_d: Vec<BTreeMap<usize, (f64, usize)>> = (0..nch).map(|_| BTreeMap::new()).collect();
    let mut s = n0;
    while s < n1 {
        let e = (s + block).min(n1);
        let ext = (e + hop).min(n1);
        let m = e - s;
        let mut ds = Vec::with_capacity(nch);
        for ch in 0..nch {
            let dl = ests[ch]["delay_samples"].as_f64().unwrap();
            let xa = a.read(ch, s as isize, ext as isize);
            let xb = shifted(b, ch, s as isize, ext as isize, dl);
            let xd: Vec<f64> = xa
                .iter()
                .zip(&xb)
                .map(|(x, y)| x - gains[ch] * pols[ch] * y)
                .collect();
            for i in 0..m {
                let av = xa[i];
                let dv = xd[i];
                ea[ch] += av * av;
                dd[ch] += dv * dv;
                pk_a[ch] = pk_a[ch].max(av.abs());
                pk_d[ch] = pk_d[ch].max(dv.abs());
                let sec = (s - n0 + i) / fc as usize;
                let ea_s = sec_a[ch].entry(sec).or_insert((0.0, 0));
                ea_s.0 += av * av;
                ea_s.1 += 1;
                let ed_s = sec_d[ch].entry(sec).or_insert((0.0, 0));
                ed_s.0 += dv * dv;
                ed_s.1 += 1;
            }
            pa[ch].add(&xa);
            pd[ch].add(&xd);
            ds.push(xd);
        }
        if let Some(ref mut f) = wavf {
            let mut raw = Vec::with_capacity(m * nch * 4);
            for i in 0..m {
                for ch_buf in &ds {
                    raw.extend_from_slice(&((ch_buf[i] * wgain) as f32).to_le_bytes());
                }
            }
            f.write_all(&raw)?;
        }
        s = e;
    }
    let freqs: Vec<f64> = (0..=nfft / 2)
        .map(|k| k as f64 * fcf / nfft as f64)
        .collect();
    let mut out_ch = Vec::with_capacity(nch);
    for ch in 0..nch {
        let p_a = pa[ch].power();
        let p_d = pd[ch].power();
        let mut brows = Vec::new();
        let mut am = 0.0;
        let mut ad = 0.0;
        for &(c, lo, hi) in &bands {
            let sa: f64 = p_a
                .iter()
                .zip(&freqs)
                .filter(|(_, &hz)| hz >= lo && hz < hi)
                .map(|(v, _)| v)
                .sum();
            let sd: f64 = p_d
                .iter()
                .zip(&freqs)
                .filter(|(_, &hz)| hz >= lo && hz < hi)
                .map(|(v, _)| v)
                .sum();
            let la = db(sa);
            let ld = db(sd);
            let us = lo >= opts.band_hz;
            if !us {
                am += 10f64.powf(la / 10.0);
                ad += 10f64.powf(ld / 10.0);
            }
            brows.push(json!({"centre_hz": (c * 10.0).round() / 10.0, "low_hz": (lo * 10.0).round() / 10.0, "high_hz": (hi * 10.0).round() / 10.0, "music_dbfs": la, "diff_dbfs": ld, "depth_db": la - ld, "ultrasonic": us}));
        }
        let mut secs = Vec::new();
        for (&k, &(sa, na)) in &sec_a[ch] {
            if (na as f64) < 0.25 * fcf {
                continue;
            }
            let &(sd, nd) = sec_d[ch].get(&k).unwrap_or(&(0.0, 1));
            let (ra, rd) = (db(sa / na as f64), db(sd / nd as f64));
            secs.push(json!({"t_s": k, "music_dbfs": ra, "diff_dbfs": rd, "depth_db": ra - rd}));
        }
        let music = db(ea[ch] / total as f64);
        let diff = db(dd[ch] / total as f64);
        let audio_music = db(am);
        let audio_diff = db(ad);
        let dl = ests[ch]["delay_samples"].as_f64().unwrap();
        out_ch.push(json!({
            "channel": ch,
            "delay_samples": dl,
            "delay_us": dl / fcf * 1e6,
            "delay_spread_samples": ests[ch]["spread_samples"],
            "delay_segments": ests[ch]["segments"],
            "polarity_inverted": pols[ch] < 0.0,
            "raw_correlation": corrs[ch],
            "gain": gains[ch],
            "gain_db": if gains[ch] > 0.0 { 20.0 * gains[ch].log10() } else { FLOOR_DB },
            "correlation": corrs[ch].abs(),
            "one_minus_correlation": 1.0 - corrs[ch].abs(),
            "music_rms_audio_dbfs": audio_music,
            "diff_rms_audio_dbfs": audio_diff,
            "music_rms_dbfs": music,
            "music_peak_dbfs": db(pk_a[ch] * pk_a[ch]),
            "diff_rms_dbfs": diff,
            "diff_peak_dbfs": db(pk_d[ch] * pk_d[ch]),
            "alignment_peak_correlation": ests[ch]["peak_correlation"],
            "null_band_hz": [BAND_LO_HZ, band_hi],
            "null_depth_fullband_db": music - diff,
            "null_depth_db": audio_music - audio_diff,
            "identical": dd[ch] <= 1e-30 * ea[ch],
            "bands": brows,
            "seconds": secs,
        }));
    }
    let low = (0..nch)
        .map(|c| {
            ests[c]["peak_correlation"]
                .as_f64()
                .unwrap()
                .min(corrs[c].abs())
        })
        .fold(f64::INFINITY, f64::min);
    let spread = ests
        .iter()
        .map(|e| e["spread_samples"].as_f64().unwrap())
        .fold(0.0f64, f64::max);
    let reason = if low < MIN_CORRELATION {
        json!(format!(
            "the in-band correlation after alignment is {low:.2}, below {MIN_CORRELATION}"
        ))
    } else if spread > MAX_DELAY_SPREAD {
        json!(format!("the delay between the two moves by {spread:.2} samples along the track, more than {MAX_DELAY_SPREAD}"))
    } else {
        Value::Null
    };
    let trust = json!({
        "untrustworthy": !reason.is_null(),
        "reason": reason,
        "min_correlation": low,
        "min_correlation_limit": MIN_CORRELATION,
        "delay_spread_samples": spread,
        "delay_spread_limit": MAX_DELAY_SPREAD,
    });
    let mut v = verdict(&out_ch, &trust);
    let length_ms = (b.length() as f64 - a.length() as f64) / fcf * 1000.0;
    if length_ms.abs() > 1.0 {
        v["details"].as_array_mut().unwrap().push(json!(format!(
            "Device B wrote {:.1} ms {} than device A; only the shorter length was compared.",
            length_ms.abs(),
            if length_ms > 0.0 { "more" } else { "less" }
        )));
    }
    let limits = match &opts.limits {
        Some(l) => Some(judge(&out_ch, &trust, length_ms, l)?),
        None => None,
    };
    let mut res = json!({
        "common_rate": fc,
        "trust": trust,
        "verdict": v,
        "null_band_hz": [BAND_LO_HZ, band_hi],
        "samples": total,
        "lengths": [a.length(), b.length()],
        "seconds": total as f64 / fcf,
        "range_s": [n0 as f64 / fcf, n1 as f64 / fcf],
        "analysis_band_hz": fmax,
        "nfft": nfft,
        "bin_hz": fcf / nfft as f64,
        "channels": out_ch,
    });
    if let Some(l) = limits {
        res["limits"] = l;
    }
    Ok(res)
}

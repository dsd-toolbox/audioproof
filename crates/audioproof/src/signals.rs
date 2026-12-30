//! Deterministic test-signal generators (port of `signals.py`). Same expression order as the
//! Python so the values agree to the last bit where numpy's `sin`/`exp` and the C library's agree;
//! `tests/m2.rs` records how many elements differ and by how many ulp.

use crate::levels::{db_to_amp, ref_dbfs};
use std::f64::consts::PI;

pub const MT_TONES: usize = 32;
pub const MT_F_LO: f64 = 17.6;
pub const MT_F_HI: f64 = 21400.0;

fn arange(n: usize) -> impl Iterator<Item = f64> {
    (0..n).map(|i| i as f64)
}

/// Python's `round()`: ties to even.
fn pyround(x: f64) -> f64 {
    x.round_ties_even()
}

/// Nearest frequency with an odd whole number of cycles in `nfft` samples.
pub fn coherent_freq(f: f64, fs: f64, nfft: usize) -> f64 {
    let mut k = (pyround(f * nfft as f64 / fs) as i64).max(1);
    if k % 2 == 0 {
        k += if f * nfft as f64 / fs >= k as f64 {
            1
        } else {
            -1
        };
    }
    k as f64 * fs / nfft as f64
}

pub fn silence(n: usize) -> Vec<f64> {
    vec![0.0; n]
}

/// `db_to_amp(level) * sin(2 pi f t + phase)`, `t = k / fs`.
pub fn sine(f: f64, level_dbfs: f64, fs: f64, n: usize, phase: f64) -> Vec<f64> {
    sine_piece(f, level_dbfs, fs, 0..n, phase)
}

/// The samples `range` of [`sine`], the same to the last bit, for a tone that is made in pieces.
pub(crate) fn sine_piece(
    f: f64,
    level_dbfs: f64,
    fs: f64,
    range: std::ops::Range<usize>,
    phase: f64,
) -> Vec<f64> {
    let a = db_to_amp(level_dbfs);
    let c = 2.0 * PI * f;
    range
        .map(|k| a * (c * (k as f64 / fs) + phase).sin())
        .collect()
}

/// Silence, a raised-cosine ramp in and out, and tail silence.
pub fn with_lead(x: &[f64], fs: f64, lead: f64, tail: f64, ramp: f64) -> Vec<f64> {
    let mut x = x.to_vec();
    let r = (ramp * fs) as usize;
    if r > 0 {
        let w: Vec<f64> = arange(r)
            .map(|k| 0.5 - 0.5 * (PI * k / r as f64).cos())
            .collect();
        for i in 0..r {
            x[i] *= w[i];
        }
        let n = x.len();
        for i in 0..r {
            x[n - r + i] *= w[r - 1 - i];
        }
    }
    let mut out = vec![0.0; (lead * fs) as usize];
    out.extend(x);
    out.extend(vec![0.0; (tail * fs) as usize]);
    out
}

/// Inverse of [`with_lead`]'s margins.
pub fn trim(x: &[f64], fs: f64, lead: f64, tail: f64) -> Vec<f64> {
    x[(lead * fs) as usize..x.len() - (tail * fs) as usize].to_vec()
}

/// Exponential sine sweep and its inverse filter. Returns `(x, inverse)`.
pub fn sweep(f0: f64, f1: f64, level_dbfs: f64, fs: f64, dur: f64) -> (Vec<f64>, Vec<f64>) {
    let n = (dur * fs) as usize;
    let t: Vec<f64> = arange(n).map(|k| k / fs).collect();
    let r = (f1 / f0).ln();
    let mut x: Vec<f64> = t
        .iter()
        .map(|&t| (2.0 * PI * f0 * dur / r * ((t / dur * r).exp() - 1.0)).sin())
        .collect();
    let m = (0.01 * fs) as usize;
    let w: Vec<f64> = arange(m)
        .map(|k| 0.5 - 0.5 * (PI * k / m as f64).cos())
        .collect();
    for i in 0..m {
        x[i] *= w[i];
        x[n - m + i] *= w[m - 1 - i];
    }
    let a = db_to_amp(level_dbfs);
    for v in x.iter_mut() {
        *v *= a;
    }
    let inv = (0..n)
        .map(|i| x[n - 1 - i] / (t[i] / dur * r).exp())
        .collect();
    (x, inv)
}

pub fn impulse(n: usize, level_dbfs: f64, pos: Option<usize>) -> Vec<f64> {
    let mut x = vec![0.0; n];
    x[pos.unwrap_or(n / 2)] = db_to_amp(level_dbfs);
    x
}

pub fn step(n: usize, level_dbfs: f64, pos: Option<usize>) -> Vec<f64> {
    let mut x = vec![0.0; n];
    let a = db_to_amp(level_dbfs);
    for v in x[pos.unwrap_or(n / 2)..].iter_mut() {
        *v = a;
    }
    x
}

pub fn two_tone(f1: f64, f2: f64, a1_db: f64, a2_db: f64, fs: f64, n: usize) -> Vec<f64> {
    let (a, b) = (sine(f1, a1_db, fs, n, 0.0), sine(f2, a2_db, fs, n, 0.0));
    a.iter().zip(&b).map(|(x, y)| x + y).collect()
}

/// 60 Hz + 7 kHz, 4:1 amplitude, summed peak `level_dbfs`. Returns `(x, (f1, f2))`.
pub fn smpte(fs: f64, n: usize, nfft: usize, level_dbfs: f64) -> (Vec<f64>, (f64, f64)) {
    let (f1, f2) = (
        coherent_freq(60.0, fs, nfft),
        coherent_freq(7000.0, fs, nfft),
    );
    let a = db_to_amp(level_dbfs);
    let x = arange(n)
        .map(|k| (4.0 * (2.0 * PI * f1 * k / fs).sin() + (2.0 * PI * f2 * k / fs).sin()) / 5.0 * a)
        .collect();
    (x, (f1, f2))
}

/// Two equal tones, the sum peaking at `level_dbfs`.
pub fn ccif(
    fs: f64,
    n: usize,
    nfft: usize,
    f1: f64,
    f2: f64,
    level_dbfs: f64,
) -> (Vec<f64>, (f64, f64)) {
    let (g1, g2) = (coherent_freq(f1, fs, nfft), coherent_freq(f2, fs, nfft));
    let a = db_to_amp(level_dbfs);
    let x = arange(n)
        .map(|k| {
            let t = k / fs;
            ((2.0 * PI * g1 * t).sin() + (2.0 * PI * g2 * t).sin()) / 2.0 * a
        })
        .collect();
    (x, (g1, g2))
}

/// Coherent 15 kHz tone (footprint test 17).
pub fn tone_15k(fs: f64, n: usize, nfft: usize, level_dbfs: f64) -> (Vec<f64>, f64) {
    let f = coherent_freq(15000.0, fs, nfft);
    (sine(f, level_dbfs, fs, n, 0.0), f)
}

/// `numpy.geomspace(start, stop, num)`.
fn geomspace(start: f64, stop: f64, num: usize) -> Vec<f64> {
    let (ls, le) = (start.log10(), stop.log10());
    let y = dsd_signal::window::linspace(ls, le, num);
    let mut r: Vec<f64> = y.iter().map(|&v| 10f64.powf(v)).collect();
    r[0] = start;
    r[num - 1] = stop;
    r
}

/// 32 log-spaced tones from 17.6 Hz to 21.4 kHz snapped to distinct bins. Returns `(freqs, bins)`.
pub fn multitone_freqs(fs: f64, nfft: usize) -> (Vec<f64>, Vec<usize>) {
    let f = geomspace(MT_F_LO, MT_F_HI, MT_TONES);
    let mut k: Vec<i64> = f
        .iter()
        .map(|&v| pyround(v * nfft as f64 / fs) as i64)
        .collect();
    k.sort();
    k.dedup();
    let mut out = vec![k[0].max(1) as usize];
    for &v in &k[1..] {
        let v = v.max(1) as usize;
        let last = *out.last().unwrap();
        out.push(v.max(last + 2));
    }
    (
        out.iter().map(|&b| b as f64 * fs / nfft as f64).collect(),
        out,
    )
}

/// The shared 32-tone multitone of `data/multitone32.json`. Returns `(x, freqs, bins)`; `n` and `fs` default to one period at 352.8 kHz.
pub fn multitone_standard(
    level_dbfs: f64,
    n: Option<usize>,
    fs: Option<f64>,
) -> (Vec<f64>, Vec<f64>, Vec<usize>) {
    multitone_delayed(level_dbfs, n, fs, 0.0)
}

/// [`multitone_standard`] read `delay` seconds later. The level is set by the peak without the delay, so every tone keeps its
/// level whatever the delay is.
pub fn multitone_delayed(
    level_dbfs: f64,
    n: Option<usize>,
    fs: Option<f64>,
    delay: f64,
) -> (Vec<f64>, Vec<f64>, Vec<usize>) {
    let d: serde_json::Value =
        serde_json::from_str(include_str!("../data/multitone32.json")).expect("multitone32.json");
    let nfft = d["fft_points"].as_u64().unwrap();
    let fs_ref = d["analysis_fs"].as_f64().unwrap();
    let fs = fs.unwrap_or(fs_ref);
    let n = n.unwrap_or((nfft as f64 * fs / fs_ref) as usize);
    let f: Vec<f64> = d["freqs_hz"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let ph: Vec<f64> = d["phases_rad"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let amp = d["unit_peak_amplitude"].as_f64().unwrap();
    let sum = |delay: f64| {
        let mut x = vec![0.0; n];
        for (fi, pi) in f.iter().zip(&ph) {
            let c = 2.0 * PI * fi;
            for (k, xv) in x.iter_mut().enumerate() {
                let t = k as f64 / fs + delay;
                *xv += amp * (c * t + pi).sin();
            }
        }
        x
    };
    let mut x = sum(0.0);
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if delay != 0.0 {
        x = sum(delay);
    }
    let a = db_to_amp(level_dbfs);
    let x = x.iter().map(|v| v * a / peak).collect();
    let bins = d["bins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as usize)
        .collect();
    (x, f, bins)
}

/// J-Test: fs/4 tone plus a +/-1 LSB square wave at fs/192.
pub fn jtest(n: usize, bits: u32, level_dbfs: f64) -> Vec<f64> {
    let a = db_to_amp(level_dbfs);
    let q = 2f64.powi(bits as i32 - 1);
    (0..n)
        .map(|t| {
            let tone = a * (2.0 * PI * 0.25 * t as f64).sin();
            let sq = if (t / 96) % 2 == 0 { 1.0 } else { -1.0 } / q;
            pyround((tone + sq) * q) / q
        })
        .collect()
}

/// Stepped coherent sine for linearity. Returns the signal and `(level, start, stop)` marks.
pub fn level_steps(
    f: f64,
    fs: f64,
    nfft: usize,
    start_dbfs: f64,
    stop_dbfs: f64,
    step_db: f64,
    seg_s: f64,
) -> (Vec<f64>, Vec<(f64, usize, usize)>) {
    let f = coherent_freq(f, fs, nfft);
    // numpy.arange(start, stop - 1e-9, -step)
    let stop = stop_dbfs - 1e-9;
    let delta = (start_dbfs + -step_db) - start_dbfs;
    let len = ((stop - start_dbfs) / -step_db).ceil().max(0.0) as usize;
    let seg = (seg_s * fs) as usize;
    let mut out = vec![];
    let mut marks = vec![];
    for i in 0..len {
        let lv = start_dbfs + i as f64 * delta;
        out.extend(sine(f, lv, fs, seg, 0.0));
        marks.push((lv, i * seg, (i + 1) * seg));
    }
    (out, marks)
}

pub fn polarity_pulse(n: usize, level_dbfs: f64) -> Vec<f64> {
    let mut x = vec![0.0; n];
    let m = 10;
    let a = db_to_amp(level_dbfs);
    for i in 0..m {
        x[n / 2 + i] = a * (PI * (i as f64 + 0.5) / m as f64).sin();
    }
    x
}

/// Sine at the 71.43 % peak level.
pub fn peak_sine(f: f64, fs: f64, n: usize) -> Vec<f64> {
    sine(f, crate::levels::peak_dbfs(), fs, n, 0.0)
}

/// `REF_DBFS`, the default level of most stimuli.
pub const REF: fn() -> f64 = ref_dbfs;

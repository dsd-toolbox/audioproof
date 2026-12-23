//! FFT convolution (`scipy.signal.fftconvolve`, `scipy.signal.oaconvolve`).

use crate::fft::{irfft, next_fast_len, rfft};
use crate::special::lambertw_m1;
use num_complex::Complex64;

/// Output shape, as `scipy.signal` modes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Full,
    Same,
    Valid,
}

fn crop(full: Vec<f64>, s1: usize, s2: usize, mode: Mode) -> Vec<f64> {
    match mode {
        Mode::Full => full,
        Mode::Same => {
            let start = (full.len() - s1) / 2;
            full[start..start + s1].to_vec()
        }
        Mode::Valid => {
            let n = s1 - s2 + 1;
            let start = (full.len() - n) / 2;
            full[start..start + n].to_vec()
        }
    }
}

/// `scipy.signal.fftconvolve(a, b, mode)` (1-D, real). rel 1e-14 against scipy (the FFT library differs).
/// In `Valid` mode the longer input is the first, as scipy swaps them.
pub fn fftconvolve(a: &[f64], b: &[f64], mode: Mode) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    let (a, b) = if mode == Mode::Valid && b.len() > a.len() {
        (b, a)
    } else {
        (a, b)
    };
    let (s1, s2) = (a.len(), b.len());
    let full_len = s1 + s2 - 1;
    let n = next_fast_len(full_len);
    let fa = rfft(a, n);
    let fb = rfft(b, n);
    let prod: Vec<Complex64> = fa.iter().zip(&fb).map(|(x, y)| x * y).collect();
    let mut full = irfft(&prod, n);
    full.truncate(full_len);
    crop(full, s1, s2, mode)
}

/// `scipy.signal.oaconvolve(a, b)` in `full` mode: overlap-add with scipy's block-size rule
/// (falls back to one FFT when the inputs are alike in length). rel 1e-14 against scipy.
pub fn oaconvolve(a: &[f64], b: &[f64]) -> Vec<f64> {
    if a.is_empty() || b.is_empty() {
        return vec![];
    }
    let (s1, s2) = (a.len(), b.len());
    let fallback = |a: &[f64], b: &[f64]| fftconvolve(a, b, Mode::Full);
    if s1 == s2 || s1 == 1 || s2 == 1 {
        return fallback(a, b);
    }
    let (x, h) = if s2 > s1 { (b, a) } else { (a, b) };
    let (l1, l2) = (x.len(), h.len());
    if l2 as f64 >= l1 as f64 / 2.0 {
        return fallback(a, b);
    }
    let overlap = l2 - 1;
    let ov = overlap as f64;
    let opt = -ov * lambertw_m1(-1.0 / (2.0 * std::f64::consts::E * ov));
    let block = next_fast_len(opt.ceil() as usize);
    if block >= l1 {
        return fallback(a, b);
    }
    let step = block - l2 + 1;
    let fh = rfft(h, block);
    let out_len = l1 + l2 - 1;
    let mut out = vec![0.0; out_len];
    let mut start = 0;
    while start < l1 {
        let end = (start + step).min(l1);
        let fx = rfft(&x[start..end], block);
        let prod: Vec<Complex64> = fx.iter().zip(&fh).map(|(p, q)| p * q).collect();
        let y = irfft(&prod, block);
        let take = (out_len - start).min(block);
        for i in 0..take {
            out[start + i] += y[i];
        }
        start += step;
    }
    out
}

//! Filters and test signals that AES17-2020 asks for, by clause.
//!
//! [`crate::filtered`] measures PCM converters with them. A tool here says nothing about a figure made with it. That figure may
//! carry a clause number only when every requirement of the clause is met. `docs/aes17.md` compares the present figures
//! with the standard; the limits below are the ones given there.
//!
//! The filters return only the samples that the ends of the record do not touch, so an RMS over all of the output is right.

use crate::error::{Error, Result};
use crate::measure::{tpdf, DITHER_LSB};
use crate::rng::Pcg64;
use crate::signals::sine;
use dsd_signal::conv::oaconvolve;
use dsd_signal::fft::{irfft, next_fast_len};
use dsd_signal::fir::firwin_lowpass;
use dsd_signal::iir::sosfilt_inplace;
use dsd_signal::window::{hann, Window};
use dsd_signal::Complex64;
use std::f64::consts::PI;

/// The single mid-band test tone, Hz.
pub const TONE_HZ: f64 = 997.0;
/// The upper band edge that the low-pass is made for, Hz.
pub const BAND_EDGE_HZ: f64 = 20_000.0;
/// From here up the low-pass holds back 60 dB or more, Hz.
const STOP_HZ: f64 = 24_000.0;
/// The Q of the notch: the standard allows 1.2 to 3.
pub const NOTCH_Q: f64 = 2.0;

/// `x` through a linear-phase filter with an odd number of taps, without the ends.
fn fir(x: &[f64], taps: &[f64]) -> Result<Vec<f64>> {
    if x.len() < taps.len() {
        return Err(too_short(x.len(), taps.len()));
    }
    let mut y = oaconvolve(x, taps);
    y.truncate(x.len());
    y.drain(..taps.len() - 1);
    Ok(y)
}

fn too_short(have: usize, need: usize) -> Error {
    Error::Invalid(format!(
        "a record of {have} samples is too short for this filter, which needs {need}"
    ))
}

fn check_rate(fs: f64) -> Result<()> {
    if fs.is_finite() && fs > 2.0 * BAND_EDGE_HZ {
        return Ok(());
    }
    Err(Error::Invalid(format!(
        "a sample rate of {fs} Hz does not hold the band up to {BAND_EDGE_HZ} Hz"
    )))
}

/// The low-pass of clause 5.2.5 for a band edge of 20 kHz: within 0.1 dB up to 20 kHz, more than 60 dB down from 24 kHz.
/// Up to a sample rate of 48 kHz there is nothing above 24 kHz to remove, and the samples come back unchanged.
pub fn low_pass(x: &[f64], fs: f64) -> Result<Vec<f64>> {
    check_rate(fs)?;
    if fs <= 2.0 * STOP_HZ {
        return Ok(x.to_vec());
    }
    // Kaiser's formulas for 100 dB: far below the limit, so that what is left of loud ultrasonic noise does not count
    const DOWN_DB: f64 = 100.0;
    let width = 2.0 * PI * (STOP_HZ - BAND_EDGE_HZ) / fs;
    let taps = ((DOWN_DB - 7.95) / (2.285 * width)).ceil() as usize + 1;
    let middle = 0.5 * (BAND_EDGE_HZ + STOP_HZ);
    let window = Window::Kaiser(0.1102 * (DOWN_DB - 8.7));
    fir(x, &firwin_lowpass(taps | 1, middle / (fs / 2.0), window))
}

/// The notch of clause 5.2.8 at `hz`, with a Q of [`NOTCH_Q`]. The time in which it settles is left out at the start.
pub fn notch(x: &[f64], fs: f64, hz: f64) -> Result<Vec<f64>> {
    if !(fs.is_finite() && hz > 0.0 && hz < fs / 2.0) {
        return Err(Error::Invalid(format!(
            "no notch at {hz} Hz with a sample rate of {fs} Hz"
        )));
    }
    let w = 2.0 * PI * hz / fs;
    // the width between the points 3 dB down is hz / Q on the scale of the samples, not of an analogue model
    let half = (0.5 * w / NOTCH_Q).tan();
    let (gain, turn) = (1.0 / (1.0 + half), -2.0 * w.cos());
    let section = [
        gain,
        gain * turn,
        gain,
        1.0,
        gain * turn,
        gain * (1.0 - half),
    ];
    // the start dies away with the radius of the poles: 200 dB
    let radius = section[5].abs().sqrt();
    let settled = if radius > 0.0 {
        (1e-10f64.ln() / radius.ln()).ceil() as usize
    } else {
        2
    };
    if x.len() <= settled {
        return Err(too_short(x.len(), settled + 1));
    }
    let mut y = x.to_vec();
    sosfilt_inplace(&[section], &mut y);
    y.drain(..settled);
    Ok(y)
}

/// The CCIR-RMS weighting of clause 5.2.7 in dB: the curve of ITU-R BS.468-4, set 5.6 dB lower, so that it is 0 dB at 2 kHz.
/// The reading is an RMS, not the quasi-peak of BS.468-4.
pub fn ccir_weight_db(f: f64) -> f64 {
    20.0 * ccir_weight(f).max(1e-30).log10()
}

/// The response of the network in BS.468-4, as polynomials in the frequency.
fn ccir_weight(f: f64) -> f64 {
    let curve = |f: f64| {
        let q = f * f;
        let even =
            ((-4.737338981378384e-24 * q + 2.043828333606125e-15) * q - 1.363894795463638e-7) * q
                + 1.0;
        let odd =
            ((1.306612257412824e-19 * q - 2.118150887518656e-11) * q + 5.559488023498642e-4) * f;
        f / even.hypot(odd)
    };
    curve(f) / curve(1000.0) * 10f64.powf(-5.6 / 20.0)
}

/// `x` through the weighting of [`ccir_weight_db`].
pub fn ccir_weighted(x: &[f64], fs: f64) -> Result<Vec<f64>> {
    check_rate(fs)?;
    // 0.2 s resolves the slope at 20 Hz
    let half = (0.1 * fs).ceil() as usize;
    let taps = 2 * half + 1;
    if x.len() < taps {
        return Err(too_short(x.len(), taps));
    }
    let mut n = next_fast_len(4 * taps);
    while n % 2 == 1 {
        n = next_fast_len(n + 1);
    }
    let response: Vec<Complex64> = (0..=n / 2)
        .map(|k| Complex64::new(ccir_weight(k as f64 * fs / n as f64), 0.0))
        .collect();
    let around_zero = irfft(&response, n);
    let h: Vec<f64> = hann(taps, true)
        .iter()
        .enumerate()
        .map(|(i, w)| w * around_zero[(i + n - half) % n])
        .collect();
    fir(x, &h)
}

/// `x` as whole steps of `bits` bits, with triangular dither of one step peak (clause 5.1.3). The dither alone, "digital zero",
/// is the result for a silent `x`. A sample that does not fit together with its dither is refused, not clipped.
pub fn dithered(x: &[f64], bits: u32, seed: u64) -> Result<Vec<f64>> {
    let most = highest_peak(bits)?;
    if x.iter().any(|v| v.is_nan() || v.abs() > most) {
        return Err(Error::Invalid(format!(
            "a sample above {most} of full scale leaves no room for the dither of {bits} bits"
        )));
    }
    let step = step(bits);
    let dither = tpdf(x.len(), &mut Pcg64::seed(seed));
    Ok(x.iter()
        .zip(dither)
        .map(|(v, d)| (v / step + d / DITHER_LSB).round_ties_even() * step)
        .collect())
}

fn step(bits: u32) -> f64 {
    2f64.powi(1 - bits as i32)
}

/// The highest peak of a signal that leaves room for the dither: positive full scale is one step below 1, the dither takes another.
pub(crate) fn highest_peak(bits: u32) -> Result<f64> {
    if (8..=32).contains(&bits) {
        return Ok(1.0 - 2.0 * step(bits));
    }
    Err(Error::Invalid(format!(
        "{bits} bits: a test signal has 8 to 32"
    )))
}

/// The dithered 997 Hz sine (clauses 3.12.1 and 5.1.3) at `level_dbfs`, where 0 dBFS is a sine whose peak is full scale. At the
/// very top the sine is lowered just so far that the dither fits: 0.0005 dB with 16 bits.
pub fn sine_997(level_dbfs: f64, bits: u32, fs: f64, n: usize, seed: u64) -> Result<Vec<f64>> {
    dithered(&undithered(TONE_HZ, level_dbfs, bits, fs, n)?, bits, seed)
}

/// A sine for [`dithered`], lowered at the very top as in [`sine_997`].
pub(crate) fn undithered(
    hz: f64,
    level_dbfs: f64,
    bits: u32,
    fs: f64,
    n: usize,
) -> Result<Vec<f64>> {
    if level_dbfs.is_nan() || level_dbfs > 0.0 {
        return Err(Error::Invalid(format!(
            "a sine of {level_dbfs} dBFS does not fit in a file of whole numbers"
        )));
    }
    if !(fs.is_finite() && fs > 2.0 * hz) {
        return Err(Error::Invalid(format!(
            "a sample rate of {fs} Hz does not hold a tone of {hz} Hz"
        )));
    }
    let top = 20.0 * highest_peak(bits)?.log10();
    let mut x = sine(hz, level_dbfs.min(top), fs, n, 0.0);
    // the way through decibels may end one rounding too high
    let most = highest_peak(bits)?;
    x.iter_mut().for_each(|v| *v = v.clamp(-most, most));
    Ok(x)
}

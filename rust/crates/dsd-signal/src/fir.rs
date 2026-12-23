//! FIR design (`scipy.signal.firwin`).

use crate::special::sinc;
use crate::window::{get_window, Window};
use std::f64::consts::PI;

/// `scipy.signal.firwin(numtaps, cutoff, window=..., pass_zero=true, fs=2)` for a single cutoff
/// (low-pass), `cutoff` in the same units as `fs / 2` (default fs = 2 gives 0..1 Nyquist-normalised).
///
/// Tolerance: the window is the only inexact part (Kaiser: 4 ulp from `i0`); with a Hann or
/// boxcar window it is bit-identical.
pub fn firwin_lowpass(numtaps: usize, cutoff: f64, window: Window) -> Vec<f64> {
    firwin_bands(numtaps, &[(0.0, cutoff)], window, 2.0, true)
}

/// `scipy.signal.firwin(numtaps, [lo, hi], pass_zero=false, fs=fs, window=...)`: band-pass.
pub fn firwin_bandpass(numtaps: usize, lo: f64, hi: f64, fs: f64, window: Window) -> Vec<f64> {
    let nyq = 0.5 * fs;
    firwin_bands(numtaps, &[(lo / nyq, hi / nyq)], window, 2.0, true)
}

/// `firwin`'s core: `bands` are (left, right) edges already normalised to Nyquist = 1; the
/// response is scaled to unity at the centre of the first band (at 0 or 1 for the edge bands).
/// Relative to scipy: rel 1e-14 with a Kaiser window, bit-identical in the other cases.
pub fn firwin_bands(
    numtaps: usize,
    bands: &[(f64, f64)],
    window: Window,
    _fs: f64,
    scale: bool,
) -> Vec<f64> {
    let alpha = 0.5 * (numtaps as f64 - 1.0);
    let m: Vec<f64> = (0..numtaps).map(|i| i as f64 - alpha).collect();
    let mut h = vec![0.0f64; numtaps];
    for &(left, right) in bands {
        for (hv, &mv) in h.iter_mut().zip(&m) {
            *hv += right * sinc(right * mv);
        }
        for (hv, &mv) in h.iter_mut().zip(&m) {
            *hv -= left * sinc(left * mv);
        }
    }
    let win = get_window(window, numtaps, false);
    for (hv, w) in h.iter_mut().zip(&win) {
        *hv *= w;
    }
    if scale {
        let (left, right) = bands[0];
        let sf = if left == 0.0 {
            0.0
        } else if right == 1.0 {
            1.0
        } else {
            0.5 * (left + right)
        };
        let s: f64 = h
            .iter()
            .zip(&m)
            .map(|(&hv, &mv)| hv * (PI * mv * sf).cos())
            .sum();
        for hv in h.iter_mut() {
            *hv /= s;
        }
    }
    h
}

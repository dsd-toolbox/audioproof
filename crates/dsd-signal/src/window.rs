//! Window functions (`scipy.signal.windows`, `scipy.signal.get_window`).

use crate::special::i0;
use std::f64::consts::PI;

/// A window specification, the subset of `get_window`'s names that dsd-measure uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Window {
    Hann,
    Boxcar,
    Hamming,
    Kaiser(f64),
    Tukey(f64),
}

/// `numpy.linspace(start, stop, num)` (endpoint included), same arithmetic. Bit-identical.
pub fn linspace(start: f64, stop: f64, num: usize) -> Vec<f64> {
    if num == 0 {
        return vec![];
    }
    if num == 1 {
        return vec![start];
    }
    let div = (num - 1) as f64;
    let step = (stop - start) / div;
    let mut y: Vec<f64> = (0..num).map(|i| i as f64 * step + start).collect();
    y[num - 1] = stop;
    y
}

fn extend(m: usize, sym: bool) -> (usize, bool) {
    if sym {
        (m, false)
    } else {
        (m + 1, true)
    }
}

fn trunc(mut w: Vec<f64>, needed: bool) -> Vec<f64> {
    if needed {
        w.pop();
    }
    w
}

/// `scipy.signal.windows.hann(m, sym)`. Bit-identical.
pub fn hann(m: usize, sym: bool) -> Vec<f64> {
    if m == 0 {
        return vec![];
    }
    if m == 1 {
        return vec![1.0];
    }
    let (mm, t) = extend(m, sym);
    let fac = linspace(-PI, PI, mm);
    // general_cosine with a = [0.5, 0.5]: w = 0; w += a0*cos(0*fac); w += a1*cos(1*fac)
    let w = fac
        .iter()
        .map(|&f| {
            let mut w = 0.0f64;
            w += 0.5 * (0.0f64 * f).cos();
            w += 0.5 * (1.0f64 * f).cos();
            w
        })
        .collect();
    trunc(w, t)
}

/// `scipy.signal.windows.hamming(m, sym)` (`firwin`'s default window). Bit-identical.
pub fn hamming(m: usize, sym: bool) -> Vec<f64> {
    if m == 0 {
        return vec![];
    }
    if m == 1 {
        return vec![1.0];
    }
    let (mm, t) = extend(m, sym);
    let fac = linspace(-PI, PI, mm);
    let w = fac
        .iter()
        .map(|&f| {
            let mut w = 0.0f64;
            w += 0.54 * (0.0f64 * f).cos();
            w += (1.0 - 0.54) * (1.0f64 * f).cos();
            w
        })
        .collect();
    trunc(w, t)
}

/// `scipy.signal.windows.kaiser(m, beta, sym)`. 8 ulp (the `i0` evaluation differs from Cephes).
pub fn kaiser(m: usize, beta: f64, sym: bool) -> Vec<f64> {
    if m == 0 {
        return vec![];
    }
    if m == 1 {
        return vec![1.0];
    }
    let (mm, t) = extend(m, sym);
    let alpha = (mm - 1) as f64 / 2.0;
    let den = i0(beta);
    let w = (0..mm)
        .map(|n| {
            let r = (n as f64 - alpha) / alpha;
            i0(beta * (1.0 - r * r).sqrt()) / den
        })
        .collect();
    trunc(w, t)
}

/// `scipy.signal.windows.tukey(m, alpha, sym)`. Bit-identical.
pub fn tukey(m: usize, alpha: f64, sym: bool) -> Vec<f64> {
    if m == 0 {
        return vec![];
    }
    if m == 1 {
        return vec![1.0];
    }
    if alpha <= 0.0 {
        return vec![1.0; m];
    }
    if alpha >= 1.0 {
        return hann(m, sym);
    }
    let (mm, t) = extend(m, sym);
    let width = (alpha * (mm - 1) as f64 / 2.0).floor() as usize;
    let mut w = vec![1.0; mm];
    for (n, wn) in w.iter_mut().enumerate() {
        let nf = n as f64;
        if n <= width {
            *wn = 0.5 * (1.0 + (PI * (-1.0 + 2.0 * nf / alpha / (mm - 1) as f64)).cos());
        } else if n >= mm - width - 1 {
            *wn = 0.5
                * (1.0 + (PI * (-2.0 / alpha + 1.0 + 2.0 * nf / alpha / (mm - 1) as f64)).cos());
        }
    }
    trunc(w, t)
}

/// `scipy.signal.get_window(spec, n, fftbins)`: `fftbins = true` gives the periodic window.
pub fn get_window(spec: Window, n: usize, fftbins: bool) -> Vec<f64> {
    let sym = !fftbins;
    match spec {
        Window::Hann => hann(n, sym),
        Window::Boxcar => vec![1.0; n],
        Window::Hamming => hamming(n, sym),
        Window::Kaiser(b) => kaiser(n, b, sym),
        Window::Tukey(a) => tukey(n, a, sym),
    }
}

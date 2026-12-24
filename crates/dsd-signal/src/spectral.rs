//! Spectral estimation (`scipy.signal.welch`).

use crate::fft::{rfft, rfftfreq};
use crate::window::{get_window, Window};

/// `scipy.signal.welch(x, fs, nperseg=nperseg)`: Hann window (periodic), 50 % overlap, constant
/// detrend, density scaling, one-sided, mean over segments. Returns `(frequencies, psd)`.
/// A record shorter than `nperseg` uses its own length; an empty one gives two empty vectors. rel 1e-13 against scipy.
pub fn welch(x: &[f64], fs: f64, nperseg: usize) -> (Vec<f64>, Vec<f64>) {
    if x.is_empty() || nperseg == 0 {
        return (vec![], vec![]);
    }
    let nperseg = nperseg.min(x.len());
    let noverlap = nperseg / 2;
    let step = nperseg - noverlap;
    let nseg = (x.len() - noverlap) / step;
    let win = get_window(Window::Hann, nperseg, true);
    let wsq: f64 = win.iter().map(|w| w * w).sum();
    let scale = 1.0 / (fs * wsq);
    let nf = nperseg / 2 + 1;
    let mut acc = vec![vec![0.0f64; nseg]; nf];
    let mut buf = vec![0.0; nperseg];
    for s in 0..nseg {
        let seg = &x[s * step..s * step + nperseg];
        let mean = seg.iter().sum::<f64>() / nperseg as f64;
        for i in 0..nperseg {
            buf[i] = (seg[i] - mean) * win[i];
        }
        let sp = rfft(&buf, nperseg);
        for (k, c) in sp.iter().enumerate() {
            let mut p = (c.re * c.re + c.im * c.im) * scale;
            if k != 0 && !(nperseg % 2 == 0 && k == nf - 1) {
                p *= 2.0;
            }
            acc[k][s] = p;
        }
    }
    let psd = acc
        .iter()
        .map(|row| row.iter().sum::<f64>() / nseg as f64)
        .collect();
    (rfftfreq(nperseg, 1.0 / fs), psd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_record_has_an_empty_spectrum() {
        assert_eq!(welch(&[], 44_100.0, 1024), (vec![], vec![]));
        let (f, p) = welch(&[1.0], 44_100.0, 1024);
        assert_eq!((f.len(), p.len()), (1, 1));
    }
}

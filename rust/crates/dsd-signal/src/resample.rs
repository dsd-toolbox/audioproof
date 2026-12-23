//! Polyphase resampling (`scipy.signal.resample_poly`, built on `upfirdn`).

use crate::fir::firwin_lowpass;
use crate::window::Window;

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// The filter `resample_poly` designs when no window is given (`window=("kaiser", 5.0)`): the
/// low-pass `firwin(2 * half_len + 1, 1 / max(up, down), kaiser 5)` (`resample_poly` then scales
/// it by `up`), after reducing `up / down` by their gcd. Returns the reduced `(up, down)` and the taps.
pub fn default_filter(up: usize, down: usize) -> (usize, usize, Vec<f64>) {
    let g = gcd(up, down);
    let (up, down) = (up / g, down / g);
    let max_rate = up.max(down);
    let half_len = 10 * max_rate;
    let h = firwin_lowpass(2 * half_len + 1, 1.0 / max_rate as f64, Window::Kaiser(5.0));
    (up, down, h)
}

/// `scipy.signal.resample_poly(x, up, down, window=h)` for a filter given as taps `h` (odd
/// length; like scipy this scales it by `up` to keep the passband gain). Output length
/// `ceil(len(x) * up / down)`.
///
/// Computed per output sample as the sum over the polyphase taps in scipy's `upfirdn` order
/// (input ascending); tolerance against scipy: bit-identical wherever scipy's build uses no fused
/// multiply-add, otherwise within 2 ulp per element.
pub fn resample_poly(x: &[f64], up: usize, down: usize, h: &[f64]) -> Vec<f64> {
    let g = gcd(up, down);
    let (up, down) = (up / g, down / g);
    let n_out = {
        let t = x.len() * up;
        t / down + usize::from(t % down != 0)
    };
    if up == down {
        return x.to_vec();
    }
    let half = (h.len() - 1) / 2;
    let hs: Vec<f64> = h.iter().map(|v| v * up as f64).collect();
    let mut y = vec![0.0; n_out];
    resample_into(x, up, down, &hs, half, 0, &mut y);
    y
}

/// The core: fills `y[j]` with the output sample `first + j` of `resample_poly(x, up, down, h)`.
/// `h` is used as given (already scaled by `up`). Used by the block-wise callers; `x` must contain every input the requested outputs touch (input
/// index 0 of `x` is index 0 of the signal; samples outside it count as zero).
pub fn resample_into(
    x: &[f64],
    up: usize,
    down: usize,
    h: &[f64],
    half: usize,
    first: usize,
    y: &mut [f64],
) {
    let n = x.len() as i64;
    let (upi, downi) = (up as i64, down as i64);
    if up == 1 {
        // pure decimation: y[m] = sum_k h[k] x[t - k], input ascending (tap descending), no divisions
        let hl = h.len() as i64;
        for (j, yv) in y.iter_mut().enumerate() {
            let t = (first + j) as i64 * downi + half as i64;
            let kmax = (hl - 1).min(t);
            let kmin = (t - (n - 1)).max(0);
            let mut acc = 0.0f64;
            let mut k = kmax;
            while k >= kmin {
                acc += x[(t - k) as usize] * h[k as usize];
                k -= 1;
            }
            *yv = acc;
        }
        return;
    }
    for (j, yv) in y.iter_mut().enumerate() {
        let m = (first + j) as i64;
        // output m is full-convolution index t = m*down + half of the zero-stuffed signal:
        // y = sum_k h[k] * xs[t - k]; xs[i*up] = x[i]. Taps k = t - i*up for integer i.
        let t = m * downi + half as i64;
        // smallest tap index k0 >= 0 with (t - k0) divisible by up
        let hl = h.len() as i64;
        // largest tap index k <= hl-1 with (t - k) divisible by up, then walk down: input index ascending
        let kmax = {
            let r = (hl - 1 - t).rem_euclid(upi); // steps down from hl-1 to a k congruent to t
            hl - 1 - r
        };
        let mut acc = 0.0f64;
        let mut k = kmax;
        while k >= 0 {
            let i = (t - k) / upi;
            if i >= n {
                k -= upi;
                continue;
            }
            if i >= 0 {
                acc += x[i as usize] * h[k as usize];
            }
            k -= upi;
        }
        *yv = acc;
    }
}

/// Output samples per piece of [`Decimate`].
pub const DECIMATE_PIECE: usize = 1 << 18;

/// `resample_poly(x, 1, q, window=taps)` of a signal of `n` samples as a stream of output pieces.
///
/// The input arrives in any chunks; only what a piece still needs is kept, so memory is a few
/// pieces whatever `n` is. Every piece starts on an input sample that is a multiple of `q`, so each
/// output sample is the same sum in the same order as the whole-signal call: the concatenated
/// pieces are bit-identical to [`resample_poly`] (tested).
pub struct Decimate<I: Iterator<Item = Vec<f64>>> {
    chunks: I,
    n: usize,
    q: usize,
    taps: Vec<f64>,
    half: usize,
    reach: usize,
    nout: usize,
    m0: usize,
    buf: Vec<f64>,
    base: usize,
}

impl<I: Iterator<Item = Vec<f64>>> Decimate<I> {
    pub fn new(chunks: I, n: usize, taps: Vec<f64>, q: usize) -> Self {
        let half = (taps.len() - 1) / 2;
        let reach = half.div_ceil(q) * q;
        let nout = n.div_ceil(q);
        Decimate {
            chunks,
            n,
            q,
            taps,
            half,
            reach,
            nout,
            m0: 0,
            buf: vec![],
            base: 0,
        }
    }
}

impl<I: Iterator<Item = Vec<f64>>> Iterator for Decimate<I> {
    type Item = Vec<f64>;
    fn next(&mut self) -> Option<Vec<f64>> {
        if self.m0 >= self.nout {
            return None;
        }
        let (q, m0) = (self.q, self.m0);
        let m1 = self.nout.min(m0 + DECIMATE_PIECE);
        let lo = (m0 * q).saturating_sub(self.reach);
        let hi = self.n.min(m1 * q + self.half + 1);
        while self.base + self.buf.len() < hi {
            match self.chunks.next() {
                Some(c) => self.buf.extend(c),
                None => break,
            }
        }
        let hi = hi.min(self.base + self.buf.len());
        let seg = &self.buf[lo - self.base..hi - self.base];
        let mut y = vec![0.0; m1 - m0];
        resample_into(seg, 1, q, &self.taps, self.half, m0 - lo / q, &mut y);
        let keep = (m1 * q).saturating_sub(self.reach);
        self.buf.drain(..(keep - self.base).min(self.buf.len()));
        self.base = self.base.max(keep);
        self.m0 = m1;
        Some(y)
    }
}

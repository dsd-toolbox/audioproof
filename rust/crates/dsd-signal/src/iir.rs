//! IIR design and filtering: `butter`, `zpk2sos`, `sosfilt`, `freqz`.

use num_complex::Complex64;
use std::f64::consts::PI;

type C = Complex64;

/// Zeros, poles and gain of a digital filter.
#[derive(Clone, Debug)]
pub struct Zpk {
    pub z: Vec<C>,
    pub p: Vec<C>,
    pub k: f64,
}

/// Which band `butter` passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Btype {
    Low,
    High,
}

/// `scipy.signal.butter(order, wn, btype, output="zpk")` for a digital filter (`wn` normalised to
/// Nyquist = 1). Pole and zero order as scipy. rel 1e-13 on every pole/zero (complex division
/// rounds differently from numpy's), the gain rel 1e-13.
pub fn butter_zpk(order: usize, wn: f64, btype: Btype) -> Zpk {
    let n = order as i64;
    // buttap: p = -exp(1j*pi*m/(2N)), m = -N+1, -N+3, ..., N-1
    let mut p: Vec<C> = (0..order)
        .map(|i| {
            let m = -n + 1 + 2 * i as i64;
            -C::new(0.0, PI * m as f64 / (2.0 * n as f64)).exp()
        })
        .collect();
    let mut z: Vec<C> = vec![];
    let mut k = 1.0f64;
    let fs = 2.0;
    let warped = 2.0 * fs * (PI * wn / fs).tan();
    let degree = p.len() - z.len();
    match btype {
        Btype::Low => {
            for v in p.iter_mut() {
                *v *= warped;
            }
            k *= warped.powi(degree as i32);
        }
        Btype::High => {
            // lp2hp_zpk
            let wo = C::new(warped, 0.0);
            let mut zh: Vec<C> = z.iter().map(|&v| wo / v).collect();
            let ph: Vec<C> = p.iter().map(|&v| wo / v).collect();
            zh.extend(std::iter::repeat(C::new(0.0, 0.0)).take(degree));
            let prz = z.iter().fold(C::new(1.0, 0.0), |a, &v| a * (-v));
            let prp = p.iter().fold(C::new(1.0, 0.0), |a, &v| a * (-v));
            k *= (prz / prp).re;
            z = zh;
            p = ph;
        }
    }
    // bilinear_zpk, fs = 2
    let fs2 = 2.0 * fs;
    let degree = p.len() - z.len();
    let f2 = C::new(fs2, 0.0);
    let mut zz: Vec<C> = z.iter().map(|&v| (f2 + v) / (f2 - v)).collect();
    let pz: Vec<C> = p.iter().map(|&v| (f2 + v) / (f2 - v)).collect();
    zz.extend(std::iter::repeat(C::new(-1.0, 0.0)).take(degree));
    let prz = z.iter().fold(C::new(1.0, 0.0), |a, &v| a * (f2 - v));
    let prp = p.iter().fold(C::new(1.0, 0.0), |a, &v| a * (f2 - v));
    k *= (prz / prp).re;
    Zpk { z: zz, p: pz, k }
}

/// `scipy.signal.butter(order, wn, btype, output="sos")` (digital, 'nearest' pairing). rel 1e-12.
pub fn butter_sos(order: usize, wn: f64, btype: Btype) -> Vec<[f64; 6]> {
    zpk2sos(&butter_zpk(order, wn, btype))
}

fn cplxreal(z: &[C]) -> (Vec<C>, Vec<f64>) {
    // scipy._cplxreal with tol = 100*eps: positive-imaginary members of conjugate pairs, and the reals
    let tol = 100.0 * f64::EPSILON;
    let mut zc = vec![];
    let mut zr = vec![];
    let mut v: Vec<C> = z.to_vec();
    v.sort_by(|a, b| {
        a.re.partial_cmp(&b.re)
            .unwrap()
            .then(a.im.abs().partial_cmp(&b.im.abs()).unwrap())
    });
    let mut neg: Vec<C> = vec![];
    for c in v {
        if c.im.abs() <= tol * c.norm() {
            zr.push(c.re);
        } else if c.im > 0.0 {
            zc.push(c);
        } else {
            neg.push(c);
        }
    }
    let _ = neg;
    zc.sort_by(|a, b| {
        a.re.partial_cmp(&b.re)
            .unwrap()
            .then(a.im.partial_cmp(&b.im).unwrap())
    });
    zr.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (zc, zr)
}

fn is_real(c: C) -> bool {
    c.im == 0.0
}

fn nearest(fro: &[C], to: C, real: Option<bool>) -> usize {
    let mut order: Vec<usize> = (0..fro.len()).collect();
    order.sort_by(|&a, &b| {
        (fro[a] - to)
            .norm()
            .partial_cmp(&(fro[b] - to).norm())
            .unwrap()
    });
    *order
        .iter()
        .find(|&&i| match real {
            None => true,
            Some(r) => is_real(fro[i]) == r,
        })
        .expect("no candidate")
}

/// `scipy.signal.zpk2sos(zpk, pairing="nearest")` for conjugate-closed zeros and poles.
/// Section order and pairing as scipy; rel 1e-12.
pub fn zpk2sos(zpk: &Zpk) -> Vec<[f64; 6]> {
    let mut z = zpk.z.clone();
    let mut p = zpk.p.clone();
    while z.len() < p.len() {
        z.push(C::new(0.0, 0.0));
    }
    if z.len() % 2 == 1 {
        z.push(C::new(0.0, 0.0));
        p.push(C::new(0.0, 0.0));
    }
    let n_sections = (z.len().max(p.len())) / 2;
    let (zc, zr) = cplxreal(&z);
    let mut zv: Vec<C> = zc.clone();
    zv.extend(zr.iter().map(|&r| C::new(r, 0.0)));
    let (pc, pr) = cplxreal(&p);
    let mut pv: Vec<C> = pc.clone();
    pv.extend(pr.iter().map(|&r| C::new(r, 0.0)));
    let mut sos = vec![[0.0f64; 6]; n_sections];
    for si in (0..n_sections).rev() {
        // the "worst" pole: closest to the unit circle
        let mut idx = 0;
        let mut best = f64::INFINITY;
        for (i, v) in pv.iter().enumerate() {
            let d = (1.0 - v.norm()).abs();
            if d < best {
                best = d;
                idx = i;
            }
        }
        let p1 = pv.remove(idx);
        let nreal = pv.iter().filter(|c| is_real(**c)).count();
        let (p2, z1, z2);
        if is_real(p1) && nreal == 0 {
            // last remaining real pole
            let zi = nearest(&zv, p1, Some(true));
            z1 = zv.remove(zi);
            p2 = C::new(0.0, 0.0);
            z2 = C::new(0.0, 0.0);
        } else {
            if is_real(p1) {
                let mut bi = 0;
                let mut bd = f64::INFINITY;
                for (i, v) in pv.iter().enumerate() {
                    if is_real(*v) {
                        let d = (v.norm() - 1.0).abs();
                        if d < bd {
                            bd = d;
                            bi = i;
                        }
                    }
                }
                p2 = pv.remove(bi);
            } else {
                p2 = p1.conj();
            }
            if !zv.is_empty() {
                let zi = nearest(&zv, p1, None);
                let a = zv.remove(zi);
                if !is_real(a) {
                    z1 = a;
                    z2 = a.conj();
                } else if !zv.is_empty() && zv.iter().any(|c| is_real(*c)) {
                    let zj = nearest(&zv, p1, Some(true));
                    z1 = a;
                    z2 = zv.remove(zj);
                } else {
                    z1 = a;
                    z2 = C::new(0.0, 0.0);
                }
            } else {
                z1 = C::new(0.0, 0.0);
                z2 = C::new(0.0, 0.0);
            }
        }
        let b = crate::fft::poly_real(&[z1, z2]);
        let a = crate::fft::poly_real(&[p1, p2]);
        sos[si] = [b[0], b[1], b[2], a[0], a[1], a[2]];
    }
    for v in sos[0][..3].iter_mut() {
        *v *= zpk.k;
    }
    sos
}

/// `scipy.signal.sosfilt(sos, x)` with zero initial state (direct form II transposed, one
/// channel), done in place. Bit-identical: the same operations in the same order, no fused multiply-add.
pub fn sosfilt_inplace(sos: &[[f64; 6]], x: &mut [f64]) {
    let mut zi = vec![[0.0f64; 2]; sos.len()];
    sosfilt_zi_inplace(sos, &mut zi, x);
}

/// `sosfilt` with a state `zi` (one `[z0, z1]` per section) carried in and out, so a long signal can be filtered in blocks.
pub fn sosfilt_zi_inplace(sos: &[[f64; 6]], zi: &mut [[f64; 2]], x: &mut [f64]) {
    for v in x.iter_mut() {
        let mut cur = *v;
        for (s, z) in sos.iter().zip(zi.iter_mut()) {
            let new = z[0] + s[0] * cur;
            z[0] = s[1] * cur - s[4] * new + z[1];
            z[1] = s[2] * cur - s[5] * new;
            cur = new;
        }
        *v = cur;
    }
}

/// `scipy.signal.sosfilt(sos, x)`, returning a new vector.
pub fn sosfilt(sos: &[[f64; 6]], x: &[f64]) -> Vec<f64> {
    let mut y = x.to_vec();
    sosfilt_inplace(sos, &mut y);
    y
}

/// `scipy.signal.freqz(b, a, worN=n)`: the response at `n` points `pi * k / n`, k = 0..n. Returns
/// `(w, h)`. Horner evaluation with numpy's fused complex multiply and Smith division (scipy's FFT
/// path is for FIR `a = [1]` only). `w` bit-identical; `h` within 4e-16 absolute (|h| near 1) on the
/// recorded cases, 58 % of the elements bit-identical. That includes the near-z = 1 region of
/// high-pass designs where both polynomials are rounding noise: plain unfused arithmetic differs
/// there by up to 7e-8, which would move `design_ntf` coefficients, so the fused form is needed.
/// (If numpy runs without FMA, e.g. on another CPU, its own bits differ the same way.)
pub fn freqz(b: &[f64], a: &[f64], n: usize) -> (Vec<f64>, Vec<C>) {
    let step = PI / n as f64;
    let w: Vec<f64> = (0..n).map(|i| i as f64 * step).collect();
    let h = w
        .iter()
        .map(|&wi| {
            let zm1 = C::new(0.0, -wi).exp();
            cdiv(horner(b, zm1), horner(a, zm1))
        })
        .collect();
    (w, h)
}

/// Polynomial in `x` (coefficients ascending) by Horner's rule, with the fused complex multiply
/// numpy's SIMD loops use on x86-64 with FMA (`re = fma(a, c, -(b d))`, `im = fma(a, d, b c)`).
fn horner(c: &[f64], x: C) -> C {
    let mut a = C::new(c[c.len() - 1], 0.0);
    for i in (0..c.len() - 1).rev() {
        let (xr, xi) = (a.re, a.im);
        let re = xr.mul_add(x.re, -(xi * x.im));
        let im = xr.mul_add(x.im, xi * x.re);
        a = C::new(re + c[i], im);
    }
    a
}

/// Complex division by Smith's algorithm, as numpy's.
pub fn cdiv(a: C, b: C) -> C {
    if b.re.abs() >= b.im.abs() {
        let r = b.im / b.re;
        let d = b.re + b.im * r;
        C::new((a.re + a.im * r) / d, (a.im - a.re * r) / d)
    } else {
        let r = b.re / b.im;
        let d = b.re * r + b.im;
        C::new((a.re * r + a.im) / d, (a.im * r - a.re) / d)
    }
}

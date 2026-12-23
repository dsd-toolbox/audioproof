//! numpy.fft-style real transforms on top of `realfft` (plans are cached per thread).

use num_complex::Complex64;
use realfft::RealFftPlanner;
use std::cell::RefCell;

thread_local! {
    static PLANNER: RefCell<RealFftPlanner<f64>> = RefCell::new(RealFftPlanner::<f64>::new());
}

/// `numpy.fft.rfft(x, n)`: zero-pads or truncates `x` to `n`, returns `n/2 + 1` bins. rel 1e-14.
pub fn rfft(x: &[f64], n: usize) -> Vec<Complex64> {
    let plan = PLANNER.with(|p| p.borrow_mut().plan_fft_forward(n));
    let mut input = vec![0.0; n];
    let c = x.len().min(n);
    input[..c].copy_from_slice(&x[..c]);
    let mut out = plan.make_output_vec();
    let mut scratch = plan.make_scratch_vec();
    plan.process_with_scratch(&mut input, &mut out, &mut scratch)
        .expect("rfft");
    out
}

/// `numpy.fft.irfft(spec, n)`, including the 1/n normalisation. rel 1e-14.
pub fn irfft(spec: &[Complex64], n: usize) -> Vec<f64> {
    let plan = PLANNER.with(|p| p.borrow_mut().plan_fft_inverse(n));
    let m = n / 2 + 1;
    let mut input = vec![Complex64::new(0.0, 0.0); m];
    let c = spec.len().min(m);
    input[..c].copy_from_slice(&spec[..c]);
    input[0].im = 0.0;
    if n % 2 == 0 {
        input[m - 1].im = 0.0;
    }
    let mut out = plan.make_output_vec();
    let mut scratch = plan.make_scratch_vec();
    plan.process_with_scratch(&mut input, &mut out, &mut scratch)
        .expect("irfft");
    let s = 1.0 / n as f64;
    for v in out.iter_mut() {
        *v *= s;
    }
    out
}

/// `numpy.fft.rfftfreq(n, d)`. Bit-identical.
pub fn rfftfreq(n: usize, d: f64) -> Vec<f64> {
    let val = 1.0 / (n as f64 * d);
    (0..n / 2 + 1).map(|i| i as f64 * val).collect()
}

/// `scipy.fft.next_fast_len(target, real=true)`: the smallest 11-smooth (2, 3, 5, 7, 11) length >= `target`.
pub fn next_fast_len(target: usize) -> usize {
    let mut n = target.max(1);
    loop {
        let mut m = n;
        for p in [2, 3, 5, 7, 11] {
            while m % p == 0 {
                m /= p;
            }
        }
        if m == 1 {
            return n;
        }
        n += 1;
    }
}

/// `numpy.unwrap(p)` with the default period 2 pi. Bit-identical.
pub fn unwrap(p: &[f64]) -> Vec<f64> {
    let pi = std::f64::consts::PI;
    let tau = 2.0 * pi;
    let mut out = p.to_vec();
    let mut cum = 0.0;
    for i in 1..p.len() {
        let dd = p[i] - p[i - 1];
        let mut m = (dd + pi) % tau;
        if m < 0.0 {
            m += tau;
        }
        let mut ddmod = m - pi;
        if ddmod == -pi && dd > 0.0 {
            ddmod = pi;
        }
        let mut corr = ddmod - dd;
        if dd.abs() < pi {
            corr = 0.0;
        }
        cum += corr;
        out[i] = p[i] + cum;
    }
    out
}

/// `numpy.real(numpy.poly(roots))` for a conjugate-closed set of roots: the monic polynomial
/// coefficients, highest power first. Bit-identical in the recorded cases.
pub fn poly_real(roots: &[Complex64]) -> Vec<f64> {
    let mut a = vec![Complex64::new(1.0, 0.0)];
    for r in roots {
        let mut n = vec![Complex64::new(0.0, 0.0); a.len() + 1];
        for (i, &v) in a.iter().enumerate() {
            n[i] += v;
            n[i + 1] += v * (-*r);
        }
        a = n;
    }
    a.iter().map(|c| c.re).collect()
}

/// `numpy.polynomial.legendre.leggauss(n)[0]`: the Gauss-Legendre nodes, ascending. 4 ulp (abs 4e-16).
pub fn leggauss_nodes(n: usize) -> Vec<f64> {
    let mut x = vec![0.0; n];
    for (i, xi) in x.iter_mut().enumerate() {
        // Tricomi initial guess, Newton on P_n
        let mut z = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
        for _ in 0..100 {
            let (p, dp) = legendre(n, z);
            let dz = p / dp;
            z -= dz;
            if dz.abs() < 1e-16 {
                break;
            }
        }
        *xi = z;
    }
    x.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let r: Vec<f64> = x.iter().rev().cloned().collect();
    for (xi, ri) in x.iter_mut().zip(&r) {
        *xi = (*xi - ri) / 2.0; // numpy symmetrises the same way
    }
    x
}

fn legendre(n: usize, x: f64) -> (f64, f64) {
    let (mut p0, mut p1) = (1.0, x);
    if n == 0 {
        return (1.0, 0.0);
    }
    for k in 2..=n {
        let kf = k as f64;
        let p2 = ((2.0 * kf - 1.0) * x * p1 - (kf - 1.0) * p0) / kf;
        p0 = p1;
        p1 = p2;
    }
    let dp = n as f64 * (x * p1 - p0) / (x * x - 1.0);
    (p1, dp)
}

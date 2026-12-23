//! Special functions.

/// Modified Bessel function of the first kind, order 0 (`scipy.special.i0`).
///
/// Evaluated by the power series `sum (x^2/4)^k / (k!)^2` in double-double arithmetic (all terms
/// positive, so no cancellation), then rounded: within 1 ulp of the true value, hence within 2 ulp of
/// scipy's Cephes Chebyshev evaluation.
pub fn i0(x: f64) -> f64 {
    // double-double arithmetic keeps the accumulated rounding of the ~60 terms far below one ulp
    let (ph, pe) = two_prod(x, x);
    let q = (0.25 * ph, 0.25 * pe);
    let mut term = (1.0f64, 0.0f64);
    let mut sum = (1.0f64, 0.0f64);
    let mut k = 1.0f64;
    while k < 500.0 {
        term = dd_div_d(dd_mul(term, q), k * k);
        sum = dd_add(sum, term);
        if term.0 < sum.0 * 1e-20 {
            break;
        }
        k += 1.0;
    }
    sum.0 + sum.1
}

fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    (p, a.mul_add(b, -p))
}

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

fn renorm(h: f64, l: f64) -> (f64, f64) {
    let s = h + l;
    (s, l - (s - h))
}

fn dd_add(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (s, e) = two_sum(a.0, b.0);
    renorm(s, e + a.1 + b.1)
}

fn dd_mul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (p, e) = two_prod(a.0, b.0);
    renorm(p, e + a.0 * b.1 + a.1 * b.0)
}

fn dd_div_d(a: (f64, f64), d: f64) -> (f64, f64) {
    let q1 = a.0 / d;
    let (p, e) = two_prod(q1, d);
    let r = (a.0 - p - e) + a.1;
    renorm(q1, r / d)
}

/// `numpy.sinc`: `sin(pi x) / (pi x)` with 1e-20 substituted at zero, as numpy does. Bit-identical.
pub fn sinc(x: f64) -> f64 {
    let y = std::f64::consts::PI * if x == 0.0 { 1.0e-20 } else { x };
    y.sin() / y
}

/// Lambert W function, branch -1, for `-1/e <= x < 0` (Halley iteration).
pub fn lambertw_m1(x: f64) -> f64 {
    let mut w = if x < -0.25 {
        let p = -(2.0 * (std::f64::consts::E * x + 1.0)).sqrt();
        -1.0 + p - p * p / 3.0 + 11.0 / 72.0 * p * p * p
    } else {
        let l1 = (-x).ln();
        let l2 = (-l1).ln();
        l1 - l2 + l2 / l1
    };
    for _ in 0..64 {
        let ew = w.exp();
        let f = w * ew - x;
        let d = ew * (w + 1.0) - (w + 2.0) * f / (2.0 * w + 2.0);
        let nw = w - f / d;
        if (nw - w).abs() <= 1e-16 * nw.abs() {
            return nw;
        }
        w = nw;
    }
    w
}

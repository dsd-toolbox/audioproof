//! Every function against the vectors recorded from numpy 2.5.5 / scipy 1.18.1 (oracle/gen_signal.py).
use dsd_signal::conv::{fftconvolve, oaconvolve, Mode};
use dsd_signal::fft::*;
use dsd_signal::fir::*;
use dsd_signal::fminbound::fminbound;
use dsd_signal::iir::*;
use dsd_signal::linalg::lstsq;
use dsd_signal::ndimage::median_filter_nearest;
use dsd_signal::peaks::find_peaks_height;
use dsd_signal::resample::resample_poly;
use dsd_signal::spectral::welch;
use dsd_signal::window::*;
use dsd_signal::Complex64;

mod common;
use common::Vectors;

fn ulp_diff(a: f64, b: f64) -> u64 {
    if a == b {
        return 0;
    }
    let (x, y) = (a.to_bits() as i64, b.to_bits() as i64);
    let (x, y) = (
        if x < 0 { i64::MIN - x } else { x },
        if y < 0 { i64::MIN - y } else { y },
    );
    x.abs_diff(y)
}

/// (largest |a-b| / largest |b|, largest ulp distance)
fn cmp(a: &[f64], b: &[f64]) -> (f64, u64) {
    assert_eq!(a.len(), b.len(), "length");
    let scale = b.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-300);
    let rel = a
        .iter()
        .zip(b)
        .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()))
        / scale;
    let ulp = a
        .iter()
        .zip(b)
        .map(|(x, y)| ulp_diff(*x, *y))
        .max()
        .unwrap_or(0);
    (rel, ulp)
}

fn check(what: &str, a: &[f64], b: &[f64], rel_max: f64, ulp_max: Option<u64>) {
    let (rel, ulp) = cmp(a, b);
    println!("{what}: rel {rel:.2e} ulp {ulp}");
    assert!(rel <= rel_max, "{what}: rel {rel:e} > {rel_max:e}");
    if let Some(u) = ulp_max {
        assert!(ulp <= u, "{what}: ulp {ulp} > {u}");
    }
}

/// How far two right calculations of `freqz` may lie apart, for every point. Near z = 1 both polynomials of a high-pass are
/// nearly zero there, a small difference of large terms. The sine and cosine of two systems differ in the last place; that and the
/// roundings of Horner's rule come to about 4.3 n u times the sum of |c| for each polynomial, and here two results are compared.
fn freqz_bound(b: &[f64], a: &[f64], w: &[f64], h: &[Complex64]) -> Vec<f64> {
    let err = |c: &[f64]| {
        let sum: f64 = c.iter().map(|v| v.abs()).sum();
        2.0 * 4.3 * c.len() as f64 * f64::EPSILON / 2.0 * sum
    };
    let (eb, ea) = (err(b), err(a));
    w.iter()
        .zip(h)
        .map(|(&w, h)| {
            let z = Complex64::new(0.0, -w).exp();
            let den = a
                .iter()
                .rev()
                .fold(Complex64::new(0.0, 0.0), |s, &c| s * z + c);
            (eb + h.norm() * ea) / den.norm()
        })
        .collect()
}

/// Every point inside its own bound. On Linux, where the reference was made, all inside 1e-15 as well.
fn check_points(what: &str, a: &[f64], b: &[f64], bound: &[f64]) {
    assert_eq!(a.len(), b.len(), "length");
    let mut worst = (0.0f64, 0, 0.0, 0.0);
    for (k, ((x, y), lim)) in a.iter().zip(b).zip(bound).enumerate() {
        let d = (x - y).abs();
        if d / lim > worst.0 {
            worst = (d / lim, k, d, *lim);
        }
    }
    let wide = bound.iter().filter(|l| **l > 1e-9).count();
    println!("{what}: {:.3} of the bound at point {} ({:.2e}, bound {:.2e}); {wide} of {} bounds above 1e-9", worst.0, worst.1, worst.2, worst.3, a.len());
    assert!(
        worst.0 <= 1.0,
        "{what}: point {} is {:e} off, bound {:e}",
        worst.1,
        worst.2,
        worst.3
    );
    if cfg!(target_os = "linux") {
        check(what, a, b, 1e-15, None);
    }
}

fn cplx(re: &[f64], im: &[f64]) -> Vec<Complex64> {
    re.iter()
        .zip(im)
        .map(|(a, b)| Complex64::new(*a, *b))
        .collect()
}

#[test]
fn windows() {
    let v = Vectors::load();
    // 0.5 + 0.5 cos: bit for bit on Linux, where the reference was made. The cosine of another system may differ by one unit in
    // the last place, at most 1.1e-16, and the rounding after it once more. Windows and macOS were 1.1e-16 off.
    let one_cosine = if cfg!(target_os = "linux") {
        (0.0, Some(0))
    } else {
        (2.3e-16, None)
    };
    for c in v.of("hann") {
        check(
            "hann",
            &hann(
                c["args"]["n"].as_u64().unwrap() as usize,
                c["args"]["sym"].as_bool().unwrap(),
            ),
            &v.out(c, "y"),
            one_cosine.0,
            one_cosine.1,
        );
    }
    for c in v.of("get_window_hann") {
        check(
            "get_window hann",
            &get_window(
                Window::Hann,
                c["args"]["n"].as_u64().unwrap() as usize,
                true,
            ),
            &v.out(c, "y"),
            one_cosine.0,
            one_cosine.1,
        );
    }
    for c in v.of("tukey") {
        check(
            "tukey",
            &tukey(c["args"]["n"].as_u64().unwrap() as usize, 0.2, true),
            &v.out(c, "y"),
            one_cosine.0,
            one_cosine.1,
        );
    }
    for c in v.of("kaiser") {
        let a = &c["args"];
        check(
            "kaiser",
            &kaiser(
                a["n"].as_u64().unwrap() as usize,
                a["beta"].as_f64().unwrap(),
                true,
            ),
            &v.out(c, "y"),
            1e-15,
            Some(8),
        );
    }
    for c in v.of("get_window_kaiser") {
        check(
            "get_window kaiser",
            &get_window(Window::Kaiser(5.0), 31, true),
            &v.out(c, "y"),
            1e-15,
            Some(8),
        );
    }
}

#[test]
fn firwin() {
    let v = Vectors::load();
    for c in v.of("firwin_lp_kaiser") {
        let a = &c["args"];
        let h = firwin_lowpass(
            a["numtaps"].as_u64().unwrap() as usize,
            a["cutoff"].as_f64().unwrap(),
            Window::Kaiser(a["beta"].as_f64().unwrap()),
        );
        check("firwin lp kaiser", &h, &v.out(c, "h"), 1e-14, None);
    }
    for c in v.of("firwin_bp_kaiser") {
        let a = &c["args"];
        let h = firwin_bandpass(
            a["numtaps"].as_u64().unwrap() as usize,
            300.0,
            20000.0,
            a["fs"].as_f64().unwrap(),
            Window::Kaiser(8.0),
        );
        check("firwin bp kaiser", &h, &v.out(c, "h"), 1e-14, None);
    }
    for c in v.of("firwin_lp_default") {
        let a = &c["args"];
        let h = firwin_lowpass(
            a["numtaps"].as_u64().unwrap() as usize,
            a["cutoff"].as_f64().unwrap(),
            Window::Hamming,
        );
        check("firwin default (hamming)", &h, &v.out(c, "h"), 1e-15, None);
    }
}

#[test]
fn butter() {
    let v = Vectors::load();
    for c in v.of("butter_high_zpk") {
        let a = &c["args"];
        let z = butter_zpk(
            a["order"].as_u64().unwrap() as usize,
            a["wn"].as_f64().unwrap(),
            Btype::High,
        );
        let (zr, zi): (Vec<f64>, Vec<f64>) = z.z.iter().map(|c| (c.re, c.im)).unzip();
        let (pr, pi): (Vec<f64>, Vec<f64>) = z.p.iter().map(|c| (c.re, c.im)).unzip();
        let cat = |a: &[f64], b: &[f64]| a.iter().chain(b).cloned().collect::<Vec<f64>>();
        check(
            "butter zeros",
            &cat(&zr, &zi),
            &cat(&v.out(c, "z_re"), &v.out(c, "z_im")),
            1e-13,
            None,
        );
        check(
            "butter poles",
            &cat(&pr, &pi),
            &cat(&v.out(c, "p_re"), &v.out(c, "p_im")),
            1e-13,
            None,
        );
        let k = a["k"].as_f64().unwrap();
        assert!(((z.k - k) / k).abs() < 1e-12, "gain {} vs {}", z.k, k);
    }
    for c in v.of("butter_sos") {
        let a = &c["args"];
        let t = if a["type"] == "high" {
            Btype::High
        } else {
            Btype::Low
        };
        let sos = butter_sos(
            a["order"].as_u64().unwrap() as usize,
            a["wn"].as_f64().unwrap(),
            t,
        );
        let flat: Vec<f64> = sos.iter().flatten().cloned().collect();
        check("butter sos", &flat, &v.out(c, "sos"), 1e-11, None);
    }
}

#[test]
fn sosfilt_matches() {
    let v = Vectors::load();
    for c in v.of("sosfilt_axis1") {
        let sos_flat = v.inp(c, "sos");
        let sos: Vec<[f64; 6]> = sos_flat.chunks(6).map(|s| s.try_into().unwrap()).collect();
        let x = v.inp(c, "x");
        let n = c["args"]["n"].as_u64().unwrap() as usize;
        let mut y = vec![];
        for row in x.chunks(n) {
            y.extend(sosfilt(&sos, row));
        }
        check("sosfilt", &y, &v.out(c, "y"), 0.0, Some(0));
    }
}

#[test]
fn convolution() {
    let v = Vectors::load();
    for c in v.of("fftconvolve") {
        let mode = match c["args"]["mode"].as_str().unwrap() {
            "full" => Mode::Full,
            "same" => Mode::Same,
            _ => Mode::Valid,
        };
        check(
            "fftconvolve",
            &fftconvolve(&v.inp(c, "a"), &v.inp(c, "b"), mode),
            &v.out(c, "y"),
            1e-14,
            None,
        );
    }
    for c in v.of("oaconvolve") {
        check(
            "oaconvolve",
            &oaconvolve(&v.inp(c, "a"), &v.inp(c, "b")),
            &v.out(c, "y"),
            1e-14,
            None,
        );
    }
}

#[test]
fn resampling() {
    let v = Vectors::load();
    for c in v.of("resample_poly") {
        let a = &c["args"];
        let (up, down) = (
            a["up"].as_u64().unwrap() as usize,
            a["down"].as_u64().unwrap() as usize,
        );
        let x = v.inp(c, "x");
        let y = if a["default_window"].as_bool().unwrap() {
            let (u, d, h) = dsd_signal::resample::default_filter(up, down);
            resample_poly(&x, u, d, &h)
        } else {
            resample_poly(&x, up, down, &v.inp(c, "window"))
        };
        check(
            &format!("resample_poly {up}/{down} ({})", c["note"]),
            &y,
            &v.out(c, "y"),
            1e-14,
            None,
        );
    }
}

#[test]
fn spectral() {
    let v = Vectors::load();
    for c in v.of("welch") {
        let (f, p) = welch(
            &v.inp(c, "x"),
            c["args"]["fs"].as_f64().unwrap(),
            c["args"]["nperseg"].as_u64().unwrap() as usize,
        );
        check("welch f", &f, &v.out(c, "f"), 1e-15, None);
        check("welch p", &p, &v.out(c, "p"), 1e-12, None);
    }
    for c in v.of("freqz") {
        let (w, h) = freqz(
            &v.inp(c, "b"),
            &v.inp(c, "a"),
            c["args"]["n"].as_u64().unwrap() as usize,
        );
        check("freqz w", &w, &v.out(c, "w"), 1e-15, None);
        let hr: Vec<f64> = h.iter().map(|c| c.re).collect();
        let hi: Vec<f64> = h.iter().map(|c| c.im).collect();
        let bound = freqz_bound(&v.inp(c, "b"), &v.inp(c, "a"), &w, &h);
        check_points("freqz re", &hr, &v.out(c, "h_re"), &bound);
        check_points("freqz im", &hi, &v.out(c, "h_im"), &bound);
        let mag: Vec<f64> = h.iter().map(|c| c.norm()).collect();
        let rm: Vec<f64> = v
            .out(c, "h_re")
            .iter()
            .zip(v.out(c, "h_im"))
            .map(|(a, b)| a.hypot(b))
            .collect();
        let top = |m: &[f64]| (0..m.len()).max_by(|&i, &j| m[i].total_cmp(&m[j])).unwrap();
        let k = top(&mag);
        let (mx, rmx) = (mag[k], rm[top(&rm)]);
        let lim = if cfg!(target_os = "linux") {
            1e-15 * rmx
        } else {
            // of both parts together
            1.5 * bound[k]
        };
        assert!((mx - rmx).abs() < lim, "max |h| {mx} vs {rmx}");
    }
}

#[test]
fn peaks_and_misc() {
    let v = Vectors::load();
    for c in v.of("find_peaks_height") {
        let pk: Vec<f64> = find_peaks_height(&v.inp(c, "y"), c["args"]["height"].as_f64().unwrap())
            .iter()
            .map(|&p| p as f64)
            .collect();
        assert_eq!(pk, v.out(c, "peaks"));
    }
    for c in v.of("median_filter") {
        let y = median_filter_nearest(&v.inp(c, "x"), c["args"]["size"].as_u64().unwrap() as usize);
        assert_eq!(y, v.out(c, "y"));
    }
    for c in v.of("fminbound") {
        let a = &c["args"];
        let f: Box<dyn FnMut(f64) -> f64> = match a["fn"].as_str().unwrap() {
            "quad_cos" => Box::new(|x| (x - 1.3).powi(2) + 0.1 * (5.0 * x).cos()),
            "neg_abs_sinc" => Box::new(|x| -dsd_signal::special::sinc(x - 0.0123).abs()),
            "neg_abs_sinc2" => Box::new(|x| -dsd_signal::special::sinc(0.7 * (x - 0.31)).abs()),
            _ => Box::new(|x| (x - 2.2).powi(4) - x),
        };
        let r = fminbound(
            f,
            a["lo"].as_f64().unwrap(),
            a["hi"].as_f64().unwrap(),
            a["xatol"].as_f64().unwrap(),
        );
        println!(
            "fminbound {}: x {} vs {} nfev {} vs {}",
            a["fn"], r.x, a["x"], r.nfev, a["nfev"]
        );
        // near a minimum the function is flat, so the last place of a sine moves the point found; the search itself promises no
        // more than this. Linux has the sine of the reference. macOS was 2.2e-11 off.
        let lim = if cfg!(target_os = "linux") {
            1e-12
        } else {
            2.2e-16f64.sqrt() * r.x.abs() + a["xatol"].as_f64().unwrap() / 3.0
        };
        assert!((r.x - a["x"].as_f64().unwrap()).abs() < lim);
        assert_eq!(r.nfev as u64, a["nfev"].as_u64().unwrap());
    }
    for c in v.of("lstsq3") {
        let n = c["args"]["n"].as_u64().unwrap() as usize;
        check(
            "lstsq",
            &lstsq(&v.inp(c, "basis"), n, 3, &v.inp(c, "y")),
            &v.out(c, "coef"),
            1e-12,
            None,
        );
    }
}

#[test]
fn numpy_fft_and_friends() {
    let v = Vectors::load();
    for c in v.of("rfft") {
        let n = c["args"]["n"].as_u64().unwrap() as usize;
        let s = rfft(&v.inp(c, "x"), n);
        let re: Vec<f64> = s.iter().map(|c| c.re).collect();
        let im: Vec<f64> = s.iter().map(|c| c.im).collect();
        check("rfft re", &re, &v.out(c, "re"), 1e-14, None);
        check("rfft im", &im, &v.out(c, "im"), 1e-14, None);
    }
    for c in v.of("irfft") {
        let n = c["args"]["n"].as_u64().unwrap() as usize;
        check(
            "irfft",
            &irfft(&cplx(&v.inp(c, "re"), &v.inp(c, "im")), n),
            &v.out(c, "x"),
            1e-14,
            None,
        );
    }
    for c in v.of("rfft_zeropad") {
        let s = rfft(&v.inp(c, "x"), 512);
        let re: Vec<f64> = s.iter().map(|c| c.re).collect();
        check("rfft zero-pad", &re, &v.out(c, "re"), 1e-14, None);
    }
    for c in v.of("leggauss") {
        let x = leggauss_nodes(c["args"]["order"].as_u64().unwrap() as usize);
        check("leggauss", &x, &v.out(c, "x"), 1e-15, None);
    }
    for c in v.of("poly_real") {
        check(
            "poly",
            &poly_real(&cplx(&v.inp(c, "re"), &v.inp(c, "im"))),
            &v.out(c, "c"),
            1e-14,
            None,
        );
    }
    for c in v.of("unwrap") {
        check(
            "unwrap",
            &unwrap(&v.inp(c, "p")),
            &v.out(c, "y"),
            1e-15,
            None,
        );
    }
}

#[test]
fn decimate_stream_is_bit_identical_to_whole() {
    use dsd_signal::resample::Decimate;
    let v = Vectors::load();
    for c in v.of("resample_poly").filter(|c| {
        c["args"]["up"] == 1
            && c["args"]["down"].as_u64().unwrap() > 1
            && c["args"]["default_window"] == false
    }) {
        let q = c["args"]["down"].as_u64().unwrap() as usize;
        let (x, h) = (v.inp(c, "x"), v.inp(c, "window"));
        let whole = resample_poly(&x, 1, q, &h);
        for chunk in [7usize, 1000, 100000] {
            let it = x.chunks(chunk).map(|c| c.to_vec());
            let got: Vec<f64> = Decimate::new(it, x.len(), h.clone(), q).flatten().collect();
            assert_eq!(got, whole, "q {q} chunk {chunk}");
        }
    }
    // a signal longer than one piece, so the piece boundaries are exercised
    let x: Vec<f64> = (0..700_000)
        .map(|i| ((i * 7919) % 1000) as f64 / 1000.0 - 0.5)
        .collect();
    let h = dsd_signal::fir::firwin_lowpass(201, 0.1, Window::Kaiser(8.0));
    let whole = resample_poly(&x, 1, 4, &h);
    let got: Vec<f64> = Decimate::new(x.chunks(100_000).map(|c| c.to_vec()), x.len(), h, 4)
        .flatten()
        .collect();
    assert_eq!(got, whole);
}

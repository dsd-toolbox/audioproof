//! `onebit`: the impulse response of a DSD decoder, against filters whose response is known.

use audioproof::analyse::{group_delay_us, impulse_metrics, response_from_impulse};
use audioproof::onebit::{response, Plan, Response};
use audioproof::rng::Pcg64;

/// A decoder with a known filter: the output sample `m` is the sum of the bits times `f`, which begins `lead` bits before it.
fn decode(bits: &[i8], f: &[f64], dsd: u32, out: u32) -> Vec<f64> {
    let g = |mut a: u64, mut b: u64| {
        while b > 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let k = g(dsd as u64, out as u64);
    let (p, q) = (dsd as u64 / k, out as u64 / k);
    let n = bits.len() as u64 * q / p;
    (0..n)
        .map(|m| {
            // only the samples that lie on a bit are read by the measurement; the others may be anything
            if m % q != 0 {
                return f64::NAN;
            }
            let at = (m / q * p) as usize;
            (0..f.len().min(at + 1))
                .map(|i| f[i] * bits[at - i] as f64)
                .sum()
        })
        .collect()
}

/// A windowed sinc, `n` taps, with its corner at `fc`. `n` is odd: linear phase about its middle.
fn sinc(n: usize, fc: f64, fs: f64) -> Vec<f64> {
    let mid = (n / 2) as f64;
    let h: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 - mid;
            let x = 2.0 * std::f64::consts::PI * fc / fs * t;
            let w = (std::f64::consts::PI * t / n as f64).cos().powi(4);
            w * if t == 0.0 { 1.0 } else { x.sin() / x }
        })
        .collect();
    let s: f64 = h.iter().sum();
    h.iter().map(|v| v / s).collect()
}

fn round(y: &mut [f64], bits: i32) {
    let q = 2f64.powi(bits - 1);
    y.iter_mut().for_each(|v| *v = (*v * q).round() / q);
}

fn measure(f: &[f64], out: u32, spoil: impl Fn(usize, &mut Vec<f64>)) -> Result<Response, String> {
    let plan = Plan::new(2_822_400, out).unwrap();
    let s = plan.stream().unwrap();
    let mut a = decode(&s, f, 2_822_400, out);
    let mut b = decode(&plan.turned(&s), f, 2_822_400, out);
    spoil(0, &mut a);
    spoil(1, &mut b);
    response(&plan, &s, &a, &b, (f.len() / 2) as f64 / 2_822_400.0).map_err(|e| e.to_string())
}

/// The value of the measured response `i` bits after the bit.
fn at(r: &Response, i: usize) -> f64 {
    let k = i as isize - r.start;
    if k < 0 || k as usize >= r.h.len() {
        0.0
    } else {
        r.h[k as usize]
    }
}

#[test]
fn the_response_is_the_filter_at_every_output_rate() {
    let f = sinc(1601, 30_000.0, 2_822_400.0);
    let peak = f[800];
    for out in [44_100, 88_200, 352_800, 48_000, 96_000] {
        let r = measure(&f, out, |_, _| {}).unwrap();
        let worst = (0..f.len()).fold(0.0f64, |m, i| m.max((at(&r, i) - f[i]).abs()));
        assert!(worst < 1e-12 * peak.abs().max(1.0), "{out}: {worst:e}");
        assert!(r.floor_db() < -180.0, "{out}: {}", r.floor_db());
    }
}

/// Rounding to 24 and 16 bits, with random dither: the error the measurement states is the one it has.
#[test]
fn the_error_that_is_stated_is_the_real_one() {
    let f = sinc(1601, 30_000.0, 2_822_400.0);
    for (bits, dither, floor) in [(24, false, -95.0), (24, true, -90.0), (16, true, -40.0)] {
        let r = measure(&f, 88_200, |i, y| {
            if dither {
                let mut g = Pcg64::seed(100 + i as u64);
                let q = 2f64.powi(1 - bits);
                y.iter_mut()
                    .for_each(|v| *v += (g.random() - g.random()) * q);
            }
            round(y, bits);
        })
        .unwrap();
        let d: Vec<f64> = (0..f.len()).map(|i| at(&r, i) - f[i]).collect();
        let rms = (d.iter().map(|v| v * v).sum::<f64>() / d.len() as f64).sqrt();
        println!(
            "{bits} bits, dither {dither}: floor {:.1} dB, error {:e}, real {rms:e}",
            r.floor_db(),
            r.error
        );
        assert!(
            (0.8..1.25).contains(&(rms / r.error)),
            "{bits}: {rms:e} for {:e}",
            r.error
        );
        assert!(r.floor_db() < floor, "{bits}: {}", r.floor_db());
    }
}

/// Ringing, corners and group delay of a filter whose values are known, read from a 24-bit output.
#[test]
fn ringing_corners_and_group_delay_are_those_of_the_filter() {
    let f = sinc(2401, 40_000.0, 2_822_400.0);
    let fs = 2_822_400.0;
    let r = measure(&f, 88_200, |_, y| round(y, 24)).unwrap();
    let (got, want) = (
        impulse_metrics(&r.h, fs, -80.0),
        impulse_metrics(&f, fs, -80.0),
    );
    for k in ["pre_ringing_samples", "post_ringing_samples"] {
        let (g, w) = (got[k].as_f64().unwrap(), want[k].as_f64().unwrap());
        // one lobe of this filter is 35 to 45 bits long; whether the last one just passes the line is up to the rounding
        assert!((g - w).abs() <= 45.0 && w > 200.0, "{k}: {g} for {w}");
    }
    let corner = |h: &[f64], db: f64| {
        let (fr, mag, _) = response_from_impulse(h, fs, 1 << 20);
        let k = mag.iter().position(|m| *m < -db).unwrap();
        fr[k]
    };
    for db in [0.1, 3.0, 60.0] {
        let (g, w) = (corner(&r.h, db), corner(&f, db));
        assert!((g - w).abs() < 0.001 * w, "-{db} dB: {g} for {w}");
    }
    let (fr, gd) = group_delay_us(&r.h, fs, 1 << 17);
    for (x, g) in fr
        .iter()
        .zip(&gd)
        .filter(|(x, _)| (1000.0..20_000.0).contains(*x))
    {
        assert!(g.abs() < 0.05, "{x} Hz: {g} us");
    }
}

/// Minimum phase, a delay and inverted polarity.
#[test]
fn a_filter_that_only_rings_afterwards_is_seen_as_such() {
    let f: Vec<f64> = (0..3000)
        .map(|i| -(-(i as f64) / 120.0).exp() * (i as f64 / 25.0).sin())
        .collect();
    let r = measure(&f, 88_200, |_, y| round(y, 24)).unwrap();
    let m = impulse_metrics(&r.h, 2_822_400.0, -60.0);
    assert_eq!(m["filter_type"], "minimum phase", "{m}");
    assert!(r.h.iter().sum::<f64>() < 0.0);
}

/// What does not follow single bits gives no figure.
#[test]
fn a_converter_that_cannot_be_measured_is_refused() {
    let f = sinc(1601, 30_000.0, 2_822_400.0);
    let e = measure(&f, 88_200, |_, y| y.fill(0.0)).err().unwrap();
    assert!(e.contains("single bits do not come through"), "{e}");
    let e = measure(&f, 88_200, |i, y| {
        let mut g = Pcg64::seed(i as u64);
        y.iter_mut().for_each(|v| *v += 0.05 * (g.random() - 0.5));
    })
    .err()
    .unwrap();
    assert!(e.contains("single bits do not come through"), "{e}");
    let e = measure(&f, 88_200, |_, y| y.truncate(y.len() / 2))
        .err()
        .unwrap();
    assert!(e.contains("ends before"), "{e}");
    assert!(Plan::new(2_822_400, 0).is_err() && Plan::new(2_822_400, 44_101).is_err());
}

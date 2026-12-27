//! The filters and signals of `aes17` against their limits. The sines and the answers are calculated here.

use audioproof::aes17::{
    ccir_weight_db, ccir_weighted, dithered, low_pass, notch, sine_997, NOTCH_Q,
};
use std::f64::consts::PI;

const RATES: [f64; 6] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0, 384_000.0];

fn sine(hz: f64, fs: f64, seconds: f64) -> Vec<f64> {
    (0..(seconds * fs) as usize)
        .map(|k| (2.0 * PI * hz * k as f64 / fs + 0.3).sin())
        .collect()
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
}

/// The level of `hz` in `y` against a sine of amplitude 1. A least-squares fit: the record need not hold whole periods.
fn level(y: &[f64], hz: f64, fs: f64) -> f64 {
    let (mut ss, mut cc, mut sc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (k, v) in y.iter().enumerate() {
        let (s, c) = (2.0 * PI * hz * k as f64 / fs).sin_cos();
        ss += s * s;
        cc += c * c;
        sc += s * c;
        ys += v * s;
        yc += v * c;
    }
    let d = ss * cc - sc * sc;
    let (a, b) = ((ys * cc - yc * sc) / d, (yc * ss - ys * sc) / d);
    20.0 * a.hypot(b).max(1e-30).log10()
}

fn near(what: &str, got: f64, want: f64, within: f64) {
    assert!(
        (got - want).abs() <= within,
        "{what}: reads {got}, is {want}, allowed {within}"
    );
}

#[test]
fn the_low_pass_keeps_the_band_and_removes_the_rest() {
    for fs in RATES {
        for hz in [
            20.0, 100.0, 997.0, 5000.0, 10_000.0, 15_000.0, 18_000.0, 19_000.0, 19_500.0, 20_000.0,
        ] {
            let got = level(&low_pass(&sine(hz, fs, 0.2), fs).unwrap(), hz, fs);
            near(&format!("{hz} Hz at {fs}"), got, 0.0, 0.1);
        }
        for hz in [
            24_000.0, 24_100.0, 25_000.0, 30_000.0, 43_000.0, 90_000.0, 190_000.0,
        ] {
            if hz < fs / 2.0 {
                let y = low_pass(&sine(hz, fs, 0.2), fs).unwrap();
                let left = 20.0 * (rms(&y) * 2f64.sqrt()).log10();
                assert!(left < -60.0, "{hz} Hz at {fs}: {left} dB");
            }
        }
    }
}

#[test]
fn the_notch_removes_the_tone_and_has_the_q_that_is_allowed() {
    assert!((1.2..=3.0).contains(&NOTCH_Q));
    for fs in [44_100.0, 96_000.0, 384_000.0] {
        for tone in [20.0, 41.0, 997.0, 7993.0, 18_000.0] {
            let through = |hz: f64| level(&notch(&sine(hz, fs, 1.5), fs, tone).unwrap(), hz, fs);
            let left = through(tone);
            assert!(left < -140.0, "{tone} Hz at {fs}: {left} dB");
            // Where the response is 3 dB down, seen from outside: on a scale where the filter is symmetrical (the bilinear one)
            // the two frequencies multiply to that of the tone, and their distance is the tone over Q.
            let (w, wide) = (PI * tone / fs, PI * tone / fs / NOTCH_Q);
            let (product, sum) = (w.tan().powi(2), wide.tan() * (1.0 + w.tan().powi(2)));
            let low = ((sum * sum / 4.0 + product).sqrt() - sum / 2.0).atan() * fs / PI;
            let high = ((sum * sum / 4.0 + product).sqrt() + sum / 2.0).atan() * fs / PI;
            let half_power = 10.0 * 0.5f64.log10();
            near(&format!("{low} Hz at {fs}"), through(low), half_power, 0.01);
            near(
                &format!("{high} Hz at {fs}"),
                through(high),
                half_power,
                0.01,
            );
            let q = tone / (high - low);
            assert!((1.2..=3.0).contains(&q), "{tone} Hz at {fs}: Q {q}");
        }
        // far away nothing is lost
        let far = level(&notch(&sine(20.0, fs, 1.5), fs, 997.0).unwrap(), 20.0, fs);
        near("20 Hz beside 997 Hz", far, 0.0, 0.01);
    }
}

/// ITU-R BS.468-4, table 1: frequency, response and tolerance. At 31.5 kHz the tolerance is +2.8 dB, and any amount below.
const BS468: [(f64, f64, f64); 21] = [
    (31.5, -29.9, 2.0),
    (63.0, -23.9, 1.4),
    (100.0, -19.8, 1.0),
    (200.0, -13.8, 0.85),
    (400.0, -7.8, 0.7),
    (800.0, -1.9, 0.55),
    (1000.0, 0.0, 0.5),
    (2000.0, 5.6, 0.5),
    (3150.0, 9.0, 0.5),
    (4000.0, 10.5, 0.5),
    (5000.0, 11.7, 0.5),
    (6300.0, 12.2, 0.0),
    (7100.0, 12.0, 0.2),
    (8000.0, 11.4, 0.4),
    (9000.0, 10.1, 0.6),
    (10_000.0, 8.1, 0.8),
    (12_500.0, 0.0, 1.2),
    (14_000.0, -5.3, 1.4),
    (16_000.0, -11.7, 1.6),
    (20_000.0, -22.2, 2.0),
    (31_500.0, -42.7, 2.8),
];

#[test]
fn the_weighting_is_the_curve_of_bs_468_lowered_to_0_db_at_2_khz() {
    near("2 kHz", ccir_weight_db(2000.0), 0.0, 0.05);
    for (hz, table, tolerance) in BS468 {
        // the table is rounded to 0.1 dB
        let within = 0.06;
        assert!(tolerance == 0.0 || within < tolerance);
        near(
            &format!("curve, {hz} Hz"),
            ccir_weight_db(hz),
            table - 5.6,
            within,
        );
        for fs in [44_100.0, 96_000.0, 192_000.0] {
            if hz < fs / 2.0 {
                let y = ccir_weighted(&sine(hz, fs, 0.6), fs).unwrap();
                near(
                    &format!("filter, {hz} Hz at {fs}"),
                    level(&y, hz, fs),
                    table - 5.6,
                    within,
                );
            }
        }
    }
}

#[test]
fn the_dither_has_the_power_of_a_quarter_step_squared() {
    let n = 1 << 18;
    for bits in [16, 24] {
        let step = 2f64.powi(1 - bits);
        let quiet = dithered(&vec![0.0; n], bits as u32, 1).unwrap();
        // triangular, one step peak: step^2 / 6; rounding: step^2 / 12
        near("dither", 20.0 * (rms(&quiet) / step).log10(), -6.0206, 0.05);
        assert!(quiet.iter().all(|v| (v / step).abs() <= 1.0));
        let mean = quiet.iter().sum::<f64>() / n as f64 / step;
        near("mean, steps", mean, 0.0, 0.005);
        assert_ne!(quiet, dithered(&vec![0.0; n], bits as u32, 2).unwrap());
    }
}

#[test]
fn the_sine_has_its_level_and_never_clips() {
    let (fs, n) = (48_000.0, 1 << 18);
    for bits in [16, 24, 32] {
        let step = 2f64.powi(1 - bits);
        for want in [0.0, -1.0, -20.0, -60.0] {
            let y = sine_997(want, bits as u32, fs, n, 3).unwrap();
            near("level", level(&y, 997.0, fs), want, 0.001);
            assert!(y.iter().all(|v| (-1.0..=1.0 - step).contains(v)));
            assert!(y.iter().all(|v| (v / step).fract() == 0.0));
            let expected: Vec<f64> = (0..n)
                .map(|k| (2.0 * PI * 997.0 * k as f64 / fs).sin())
                .collect();
            let a = 10f64.powf(want / 20.0).min(1.0 - 2.0 * step);
            let error: Vec<f64> = y.iter().zip(&expected).map(|(v, e)| v - a * e).collect();
            if bits < 32 {
                near("noise", 20.0 * (rms(&error) / step).log10(), -6.0206, 0.05);
            }
        }
    }
}

/// The parts together: a tone, its harmonic, and an ultrasonic tone that must not count.
#[test]
fn a_harmonic_is_read_through_low_pass_and_notch() {
    let fs = 192_000.0;
    let harmonic = 1e-3;
    let x: Vec<f64> = sine(997.0, fs, 2.0)
        .iter()
        .zip(sine(5.0 * 997.0, fs, 2.0))
        .zip(sine(50_000.0, fs, 2.0))
        .map(|((a, b), c)| a + harmonic * b + 0.1 * c)
        .collect();
    let y = notch(&low_pass(&x, fs).unwrap(), fs, 997.0).unwrap();
    // what a notch with this Q leaves of the fifth harmonic, from its formula: 1 / sqrt(1 + (1 / (Q (5 - 1/5)))^2)
    let kept = 1.0 / (1.0 + (1.0 / (NOTCH_Q * 4.8)).powi(2)).sqrt();
    let got = 20.0 * (rms(&y) * 2f64.sqrt()).log10();
    near("harmonic", got, 20.0 * (harmonic * kept).log10(), 0.02);
}

#[test]
fn what_cannot_be_done_is_an_error() {
    let x = vec![0.0; 100];
    assert!(low_pass(&x, 96_000.0).is_err(), "too short");
    assert!(ccir_weighted(&x, 96_000.0).is_err(), "too short");
    assert!(notch(&x, 96_000.0, 997.0).is_err(), "too short");
    assert!(low_pass(&x, 32_000.0).is_err(), "no band up to 20 kHz");
    assert!(low_pass(&x, f64::NAN).is_err());
    assert!(notch(&x, 48_000.0, 24_000.0).is_err());
    assert!(notch(&x, 48_000.0, f64::NAN).is_err());
    assert!(dithered(&[1.0], 16, 1).is_err(), "no room for dither");
    assert!(dithered(&[f64::NAN], 16, 1).is_err());
    assert!(dithered(&[0.0], 4, 1).is_err());
    assert!(sine_997(0.1, 16, 48_000.0, 10, 1).is_err());
    assert!(sine_997(-20.0, 16, 1900.0, 10, 1).is_err());
}

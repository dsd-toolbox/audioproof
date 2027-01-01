//! THD+N, dynamic range, idle noise, maximum level and intermodulation of PCM converters: signals and converters whose answer is a
//! formula. The signals, the notch and the sums over frequency are calculated here.

use audioproof::aes17::{ccir_weight_db, NOTCH_Q};
use audioproof::control::NoControl;
use audioproof::device::Work;
use audioproof::filtered::{difference_frequency, modulation, noise, thdn};
use audioproof::levels::db_of;
use audioproof::pcm::PcmStream;
use audioproof::rng::Pcg64;
use audioproof::wav::{write_wav, Subtype};
use audioproof::{pcm_stage, resampler};
use dsd_signal::fir::firwin_lowpass;
use dsd_signal::resample::{default_filter, resample_poly};
use dsd_signal::window::Window;
use serde_json::Value;
use std::f64::consts::PI;
use std::path::Path;

fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

/// The level of an RMS value against a full-scale sine.
fn dbfs(rms: f64) -> f64 {
    db(rms * 2f64.sqrt())
}

fn near(what: &str, got: f64, want: f64, within: f64) {
    assert!(
        (got - want).abs() <= within,
        "{what}: reads {got}, is {want}, allowed {within}"
    );
}

fn num(v: &Value) -> f64 {
    db_of(v).unwrap_or_else(|| panic!("not a number: {v}"))
}

fn sine(amp: f64, hz: f64, fs: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| amp * (2.0 * PI * hz * k as f64 / fs + 0.4).sin())
        .collect()
}

/// White noise, evenly spread, with this RMS.
fn white(rms: f64, n: usize, seed: u64) -> Vec<f64> {
    let mut rng = Pcg64::seed(seed);
    (0..n)
        .map(|_| 12f64.sqrt() * rms * (rng.random() - 0.5))
        .collect()
}

/// The part of the power at `hz` that a notch at `tone` lets through: a second-order notch by the bilinear transform.
fn through_notch(hz: f64, tone: f64, fs: f64) -> f64 {
    let (at, zero) = (2.0 * PI * hz / fs, 2.0 * PI * tone / fs);
    let half = (zero / 2.0 / NOTCH_Q).tan();
    let above = (at.cos() - zero.cos()).powi(2);
    above / (above + (half * at.sin()).powi(2))
}

/// The low-pass lets as much white noise through as one that ends here: half the rate times the sum of its squared taps, which a
/// Kaiser window for 100 dB and 20 to 24 kHz gives at every rate.
const LOW_PASS_HZ: f64 = 21_652.0;

/// The part of the power of white noise at `fs` that `power` lets through behind the low-pass, in dB. Up to 48 kHz it does nothing.
fn share(fs: f64, power: impl Fn(f64) -> f64) -> f64 {
    let top = if fs > 48_000.0 { LOW_PASS_HZ } else { fs / 2.0 };
    let sum: f64 = (0..top as usize).map(|k| power(k as f64 + 0.5)).sum();
    10.0 * (sum / (fs / 2.0)).log10()
}

fn weight(hz: f64) -> f64 {
    10f64.powf(ccir_weight_db(hz) / 10.0)
}

#[test]
fn harmonics_read_as_the_notch_lets_them_through() {
    for fs in [44_100.0, 96_000.0, 384_000.0] {
        for tone in [20.0, 997.0, 5120.0] {
            let n = (1.3 * fs) as usize;
            let (a, h2, h3) = (0.5, 1e-5, 2e-6);
            let mut x = sine(a, tone, fs, n);
            for (i, (p, q)) in sine(h2, 2.0 * tone, fs, n)
                .iter()
                .zip(sine(h3, 3.0 * tone, fs, n))
                .enumerate()
            {
                // an offset does not count
                x[i] += p + q + 0.01;
            }
            let kept = |m: f64| through_notch(m * tone, tone, fs);
            let rest = (h2 * h2 * kept(2.0) + h3 * h3 * kept(3.0)).sqrt();
            let r = thdn(&x, fs, tone).unwrap();
            let what = format!("{tone} Hz at {fs}");
            near(&format!("total, {what}"), r.total_dbfs, db(a), 1e-4);
            near(&what, r.ratio_db(), db(rest / a), 0.002);
        }
    }
}

#[test]
fn a_clean_tone_leaves_nothing() {
    for fs in [44_100.0, 768_000.0] {
        for tone in [20.0, 997.0, 20_000.0] {
            let x = sine(0.9, tone, fs, (1.3 * fs) as usize);
            let r = thdn(&x, fs, tone).unwrap().ratio_db();
            assert!(r < -200.0, "{tone} Hz at {fs}: {r} dB");
        }
    }
}

#[test]
fn white_noise_reads_as_its_share_of_the_band() {
    let rms = 1e-5;
    for fs in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let n = (6.0 * fs) as usize;
        let x = white(rms, n, 7);
        let alone = noise(&x, fs, None).unwrap();
        let level = |power: &dyn Fn(f64) -> f64| dbfs(rms) + share(fs, power);
        let what = |s: &str| format!("{s} at {fs}");
        near(&what("noise"), alone.unweighted_dbfs, level(&|_| 1.0), 0.06);
        near(&what("weighted"), alone.ccir_rms_dbfs, level(&weight), 0.1);
        let with_tone: Vec<f64> = sine(1e-3, 997.0, fs, n)
            .iter()
            .zip(&x)
            .map(|(a, b)| a + b)
            .collect();
        let beside = noise(&with_tone, fs, Some(997.0)).unwrap();
        let notch = |f: f64| through_notch(f, 997.0, fs);
        near(
            &what("noise beside a tone"),
            beside.unweighted_dbfs,
            level(&notch),
            0.06,
        );
        near(
            &what("weighted beside a tone"),
            beside.ccir_rms_dbfs,
            level(&|f| weight(f) * notch(f)),
            0.1,
        );
        let ratio = thdn(&with_tone, fs, 997.0).unwrap().ratio_db();
        near(&what("THD+N"), ratio, level(&notch) + 60.0, 0.06);
    }
}

fn add(x: &mut [f64], y: &[f64]) {
    x.iter_mut().zip(y).for_each(|(a, b)| *a += b);
}

#[test]
fn the_products_of_two_tones_read_as_they_are() {
    for fs in [44_100.0, 48_000.0, 192_000.0] {
        let n = (1.1 * fs) as usize;
        let mut x = sine(0.3, 18_000.0, fs, n);
        // the upper tone, an offset and the product at 22 kHz do not count
        for (amp, hz) in [
            (0.2, 20_000.0),
            (3e-5, 2000.0),
            (4e-5, 16_000.0),
            (1e-3, 22_000.0),
        ] {
            add(&mut x, &sine(amp, hz, fs, n));
        }
        x.iter_mut().for_each(|v| *v += 0.01);
        let r = difference_frequency(&x, fs).unwrap();
        near("18 kHz", r.reference_dbfs, db(0.3), 0.001);
        near("2 kHz", r.products[0].db, db(1e-4), 0.001);
        near("16 kHz", r.products[1].db, db(4e-5 / 0.3), 0.001);
        near("both", r.sum_db(), db(5e-5 / 0.3), 0.001);
        assert!(r.floor_db() < -200.0, "{}", r.floor_db());

        let mut x = sine(0.4, 41.0, fs, n);
        // the second pair of sidebands does not count
        for (amp, hz) in [
            (0.1, 7993.0),
            (3e-5, 7952.0),
            (4e-5, 8034.0),
            (1e-3, 7911.0),
            (1e-3, 8075.0),
        ] {
            add(&mut x, &sine(amp, hz, fs, n));
        }
        let r = modulation(&x, fs).unwrap();
        near("7993 Hz", r.reference_dbfs, db(0.1), 0.001);
        near("sidebands", r.sum_db(), db(5e-4), 0.001);
        assert!(r.floor_db() < -200.0, "{}", r.floor_db());
    }
}

/// A line of white noise holds its share of the power: 1 Hz of half the rate.
#[test]
fn the_floor_of_a_product_is_the_noise_beside_it() {
    let (fs, rms) = (48_000.0, 1e-4);
    let mut x = sine(0.5, 18_000.0, fs, 48_000);
    add(&mut x, &white(rms, 48_000, 3));
    let r = difference_frequency(&x, fs).unwrap();
    let want = dbfs(rms) - 10.0 * (fs / 2.0).log10() - db(0.5);
    for p in &r.products {
        // the mean of 32 lines: one standard deviation is 0.8 dB
        near("floor", p.floor_db, want, 2.5);
        assert!(p.db < p.floor_db + 12.0);
    }
}

#[test]
fn what_cannot_be_read_is_an_error() {
    assert!(modulation(&[0.0; 47_999], 48_000.0).is_err(), "no second");
    let silent = difference_frequency(&[0.0; 48_000], 48_000.0).unwrap();
    assert!(silent.sum_db().is_nan(), "silence has no distortion");
    assert!(thdn(&[0.0; 100], 48_000.0, 997.0).is_err(), "too short");
    assert!(noise(&[0.0; 100], 48_000.0, None).is_err(), "too short");
    assert!(noise(&[0.0; 40_000], 32_000.0, None).is_err(), "no band");
    let silent = thdn(&[0.0; 48_000], 48_000.0, 997.0).unwrap();
    assert!(silent.ratio_db().is_nan(), "silence has no THD+N");
}

/// The figures of a stage that keeps the rate.
fn stage(rate: u32, fault: impl Fn(&[f64]) -> Vec<f64>) -> Value {
    let stage = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        write_wav(o, &[fault(&x[0])], rate, Subtype::Float64)
    };
    let r = pcm_stage::measure_rate(&stage, rate, None, &NoControl).unwrap();
    assert_eq!(r["filtered"]["tested"], true, "{}", r["filtered"]);
    r["filtered"].clone()
}

const A: f64 = 1e-3;
const B: f64 = 2e-3;

fn polynomial(v: f64) -> f64 {
    v + A * v * v + B * v * v * v
}

/// THD+N of [`polynomial`] for a tone: the second and the third harmonic, and nothing above.
fn polynomial_thdn(level: f64, hz: f64, fs: f64) -> f64 {
    let a = 10f64.powf(level / 20.0);
    let (h1, h2, h3) = (
        a + 0.75 * B * a.powi(3),
        A * a * a / 2.0,
        B * a.powi(3) / 4.0,
    );
    let kept = |m: f64| through_notch(m * hz, hz, fs);
    let rest = (h2 * h2 * kept(2.0) + h3 * h3 * kept(3.0)).sqrt();
    db(rest / (h1 * h1 + h2 * h2 + h3 * h3).sqrt())
}

fn reads_the_polynomial(r: &Value, fs: f64) {
    let rows = |key: &str| r[key].as_array().unwrap().clone();
    let (levels, tones) = (rows("thdn_against_level"), rows("thdn_against_frequency"));
    let inputs: Vec<f64> = levels.iter().map(|v| num(&v["input_dbfs"])).collect();
    assert_eq!(
        inputs,
        [-80.0, -70.0, -60.0, -50.0, -40.0, -30.0, -20.0, -10.0, 0.0]
    );
    // 20 Hz to 20 kHz in steps of an octave at most, and 997 Hz, at two levels
    assert_eq!(tones.len(), 24);
    for at in tones.chunks(12) {
        assert_eq!((num(&at[0]["hz"]), num(&at[11]["hz"])), (20.0, 20_000.0));
        for w in at.windows(2) {
            assert!(num(&w[1]["hz"]) <= 2.0 * num(&w[0]["hz"]));
        }
    }
    let mut read = 0;
    for v in levels.iter().chain(&tones) {
        let (hz, level) = (num(&v["hz"]), num(&v["input_dbfs"]));
        // above 5120 Hz the harmonics leave the band; further down they are near the dither of the test signal
        if hz <= 5120.0 && level >= -40.0 {
            let want = polynomial_thdn(level, hz, fs);
            near(&v.to_string(), num(&v["thdn_db"]), want, 0.01);
            assert_eq!(v["at_floor"], false, "{v}");
            read += 1;
        }
    }
    assert_eq!(read, 5 + 2 * 10);
}

/// The products of [`polynomial`] against the upper or lower tone, for two tones of amplitude `a` and `b`.
fn reads_the_products(r: &Value) {
    // what the square and the cube of two sines give at the tone with amplitude `a`, and at the products
    let at_tone = |a: f64, b: f64| a + B * (0.75 * a.powi(3) + 1.5 * a * b * b);
    let (second, third) = (A * 0.25, 0.75 * B * 0.125);
    let d = &r["difference_frequency"];
    assert_eq!(d["tones_hz"], serde_json::json!([18_000, 20_000]));
    let want = db(second.hypot(third) / at_tone(0.5, 0.5));
    near("difference-frequency", num(&d["imd_db"]), want, 0.01);
    let want = db(third / at_tone(0.5, 0.5));
    near("third order", num(&d["products"][1]["db"]), want, 0.01);
    let m = &r["modulation"];
    let want = db(A * 0.8 * 0.2 * 2f64.sqrt() / at_tone(0.2, 0.8));
    near("modulation", num(&m["imd_db"]), want, 0.01);
    assert_eq!(
        (&d["at_floor"], &m["at_floor"]),
        (&false.into(), &false.into())
    );
}

#[test]
fn a_stage_with_two_harmonics_reads_as_its_formula() {
    for rate in [48_000, 96_000] {
        // late by 0.1 s and with an offset: neither counts
        let r = stage(rate, |x| {
            let late = rate as usize / 10;
            (0..x.len())
                .map(|k| 0.01 + polynomial(k.checked_sub(late).map_or(0.0, |k| x[k])))
                .collect()
        });
        reads_the_polynomial(&r, f64::from(rate));
        reads_the_products(&r);
        assert_eq!(r["full_scale"]["comes_through"], true);
    }
}

#[test]
fn a_converter_with_two_harmonics_reads_as_its_formula() {
    let (from, to) = (44_100, 96_000);
    let converter = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        let (up, down, _) = default_filter(to as usize, from as usize);
        let widest = up.max(down);
        let h = firwin_lowpass(256 * widest + 1, 0.96 / widest as f64, Window::Kaiser(16.0));
        let y: Vec<Vec<f64>> = x
            .iter()
            .map(|c| {
                let y = resample_poly(c, up, down, &h);
                y.into_iter().map(polynomial).collect()
            })
            .collect();
        write_wav(o, &y, rate, Subtype::Float64)
    };
    let r = resampler::measure_pair(&converter, from, to, &NoControl).unwrap();
    assert_eq!(r["filtered"]["tested"], true, "{}", r["filtered"]);
    reads_the_polynomial(&r["filtered"], f64::from(to));
    reads_the_products(&r["filtered"]);
}

#[test]
fn dither_of_16_bits_reads_as_a_quarter_of_a_step_squared() {
    let (rate, fs) = (48_000, 48_000.0);
    let step = 2f64.powi(-15);
    let r = stage(rate, |x| {
        let mut rng = Pcg64::seed(99);
        x.iter()
            .map(|v| (v / step + rng.random() - rng.random()).round() * step)
            .collect()
    });
    let level = |power: &dyn Fn(f64) -> f64| dbfs(step / 2.0) + share(fs, power);
    let notch = |f: f64| through_notch(f, 997.0, fs);
    let idle = &r["idle_noise"];
    near("idle", num(&idle["unweighted_dbfs"]), level(&|_| 1.0), 0.06);
    near(
        "idle, weighted",
        num(&idle["ccir_rms_dbfs"]),
        level(&weight),
        0.12,
    );
    assert_eq!(idle["at_floor"], false);
    let range = &r["dynamic_range"];
    near(
        "range, unweighted",
        num(&range["unweighted_db"]),
        -level(&notch),
        0.06,
    );
    let want = -level(&|f| weight(f) * notch(f));
    near("range", num(&range["ccir_rms_db"]), want, 0.12);
    assert_eq!(range["at_floor"], false);
    for v in r["thdn_against_level"].as_array().unwrap() {
        let input = num(&v["input_dbfs"]);
        if input >= -60.0 {
            near(
                &v.to_string(),
                num(&v["thdn_db"]),
                level(&notch) - input,
                0.2,
            );
        }
    }
}

#[test]
fn a_stage_that_changes_nothing_reads_the_floor() {
    let r = stage(44_100, |x| x.to_vec());
    let rows = |key: &str| r[key].as_array().unwrap().clone();
    for v in rows("thdn_against_level")
        .iter()
        .chain(&rows("thdn_against_frequency"))
    {
        assert_eq!(v["at_floor"], true, "{v}");
        near(&v.to_string(), num(&v["thdn_db"]), num(&v["floor_db"]), 0.1);
    }
    let full = &r["thdn_against_level"][8];
    // the dither of 32 bits: -189.6 dBFS
    near("full scale", num(&full["thdn_db"]), -189.8, 0.3);
    assert_eq!(r["dynamic_range"]["at_floor"], true);
    assert_eq!(r["idle_noise"]["at_floor"], true);
    assert_eq!(r["full_scale"]["comes_through"], true);
    near("level", num(&r["full_scale"]["output_dbfs"]), 0.0, 1e-4);
    for key in ["difference_frequency", "modulation"] {
        assert_eq!(r[key]["at_floor"], true, "{}", r[key]);
        assert!(num(&r[key]["imd_db"]) < -200.0, "{}", r[key]);
    }
    assert_eq!(r["maximum_level"]["at_full_scale"], true);
    assert_eq!(r["maximum_level"]["input_dbfs"], 0.0);
    assert_eq!(r["thdn_against_output_level"], r["thdn_against_level"]);
}

#[test]
fn a_gain_moves_the_idle_noise_and_no_ratio() {
    let r = stage(48_000, |x| x.iter().map(|v| v * 0.1).collect());
    near("level", num(&r["full_scale"]["output_dbfs"]), -20.0, 1e-4);
    near("short", num(&r["full_scale"]["short_by_db"]), 0.0, 1e-4);
    // the noise is that of the test signal, 20 dB lower: still nothing of the stage
    assert_eq!(r["idle_noise"]["at_floor"], true, "{}", r["idle_noise"]);
    assert_eq!(r["dynamic_range"]["at_floor"], true);
}

#[test]
fn full_scale_that_is_clipped_is_named() {
    let r = stage(48_000, |x| x.iter().map(|v| v.clamp(-0.5, 0.5)).collect());
    let full = &r["full_scale"];
    assert_eq!(full["comes_through"], false, "{full}");
    // the RMS of a sine clipped at half its peak
    let t = 0.5f64.asin();
    let square = (2.0 / PI) * (t / 2.0 - (2.0 * t).sin() / 4.0 + 0.25 * (PI / 2.0 - t));
    // harmonics above half the rate are folded, so nothing is lost at 48 kHz
    near(
        "short",
        num(&full["short_by_db"]),
        -dbfs(square.sqrt()),
        0.02,
    );
    assert!(num(&full["thdn_db"]) > -40.0);
    // by the Fourier series of a clipped sine, THD+N is -41.37 dB at -5.8 dBFS and -37.63 dB at -5.7 dBFS
    let level = &r["maximum_level"];
    assert_eq!(level["input_dbfs"], -5.8, "{level}");
    near("out", num(&level["output_dbfs"]), -5.841, 0.001);
    let rows = r["thdn_against_output_level"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0]["input_dbfs"], -75.8);
    near("top", num(&rows[7]["thdn_db"]), -41.37, 0.02);
    near("next", num(&rows[6]["output_dbfs"]), -15.8, 1e-4);
    assert_eq!(rows[6]["at_floor"], true);
}

/// A limiter without distortion: above half of full scale only the level falls behind, by 0.3 dB at -5.72 dBFS.
#[test]
fn a_level_that_falls_behind_ends_the_range() {
    let r = stage(48_000, |x| {
        let block = 960;
        let peaks: Vec<f64> = x
            .chunks(block)
            .map(|c| c.iter().fold(0.0, |m: f64, v| m.max(v.abs())))
            .collect();
        x.iter()
            .enumerate()
            .map(|(k, v)| {
                let at = k / block;
                let near = &peaks[at.saturating_sub(1)..(at + 2).min(peaks.len())];
                v * (0.5 / near.iter().fold(0.5, |m: f64, v| m.max(*v)))
            })
            .collect()
    });
    let level = &r["maximum_level"];
    assert_eq!(level["input_dbfs"], -5.8, "{level}");
    near("out", num(&level["output_dbfs"]), db(0.5), 0.001);
    assert_eq!(r["full_scale"]["comes_through"], false);
}

/// The second harmonic of the size of a sine is 0.42 of its peak: -33 dB at every level with a twentieth of it.
#[test]
fn a_stage_that_lets_no_level_through_has_no_maximum() {
    let r = stage(48_000, |x| x.iter().map(|v| v + 0.05 * v.abs()).collect());
    let level = &r["maximum_level"];
    assert_eq!(level["found"], false, "{level}");
    assert!(level["why"].as_str().unwrap().contains("at no level"));
    assert_eq!(r["thdn_against_output_level"], serde_json::json!([]));
}

#[test]
fn silence_out_of_dither_is_minus_infinity() {
    let r = stage(48_000, |x| {
        x.iter()
            .map(|v| if v.abs() < 1e-8 { 0.0 } else { *v })
            .collect()
    });
    assert_eq!(r["idle_noise"]["ccir_rms_dbfs"], "-inf");
    assert_eq!(r["idle_noise"]["at_floor"], true);
}

#[test]
fn a_rate_without_the_band_is_not_tested_and_the_table_says_it() {
    let r = resampler::run(None, &[(48_000, 32_000), (44_100, 48_000)], &NoControl).unwrap();
    assert_eq!(r["pairs"][0]["filtered"]["tested"], false);
    let text = resampler::table(&r);
    assert!(
        text.contains("not tested: the band up to 20 kHz needs rates of 44100 Hz or more"),
        "{text}"
    );
    for name in [
        "THD+N, notch",
        "maximum level",
        "IMD",
        "dynamic range",
        "idle noise",
    ] {
        assert_eq!(text.matches(name).count(), 1, "{name}: {text}");
    }
    let r = pcm_stage::run_channels(None, &[48_000], None, 2, &NoControl).unwrap();
    let rate = &r["rates"][0];
    assert_eq!(rate["filtered"]["tested"], true);
    assert_eq!(rate["right"]["filtered"]["tested"], true);
    let rows = rate["channel_comparison"].as_array().unwrap();
    let key = "/filtered/dynamic_range/ccir_rms_db";
    assert!(rows.iter().any(|r| r["key"] == key), "{rows:?}");
    assert_eq!(pcm_stage::table(&r).matches("dynamic range").count(), 2);
}

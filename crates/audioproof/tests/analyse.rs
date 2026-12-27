//! Every analyser against the recorded Python results (small synthetic records).
mod common;
use audioproof::analyse::*;
use audioproof::levels::SILENT;
use common::*;
use serde_json::Value;

fn f(c: &Value, k: &str) -> f64 {
    c["args"][k].as_f64().unwrap()
}
fn u(c: &Value, k: &str) -> usize {
    c["args"][k].as_u64().unwrap() as usize
}

/// Recursive comparison: numbers within `tol` (absolute and relative), everything else equal.
fn same(path: &str, got: &Value, want: &Value, tol: f64, worst: &mut f64) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            let d = (a - b).abs() / b.abs().max(1.0);
            *worst = worst.max(d);
            assert!(d <= tol, "{path}: {a} vs {b}");
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(
                a.keys().collect::<std::collections::BTreeSet<_>>(),
                b.keys().collect::<std::collections::BTreeSet<_>>(),
                "{path}: keys"
            );
            for (k, v) in a {
                same(&format!("{path}.{k}"), v, &b[k], tol, worst);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                same(&format!("{path}[{i}]"), x, y, tol, worst);
            }
        }
        _ => assert_eq!(got, want, "{path}"),
    }
}

const TOL: f64 = 1e-9;

fn win(s: &str) -> Win {
    if s == "bh7" {
        Win::Bh7
    } else {
        Win::Rect
    }
}

/// Python held the noise against the level the -60 dB tone should have. The tone counts as it is now, so the range is lower by what
/// the tone lost, here less than 0.001 dB, and never higher. The noise itself is compared exactly.
fn own_tone(got: &Value, want: &mut Value) {
    let near = |k: &str, g: f64, w: f64| {
        let loss = if k == "dr_spread_db" {
            (w - g).abs()
        } else {
            w - g
        };
        assert!((-1e-9..1e-3).contains(&loss), "{k}: {g} for {w}");
    };
    for k in ["dr_db", "dr_a_db", "dr_spread_db", "dr_a_windows_db"] {
        match (&got[k], &want[k]) {
            (Value::Number(g), Value::Number(w)) => {
                near(k, g.as_f64().unwrap(), w.as_f64().unwrap())
            }
            (Value::Array(g), Value::Array(w)) => {
                assert_eq!(g.len(), w.len());
                g.iter()
                    .zip(w)
                    .for_each(|(g, w)| near(k, g.as_f64().unwrap(), w.as_f64().unwrap()));
            }
            (g, w) => assert_eq!(g, w, "{k}"),
        }
        if want.get(k).is_some() {
            want[k] = got[k].clone();
        }
    }
}

#[test]
fn analysers_match_python() {
    let v = Vectors::load("analyse");
    let mut worst = 0.0f64;
    let mut n = 0;
    for c in &v.cases {
        let fname = c["fn"].as_str().unwrap();
        let want = &c["result"];
        let x = || v.inp(c, "x");
        let got: Value = match fname {
            "power_spectrum" => {
                let p = power_spectrum(
                    &x(),
                    u(c, "nfft"),
                    win(c["args"]["window"].as_str().unwrap()),
                );
                check("power_spectrum", &p, &v.out(c, "p"), 1e-12);
                continue;
            }
            "bh7" => {
                check("bh7", &bh7(u(c, "n")), &v.out(c, "w"), 1e-14);
                continue;
            }
            "tone_metrics" => tone_metrics(
                &x(),
                f(c, "fs"),
                f(c, "f0"),
                u(c, "nfft"),
                (20.0, 20000.0),
                9,
                c["args"]["wide"].as_f64(),
            ),
            "dynamic_range" => {
                dynamic_range(&x(), f(c, "fs"), f(c, "f0"), u(c, "nfft"), (20.0, 20000.0))
            }
            "dynamic_range_windows" => dynamic_range_windows(
                &x(),
                f(c, "fs"),
                f(c, "f0"),
                u(c, "nfft"),
                3,
                (20.0, 20000.0),
            ),
            "noise_floor" => {
                let (o, _, p) = noise_floor(
                    &x(),
                    f(c, "fs"),
                    u(c, "nfft"),
                    8,
                    &[(20.0, 20000.0), (20000.0, 40000.0), (40000.0, 96000.0)],
                );
                check("noise_floor p", &p, &v.out(c, "p"), 1e-12);
                o
            }
            "ultrasonic_peak" => {
                let mut u = ultrasonic_peak(
                    &x(),
                    f(c, "fs"),
                    u(c, "nfft"),
                    8,
                    20000.0,
                    None,
                    &ULTRASONIC_BANDS,
                );
                // newer than the recorded results; it has its own test below
                u.as_object_mut().unwrap().remove("density_narrow_dbfs_hz");
                u
            }
            "imd_smpte" => imd_smpte(&x(), f(c, "fs"), u(c, "nfft"), f(c, "f1"), f(c, "f2"), 4),
            "imd_ccif" => imd_ccif(&x(), f(c, "fs"), u(c, "nfft"), f(c, "f1"), f(c, "f2")),
            "multitone_metrics" => {
                let bins: Vec<usize> = c["args"]["bins"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|b| b.as_u64().unwrap() as usize)
                    .collect();
                multitone_metrics(&x(), f(c, "fs"), u(c, "nfft"), &bins, 8, None, 20000.0)
            }
            "jtest_metrics" => {
                jtest_metrics(&x(), f(c, "fs"), u(c, "nfft"), 8, 24, None, 6.0, -3.0)
            }
            "linearity" => {
                let marks: Vec<(f64, usize, usize)> = c["args"]["marks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|m| {
                        (
                            m[0].as_f64().unwrap(),
                            m[1].as_u64().unwrap() as usize,
                            m[2].as_u64().unwrap() as usize,
                        )
                    })
                    .collect();
                linearity(&x(), &marks, f(c, "fs"), f(c, "f0"), u(c, "nfft"), 0.0)
            }
            "crosstalk" => {
                serde_json::json!({"v": crosstalk(&v.inp(c, "driven"), &v.inp(c, "silent"), f(c, "fs"), f(c, "f0"), u(c, "nfft"))})
            }
            "channel_match" => channel_match(
                &v.inp(c, "a"),
                &v.inp(c, "b"),
                f(c, "fs"),
                f(c, "f0"),
                u(c, "nfft"),
            ),
            "dc_offset" => dc_offset(&x()),
            "polarity" => serde_json::json!({"v": polarity(&v.inp(c, "o"), &v.inp(c, "i"))}),
            "gain_error_db" => {
                let g = gain_error_db(&x(), f(c, "fs"), f(c, "expected"), 0.5);
                serde_json::json!({"v": if g.is_finite() { serde_json::json!(g) } else { Value::Null }})
            }
            "impulse_metrics" => impulse_metrics(&v.inp(c, "h"), f(c, "fs"), -60.0),
            "step_metrics" => step_metrics(&v.inp(c, "s"), f(c, "fs")),
            "response_from_impulse" => {
                let (fr, mag, ph) = response_from_impulse(&v.inp(c, "h"), f(c, "fs"), u(c, "nfft"));
                check("resp f", &fr, &v.out(c, "f"), 1e-15);
                check("resp mag", &mag, &v.out(c, "mag"), 1e-9);
                check("resp phase", &ph, &v.out(c, "ph"), 1e-9);
                continue;
            }
            "group_delay_us" => {
                let (fr, gd) = group_delay_us(&v.inp(c, "h"), f(c, "fs"), u(c, "nfft"));
                check("gd f", &fr, &v.out(c, "f"), 1e-15);
                check("gd", &gd, &v.out(c, "gd"), 1e-6);
                continue;
            }
            "response_metrics" => {
                response_metrics(&v.inp(c, "f"), &v.inp(c, "mag"), 1000.0, (20.0, 20000.0))
            }
            "alias_images" => alias_images(&x(), f(c, "fs"), f(c, "f0"), u(c, "nfft")),
            "spur_report" => spur_report(&x(), f(c, "fs"), f(c, "f0"), u(c, "nfft"), -100.0),
            "bit_density" => {
                let b: Vec<i8> = v.inp(c, "b").iter().map(|&x| x as i8).collect();
                check("bit_density", &bit_density(&b, 28), &v.out(c, "d"), 0.0);
                continue;
            }
            "longest_run" => {
                let b: Vec<i8> = v.inp(c, "b").iter().map(|&x| x as i8).collect();
                serde_json::json!({"v": longest_run(&b)})
            }
            "stability" => {
                let b: Vec<i8> = v.inp(c, "b").iter().map(|&x| x as i8).collect();
                let mut s = StabilityScan::new(28);
                for piece in b.chunks(777) {
                    s.feed(piece);
                }
                s.report().unwrap()
            }
            other => panic!("no test for {other}"),
        };
        let mut want = want.clone();
        if fname.starts_with("dynamic_range") {
            own_tone(&got, &mut want);
        }
        if fname == "alias_images" {
            // nothing is left beside the harmonics; Python had -3000 dB for that, its smallest number
            assert_eq!(want["image_db"], -3000.0);
            want["image_db"] = SILENT.into();
        }
        same(fname, &got, &want, TOL, &mut worst);
        n += 1;
    }
    println!("{n} analyser results compared, worst relative difference {worst:.2e}");
}

/// One level reference for tones and noise: the rms of a full-scale sine (AES17). A sine that peaks at -6.02 dBFS
/// reads -6.02 dBFS, and its level minus the noise level is the true signal-to-noise ratio. Checked against the
/// arithmetic, not against Python, because both once read tones 3.01 dB low (analysis version 2).
#[test]
fn tone_and_noise_levels_use_the_same_reference() {
    use audioproof::analyse as an;
    let (fs, n) = (48000.0, 1usize << 16);
    let f0 = 1365.0 * fs / n as f64; // a whole number of periods
    let level = 20.0 * 0.5f64.log10();
    // the "noise" is a second sine 100 dB down, so its rms is known exactly
    let f1 = 4001.0 * fs / n as f64;
    let x: Vec<f64> = (0..n)
        .map(|k| {
            let t = 2.0 * std::f64::consts::PI * k as f64 / fs;
            0.5 * (f0 * t).sin() + 0.5e-5 * (f1 * t).sin()
        })
        .collect();
    assert!((an::tone_level_db(&x, fs, f0, n) - level).abs() < 1e-3);
    let m = an::tone_metrics(&x, fs, f0, n, (20.0, 20000.0), 9, None);
    let tone = m["fundamental_dbfs"].as_f64().unwrap();
    let noise = m["noise_dbfs"].as_f64().unwrap();
    assert!(
        (tone - level).abs() < 1e-3,
        "tone reads {tone}, not {level}"
    );
    assert!(
        (tone - noise - 100.0).abs() < 0.01,
        "SNR reads {}",
        tone - noise
    );
    assert!((tone - noise + m["thdn_db"].as_f64().unwrap()).abs() < 0.01);
}

/// White noise reads its analytic density both ways. Noise that climbs 6 dB per octave reads the density at 50 kHz in the
/// narrow figure, and more in the third octave.
#[test]
fn the_narrow_density_is_the_density_at_the_frequency() {
    let fs = 352_800.0;
    let mut rng = audioproof::rng::Pcg64::seed(5);
    let white: Vec<f64> = (0..1 << 21)
        .map(|_| 12f64.sqrt() * 1e-3 * (rng.random() - 0.5))
        .collect();
    let read = |x: &[f64]| {
        let u = ultrasonic_peak(x, fs, 1 << 14, 200, 20000.0, None, &ULTRASONIC_BANDS);
        let at = |k: &str| u[k]["50000"].as_f64().unwrap();
        (at("density_dbfs_hz"), at("density_narrow_dbfs_hz"))
    };
    // power of 1e-6 over half the rate, against a full-scale sine (+3.01 dB)
    let want = -60.0 - 10.0 * (fs / 2.0f64).log10() + 3.0103;
    let (third, narrow) = read(&white);
    assert!(
        (third - want).abs() < 0.2 && (narrow - want).abs() < 0.2,
        "{third} {narrow} {want}"
    );
    let climbing: Vec<f64> = white.windows(2).map(|w| w[1] - w[0]).collect();
    let gain = 20.0 * (2.0 * (std::f64::consts::PI * 50e3 / fs).sin()).log10();
    let (third, narrow) = read(&climbing);
    assert!(
        (narrow - want - gain).abs() < 0.2,
        "{narrow} {}",
        want + gain
    );
    assert!(third > narrow, "{third} {narrow}");
}

/// A converter that mutes the quiet tone for a while has no dynamic range, also when the last window has the tone again.
#[test]
fn a_tone_that_drops_out_in_one_window_is_not_measured() {
    let (fs, n) = (352_800.0, 1 << 16);
    let f0 = 1000.0f64;
    let a = 10f64.powf((audioproof::levels::ref_dbfs() - 60.0) / 20.0);
    let tone: Vec<f64> = (0..3 * n)
        .map(|k| a * (2.0 * std::f64::consts::PI * f0 * k as f64 / fs).sin())
        .collect();
    let read = |x: &[f64]| dynamic_range_windows(x, fs, f0, n, 3, (20.0, 20000.0));
    assert!(read(&tone)["dr_a_db"].is_number());
    let mut gap = tone.clone();
    gap[..n].fill(0.0);
    let r = read(&gap);
    assert!(
        r["dr_a_db"].is_null() && r["not_measured"].is_string(),
        "{r}"
    );
}

/// Every number of a result that is large enough to be a floor of the arithmetic and no level.
fn absurd(path: &str, v: &Value, found: &mut Vec<String>) {
    match v {
        Value::Number(x) if path.contains("db") && x.as_f64().unwrap().abs() > 1000.0 => {
            found.push(format!("{path}: {x}"));
        }
        Value::Object(o) => o
            .iter()
            .for_each(|(k, v)| absurd(&format!("{path}/{k}"), v, found)),
        Value::Array(a) => a.iter().for_each(|v| absurd(path, v, found)),
        _ => {}
    }
}

/// GitHub issue 38: exact zeros are minus infinity, as in SoX and ffmpeg, and never a large finite number.
#[test]
fn exact_silence_is_minus_infinity() {
    let (fs, n) = (48_000.0, 1usize << 14);
    let f0 = 341.0 * fs / n as f64;
    let zeros = vec![0.0; 3 * n];
    let band = (20.0, 20_000.0);
    let noise = noise_floor(&zeros, fs, n, 4, &[band]).0;
    for k in ["a_weighted_dbfs", "unweighted_dbfs", "density_1k_dbfs_hz"] {
        assert_eq!(noise[k], SILENT, "{k}");
    }
    assert_eq!(noise["bands"]["20-20000"], SILENT);
    let tone = tone_metrics(&zeros, fs, f0, n, band, 9, None);
    assert_eq!(tone["fundamental_dbfs"], SILENT);
    // a ratio to nothing is not measured: silence is no perfect tone
    for k in ["thd_db", "thdn_db", "thdn_a_db", "sinad_db"] {
        assert!(tone[k].is_null(), "{k}: {}", tone[k]);
    }
    let range = dynamic_range(&zeros, fs, f0, n, band);
    assert_eq!(range["noise_dbfs"], SILENT);
    assert!(range["dr_db"].is_null() && range["not_measured"].is_string());
    assert_eq!(dc_offset(&zeros)["dc_dbfs"], SILENT);
    assert_eq!(tone_level_db(&zeros, fs, f0, n), f64::NEG_INFINITY);
    let sine: Vec<f64> = (0..n)
        .map(|k| (2.0 * std::f64::consts::PI * f0 * k as f64 / fs).sin())
        .collect();
    assert_eq!(crosstalk(&sine, &zeros, fs, f0, n), f64::NEG_INFINITY);
    let all = serde_json::json!({
        "noise_db": noise, "tone_db": tone, "range_db": range,
        "ultrasonic_db": ultrasonic_peak(&zeros, fs, n, 4, 5_000.0, None, &[(5_000.0, 10_000.0)]),
        "smpte_db": imd_smpte(&zeros, fs, n, 60.0, 7_000.0, 4),
        "ccif_db": imd_ccif(&zeros, fs, n, 19_000.0, 20_000.0),
        "multitone_db": multitone_metrics(&zeros, fs, n, &[100, 200], 2, None, 20_000.0),
        "jtest_db": jtest_metrics(&zeros, fs, n, 2, 24, None, 6.0, -3.0),
        "linearity_db": linearity(&zeros, &[(-6.0, 0, n)], fs, f0, n, 0.0),
        "alias_db": alias_images(&zeros, fs, f0, n),
    });
    let mut found = vec![];
    absurd("", &all, &mut found);
    found.retain(|p| !p.contains("_hz:"));
    assert!(found.is_empty(), "{found:?}");
}

//! Parity with the Python tool: the whole quick profile on the built-in reference as a class A, B and C device.
//! Every figure is held against the spread of eight Python runs (oracle/gen_quick.py). There is no general tolerance:
//! a figure that does not move between the Python runs has to agree closely, a noisy one has to lie near them.
//!
//! The tests named `full_*` do the same with the full profile, for a release (`cargo test -- --ignored full`). The stored results
//! of 0.1.4 have it once for class A and B; how wide a figure may lie comes from the eight quick runs, which use the same signals.
mod common;
use dsd_measure::control::NoControl;
use dsd_measure::device::{Device, ReferenceDevice};
use dsd_measure::measure::measure_device;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn flat(o: &Value, k: String, out: &mut BTreeMap<String, Value>) {
    match o {
        Value::Object(m) => {
            for (a, b) in m {
                flat(b, format!("{k}/{a}"), out);
            }
        }
        Value::Array(v) => {
            for (i, b) in v.iter().enumerate() {
                flat(b, format!("{k}[{i}]"), out);
            }
        }
        v => {
            out.insert(k, v.clone());
        }
    }
}

/// How far a figure may be from the middle of the Python runs: twice their range, plus a small step for rounding.
/// Eight runs give only a rough idea of the spread (their range is about 2.8 standard deviations), and some 530 figures
/// are compared at once; twice the range is where a figure from the same noise fails about once in many whole runs.
///
/// `shift` is for the full profile, which was stored once: that one run is not the middle of the eight. While it lies inside
/// their range it is at most half the range away from the middle, and that half is added.
fn allowed(key: &str, (lo, hi): (f64, f64), width: f64, shift: bool) -> f64 {
    let db = ["_db", "dbfs", "/at_hz/", "/error_at/", "noise_"];
    let step = if db.iter().any(|d| key.contains(d)) {
        0.01
    } else {
        1e-6 * lo.abs().max(hi.abs()) + 1e-9
    };
    (if shift { 2.5 } else { 2.0 }) * width + step
}

/// A figure in dB below this is no signal at all in 64-bit arithmetic.
const NOTHING_DB: f64 = -290.0;

/// Figures with a written reason why the rule above does not fit: (class, part of the key, reason).
const EXCEPTIONS: &[(&str, &str, &str)] = &[
    (
        "ABC",
        "/design_floor/ranges/",
        "only the port gives the range of its eight runs",
    ),
    ("ABC", "/design_floor/runs", "as above"),
    (
        "BC",
        "/density_narrow_dbfs_hz/",
        "newer than the recorded runs; tests/analyse.rs holds it against the calculated density",
    ),
    (
        "B",
        "/is_stable",
        "newer than the recorded runs; made of figures that are compared here",
    ),
    ("ABC", "/design_floor/text", "as above"),
    (
        "ABC",
        "/thd_wide_vs_frequency/5000",
        "a harmonic at the edge of being counted, see common::wide_thd_below_its_bound; its bound is compared",
    ),
    ("ABC", "/thd_wide_vs_frequency/10000", "as above"),
    ("ABC", "/thd_wide_vs_frequency/15000", "as above"),
    (
        "C",
        "/thd_wide_vs_frequency",
        "above the audio band: the built-in converter takes away the ultrasonic noise it gets, the Python one did not",
    ),
    ("C", "/noise/bands/20000-40000", "as above"),
    ("C", "/noise/bands/40000-96000", "as above"),
    ("C", "/noise_idle_pattern", "as above"),
    ("C", "/tone_15k/above_audio", "as above"),
    ("C", "/tone_15k/count_above", "as above"),
    ("C", "/filter_summary/minus_", "as above: the impulse is read with that noise"),
    ("C", "/impulse/", "as above"),
    ("C", "/step/settle_1pct_ms", "as above"),
    ("C", "/overload_recovery/residual_peak", "as above"),
    (
        "C",
        "/imd_ccif/imd_percent",
        "the same figure as imd_db, which is compared; in percent the range of eight runs is too narrow on the loud side",
    ),
];

/// The smallest and largest number of the runs; nulls (no harmonic stood above the noise in that run) are left out.
/// None when a run gives something else, or when no run gives a number.
fn range(runs: &[Value]) -> Option<(f64, f64)> {
    if !runs.iter().all(|v| v.is_number() || v.is_null()) {
        return None;
    }
    let nums = runs.iter().filter_map(Value::as_f64);
    nums.fold(None, |r, x| match r {
        None => Some((x, x)),
        Some((lo, hi)) => Some((lo.min(x), hi.max(x))),
    })
}

/// The figures of `got` that do not agree with the Python runs, one line each. `recorded` is the committed file of the quick
/// profile; `fresh`, when given, holds the stored figures of the full profile, which are compared instead.
fn outside(class: &str, got: &Value, recorded: &Value, fresh: Option<&Value>) -> Vec<String> {
    let want = fresh.unwrap_or(recorded).as_object().unwrap();
    let mut figures = BTreeMap::new();
    flat(got, String::new(), &mut figures);
    let mut bad = Vec::new();
    let excepted = |k: &str| {
        EXCEPTIONS
            .iter()
            .any(|e| e.0.contains(class) && k.contains(e.1))
    };
    for k in figures
        .keys()
        .filter(|k| !want.contains_key(*k) && !excepted(k))
    {
        bad.push(format!("{k}: not in Python"));
    }
    for (k, w) in want {
        if excepted(k) {
            continue;
        }
        let Some(g) = figures.get(k) else {
            bad.push(format!("{k}: missing"));
            continue;
        };
        let w = w.as_array().unwrap();
        match (g.as_f64(), range(w)) {
            (Some(x), Some((lo, hi))) => {
                let eight = recorded[k].as_array().and_then(|r| range(r));
                let width = eight.map_or(0.0, |(a, b)| b - a).max(hi - lo);
                let tol = allowed(k, (lo, hi), width, fresh.is_some());
                // Below any signal there is only the rounding noise of the arithmetic, or exact zero: the figure says "no
                // difference", so the port has to say the same, and its value there means nothing.
                let outside = if hi < NOTHING_DB {
                    x >= NOTHING_DB
                } else {
                    (x - (lo + hi) / 2.0).abs() > tol
                };
                if outside {
                    bad.push(format!("{k}: {x}, Python {lo} to {hi}, allowed {tol:.3e}"));
                }
            }
            _ if w.contains(g) => {}
            _ => bad.push(format!("{k}: {g}, Python {}", w[0])),
        }
    }
    bad
}

fn read(p: &std::path::Path) -> Value {
    let text = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    serde_json::from_slice(&text).unwrap()
}

fn data(name: &str) -> Value {
    read(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name),
    )
}

fn check(class: &str, dev: &dyn Device, profile: &str, recorded: &Value, fresh: Option<&Value>) {
    let r = measure_device(dev, profile, 88200, None, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    common::wide_thd_below_its_bound(&r["metrics"]);
    let bad = outside(class, &r["metrics"], &recorded[class], fresh);
    assert!(
        bad.is_empty(),
        "class {class}, {profile}: {} of {} figures outside:\n{}",
        bad.len(),
        recorded[class].as_object().unwrap().len(),
        bad.join("\n")
    );
}

fn compare(class: &str, dev: &dyn Device) {
    let mut recorded = data("quick.json");
    if class == "C" {
        audio_band_of_class_a(&mut recorded);
    }
    check(class, dev, "quick", &recorded, None);
}

/// The recorded class C runs are wrong in the audio band: the Python converter cut every sample at the peak level, with the
/// ultrasonic noise of the DSD on it (SINAD 61 dB at 0 dB SACD). The built-in converter adds nothing that can be heard, so
/// class C has to give the figures of class A there. `step2.rs` also has a tone with a calculated answer.
fn audio_band_of_class_a(recorded: &mut Value) {
    let a = recorded["A"].as_object().unwrap().clone();
    let c = recorded["C"].as_object_mut().unwrap();
    let audio = [
        "/tone_0dbsacd/",
        "/tone_peak/",
        "/thdn_vs_frequency/",
        "/thd_wide_vs_frequency_bound/",
        "/dynamic_range/",
        "/noise/",
        "/imd_ccif/",
        "/imd_smpte/",
        "/imd_sweep/",
        "/multitone/",
        "/jtest/",
        "/linearity/",
        "/crosstalk/",
        "/tone_15k/audio_band/",
        "/gain_error_db",
    ];
    let mut replaced = 0;
    for (k, v) in a {
        // a class C output is read at 352.8 kHz: that rate, and the bands that end at its half, are its own
        let own = k.ends_with("/output_rate") || k.contains("/bands/");
        if audio.iter().any(|p| k.starts_with(p)) && !own {
            c.insert(k, v);
            replaced += 1;
        }
    }
    assert!(replaced > 100, "{replaced}");
}

/// These figures of 0.1.4 are 3.01 dB too low (see the changelog).
const LOW_LEVELS: &[&str] = &[
    "/tone_mean_dbfs",
    "/tone_min_dbfs",
    "/residual_mean_dbfs",
    "/residual_max_dbfs",
    "/carrier_dbfs",
];

/// The full profile against the stored results of 0.1.4. The rows of the rate table are not in the quick profile: their range
/// comes from eight runs of this version whose inputs differ by 1e-12 each (`full_rates.json`).
fn compare_full(class: &str, dev: &dyn Device) {
    let mut recorded = data("quick.json");
    if let Value::Object(rates) = data("full_rates.json") {
        recorded["B"].as_object_mut().unwrap().extend(rates);
    }
    let mut full = data("full.json")[class].take();
    for (k, v) in full.as_object_mut().unwrap() {
        if LOW_LEVELS.iter().any(|e| k.ends_with(e)) {
            v[0] = json!(v[0].as_f64().unwrap() + 20.0 * std::f64::consts::SQRT_2.log10());
        }
    }
    full["/analysis_version"] = json!([3]);
    // the full profile reads three windows of the quiet tone, the quick one two: the third is one more of the same kind
    let window = "/dynamic_range/dr_a_windows_db";
    recorded[class][format!("{window}[2]")] = recorded[class][format!("{window}[0]")].clone();
    // what 0.1.4 did not have yet is compared with the quick runs
    for (k, v) in recorded[class].as_object().unwrap() {
        let newer = [
            "/dynamic_range/dr_",
            "/image_rejection/",
            "/reference_floor/chain_range/",
        ];
        if newer.iter().any(|p| k.starts_with(p)) && full.get(k).is_none() {
            full[k.as_str()] = v.clone();
        }
    }
    check(class, dev, "full", &recorded, Some(&full));
}

/// The comparison itself can fail: a figure that moved in the fresh runs is named, one that stayed is not.
#[test]
fn a_figure_that_moved_is_named() {
    let recorded = json!({"/noise_db": [-120.0, -121.0], "/fixed": [5.0], "/word": ["yes"]});
    let got = json!({"noise_db": -120.4, "fixed": 5.0, "word": "yes"});
    let names = |fresh: Option<Value>| -> Vec<String> {
        let bad = outside("A", &got, &recorded, fresh.as_ref());
        let mut names: Vec<String> = bad
            .iter()
            .map(|b| b.split(':').next().unwrap().to_string())
            .collect();
        names.sort();
        names
    };
    assert!(names(None).is_empty());
    let same = json!({"/noise_db": [-120.1, -120.2], "/fixed": [5.0], "/word": ["yes"]});
    assert!(names(Some(same)).is_empty());
    let moved = json!({"/noise_db": [-124.0, -124.1], "/fixed": [5.1], "/word": ["no"]});
    assert_eq!(names(Some(moved)), ["/fixed", "/noise_db", "/word"]);
    let other = json!({"/noise_db": [-120.1], "/fixed": [5.0], "/new": [1.0]});
    assert_eq!(names(Some(other)), ["/new", "/word"]);
}

#[test]
fn class_a() {
    compare("A", &ReferenceDevice::new_class_a(2822400, 44100));
}

#[test]
fn class_b() {
    compare("B", &ReferenceDevice::new(2822400));
}

#[test]
fn class_c() {
    compare("C", &ReferenceDevice::new_class_c(2822400, 11289600));
}

#[test]
#[ignore = "minutes; run for a release"]
fn full_class_a() {
    compare_full("A", &ReferenceDevice::new_class_a(2822400, 44100));
}

#[test]
#[ignore = "minutes; run for a release"]
fn full_class_b() {
    let rates = vec![5_644_800, 11_289_600];
    compare_full("B", &ReferenceDevice::new(2822400).with_rates(rates));
}

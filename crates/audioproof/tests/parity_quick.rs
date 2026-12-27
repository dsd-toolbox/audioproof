//! Parity with the Python tool: the whole quick profile on the built-in reference as a class A, B and C device, and (ignored
//! by default, run nightly) the full profile as a class A and B device, with the rate table at DSD128 and DSD256.
//! Every figure is held against the spread of eight Python runs (oracle/gen_quick.py). There is no general tolerance:
//! a figure that does not move between the Python runs has to agree closely, a noisy one has to lie near them.
mod common;
use audioproof::control::NoControl;
use audioproof::device::{Device, ReferenceDevice};
use audioproof::levels::db_of;
use audioproof::measure::measure_device;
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
/// `shift` is for the full profile, which was recorded once: that one run is not the middle of the eight. While it lies inside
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
        "/analysis_version",
        "4 since every figure refers to the level of the input: these converters are at that level, so no figure moved; 5 since the \
         impulse response of class A is read without the noise of the stream",
    ),
    (
        "A",
        "/impulse/",
        "read from single bits since version 5; the recorded ones are read through noise. tests/onebit.rs holds the new ones against \
         filters whose response is known",
    ),
    ("A", "/filter_summary/", "as above"),
    ("A", "/group_delay_us/", "as above"),
    (
        "C",
        "/group_delay_us/",
        "null since version 5: the recorded 57, 67 and -27 us are the noise of the stream, and are marked as not measurable",
    ),
    ("BC", "/filter_summary/measurable", "newer than the recorded runs"),
    (
        "ABC",
        "/channels/",
        "the check between the channels, newer than the recorded runs; src/stereo.rs holds it against known faults",
    ),
    ("ABC", "/level/", "the level itself, stated since then"),
    (
        "ABC",
        "/decoder_alone/alias_rejection_db",
        "Python's is 8 to 13 dB too good, its test tones cancelled in pairs; src/floor.rs holds ours against the filters' taps",
    ),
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

/// The figures of `got` that do not agree with the Python runs, one line each. `recorded` is the committed file;
/// `fresh`, when given, holds the run of the full profile, which the figures are compared with instead.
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
        match (db_of(g), range(w)) {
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

fn compare(class: &str, dev: &dyn Device) {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/quick.json");
    let mut recorded = read(p.as_ref());
    if class == "C" {
        audio_band_of_class_a(&mut recorded);
    }
    let r = measure_device(dev, "quick", 88200, None, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    common::wide_thd_below_its_bound(&r["metrics"]);
    let bad = outside(class, &r["metrics"], &recorded[class], None);
    assert!(
        bad.is_empty(),
        "class {class}: {} of {} figures outside:\n{}",
        bad.len(),
        recorded[class].as_object().unwrap().len(),
        bad.join("\n")
    );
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

/// Exact silence agrees with a Python figure that is only rounding noise, and with no other.
#[test]
fn silence_agrees_only_with_no_signal() {
    let got = json!({"null_db": "-inf"});
    let bad = |python: Value| outside("A", &got, &json!({ "/null_db": python }), None);
    assert!(bad(json!([-368.7, -368.8])).is_empty());
    assert_eq!(bad(json!([-368.7, -289.0])).len(), 1);
    assert_eq!(bad(json!([-140.0, -140.1])).len(), 1);
    assert_eq!(bad(json!([null])).len(), 1);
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

/// How the levels of analysis version 2 (Python 0.1.4) read in version 3: a tone in dBFS is 10 lg 2 dB higher (CHANGELOG.md).
const VERSION_3: [&str; 5] = [
    "/tone_min_dbfs",
    "/tone_mean_dbfs",
    "/residual_max_dbfs",
    "/residual_mean_dbfs",
    "/jtest/carrier_dbfs",
];

/// Figures of the full profile that Python 0.1.4 did not have, or that name the version: (part of the key, reason).
const NEWER: &[(&str, &str)] = &[
    ("/analysis_version", "2 in 0.1.4, 5 now"),
    (
        "/level/",
        "the level of the converter, stated since version 4",
    ),
    ("/level_db", "the same for a row of the rate table"),
    (
        "/reference_floor/chain_range/",
        "a table of recorded ranges, added after 0.1.4",
    ),
    ("/dynamic_range/dr_a_windows_db", "added after 0.1.4"),
    ("/dynamic_range/dr_spread_", "added after 0.1.4"),
    ("/image_rejection/", "a test added after 0.1.4"),
];

/// A figure of the rate table that moves more at its rate than at DSD64, with the lowest and highest of eight runs of this
/// program there (`thd_spread_at_dsd256`). Only the width is taken from them; the figure is held against Python's.
const SPREAD_AT_RATE: [(&str, [f64; 2]); 1] = [("/rates/DSD256/thd_db", [-198.87, -196.54])];

/// The figure of the quick profile whose spread a figure of the full profile has: itself, or for the rows of the rate
/// table the same figure of the main measurement.
fn quick_key(k: &str) -> String {
    let Some((_, k)) = k.strip_prefix("/rates/").and_then(|r| r.split_once('/')) else {
        return k.into();
    };
    match k {
        "dr_a_db" => "/dynamic_range/dr_a_db".into(),
        "noise_a_dbfs" => "/noise/a_weighted_dbfs".into(),
        _ if k.contains('/') => format!("/{k}"),
        _ => format!("/tone_0dbsacd/{k}"),
    }
}

/// The full profile against the published full-profile run of Python 0.1.4 (tests/data/full.json: the metrics of
/// examples/reference-chain at the tag v0.1.4, unchanged). That is one run, so the width comes from the eight recorded
/// quick runs: the same signals through the same chain, and shorter records, which do not spread less.
/// `rates` true compares the rate table alone, false everything else, so the two can run side by side.
fn compare_full(class: &str, dev: &dyn Device, rates: bool) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let quick = read(&dir.join("quick.json"))[class].take();
    let mut want = read(&dir.join("full.json"))[class].take();
    let want = want.as_object_mut().unwrap();
    let newer = |k: &str| NEWER.iter().any(|n| k.contains(n.0));
    want.retain(|k, _| k.starts_with("/rates/") == rates && !newer(k));
    assert!(!want.is_empty());
    let mut widths = serde_json::Map::new();
    for (k, v) in want.iter_mut() {
        if VERSION_3.iter().any(|e| k.ends_with(e)) {
            v[0] = json!(v[0].as_f64().unwrap() + 10.0 * 2f64.log10());
        }
        let own = SPREAD_AT_RATE.iter().find(|s| s.0 == k);
        let width = own.map_or_else(|| quick[quick_key(k)].clone(), |s| json!(s.1));
        widths.insert(k.clone(), width);
    }
    let only = ["rate_table".to_string()];
    let only = rates.then_some(&only[..]);
    let start = std::time::Instant::now();
    let mut r = measure_device(dev, "full", 88200, only, &NoControl).unwrap();
    println!(
        "class {class}: {:.0} s, by test: {}",
        start.elapsed().as_secs_f64(),
        r["timing_s"]
    );
    #[cfg(target_os = "linux")]
    for l in std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("VmHWM"))
    {
        println!("class {class}: peak memory of all tests of this process so far: {l}");
    }
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    if rates {
        r["metrics"] = json!({"rates": r["metrics"]["rates"]});
    }
    if !rates {
        common::wide_thd_below_its_bound(&r["metrics"]);
    }
    let mut bad = outside(class, &r["metrics"], &json!(widths), Some(&json!(want)));
    bad.retain(|b| !newer(b));
    assert!(
        bad.is_empty(),
        "class {class}: {} of {} figures outside:\n{}",
        bad.len(),
        want.len(),
        bad.join("\n")
    );
}

#[test]
#[ignore = "takes minutes: the nightly job runs it"]
fn parity_full_class_a() {
    let dev = ReferenceDevice::new_class_a(2822400, 44100);
    compare_full("A", &dev, false);
}

#[test]
#[ignore = "takes minutes: the nightly job runs it"]
fn parity_full_class_b() {
    compare_full("B", &ReferenceDevice::new(2822400), false);
}

#[test]
#[ignore = "takes minutes: the nightly job runs it"]
fn parity_full_class_b_rates() {
    let dev = ReferenceDevice::new(2822400).with_rates(vec![5644800, 11289600]);
    compare_full("B", &dev, true);
}

/// How far the THD row of the rate table moves at DSD256: eight runs with the input scaled by 1 + k * 1e-12, the way the
/// quick runs of Python were recorded. `SPREAD_AT_RATE` has the result.
#[test]
#[ignore = "diagnostic: where SPREAD_AT_RATE comes from"]
fn thd_spread_at_dsd256() {
    use audioproof::{analyse, floor, levels, signals};
    let fs = 352800.0;
    let f0 = signals::coherent_freq(1000.0, fs, 1 << 18);
    let n = (2.2 * 88200.0) as usize;
    let mut x = signals::sine(f0, levels::ref_dbfs(), 88200.0, n, 0.0);
    x.extend(signals::sine(
        f0,
        levels::ref_dbfs() - 60.0,
        88200.0,
        n,
        0.0,
    ));
    let run = |k: usize| {
        let scale = 1.0 + k as f64 * 1e-12;
        let (y, _) = floor::encode_decode_h(
            &x, 88200, 11289600, None, scale, 352800, 20000.0, &NoControl,
        )
        .unwrap();
        let y = &y[y.len() / 2 - (1 << 18)..y.len() / 2];
        let m = analyse::tone_metrics(y, fs, f0, 1 << 18, (20.0, 20000.0), 9, None);
        m["thd_db"].as_f64().unwrap()
    };
    let mut all = vec![];
    for half in [0, 4] {
        std::thread::scope(|s| {
            let t: Vec<_> = (half..half + 4)
                .map(|k| {
                    let run = &run;
                    s.spawn(move || run(k))
                })
                .collect();
            all.extend(t.into_iter().map(|t| t.join().unwrap()));
        });
    }
    println!("THD at DSD256: {all:?}");
}

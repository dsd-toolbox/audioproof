//! Parity with the Python tool: the whole quick profile on the built-in reference as a class A and B device.
//! Every figure is held against the spread of eight Python runs (oracle/gen_quick.py). There is no general tolerance:
//! a figure that does not move between the Python runs has to agree closely, a noisy one has to lie near them.
use dsd_measure::control::NoControl;
use dsd_measure::device::{Device, ReferenceDevice};
use dsd_measure::measure::measure_device;
use serde_json::Value;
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
fn allowed(key: &str, lo: f64, hi: f64) -> f64 {
    let db = ["_db", "dbfs", "/at_hz/", "/error_at/", "noise_"];
    let step = if db.iter().any(|d| key.contains(d)) {
        0.01
    } else {
        1e-6 * lo.abs().max(hi.abs()) + 1e-9
    };
    2.0 * (hi - lo) + step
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
    ("ABC", "/design_floor/text", "as above"),
];

fn compare(class: &str, dev: &dyn Device) {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/quick.json");
    let all: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let want = all[class].as_object().unwrap();
    let r = measure_device(dev, "quick", 88200, None, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    let mut got = BTreeMap::new();
    flat(&r["metrics"], String::new(), &mut got);
    let mut bad = Vec::new();
    let excepted = |k: &str| {
        EXCEPTIONS
            .iter()
            .any(|e| e.0.contains(class) && k.contains(e.1))
    };
    for k in got
        .keys()
        .filter(|k| !want.contains_key(*k) && !excepted(k))
    {
        bad.push(format!("{k}: not in Python"));
    }
    for (k, w) in want {
        if excepted(k) {
            continue;
        }
        let Some(g) = got.get(k) else {
            bad.push(format!("{k}: missing"));
            continue;
        };
        let w = w.as_array().unwrap();
        // null: no harmonic stood above the noise in that run
        let nums: Vec<f64> = w.iter().filter_map(Value::as_f64).collect();
        let numeric = !nums.is_empty() && w.iter().all(|v| v.is_number() || v.is_null());
        match (g.as_f64(), numeric) {
            (Some(x), true) => {
                let lo = nums.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let (mid, tol) = ((lo + hi) / 2.0, allowed(k, lo, hi));
                // Below any signal there is only the rounding noise of the arithmetic, or exact zero: the figure says "no
                // difference", so the port has to say the same, and its value there means nothing.
                let outside = if hi < NOTHING_DB {
                    x >= NOTHING_DB
                } else {
                    (x - mid).abs() > tol
                };
                if outside {
                    bad.push(format!("{k}: {x}, Python {lo} to {hi}, allowed {tol:.3e}"));
                }
            }
            _ if w.contains(g) => {}
            _ => bad.push(format!("{k}: {g}, Python {}", w[0])),
        }
    }
    assert!(
        bad.is_empty(),
        "class {class}: {} of {} figures outside:\n{}",
        bad.len(),
        want.len(),
        bad.join("\n")
    );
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

//! Parity with the Python tool: the whole quick profile on the built-in reference as a class A and B device.
//! Every figure is held against the spread of eight Python runs (oracle/gen_quick.py). There is no general tolerance:
//! a figure that does not move between the Python runs has to agree closely, a noisy one has to lie near them.
//!
//! The nightly oracle job sets `DSDM_QUICK_FRESH` to a folder with `quick_A.json` and `quick_B.json`, recorded that night from
//! the Python tool as it is now, with fewer runs. The port is then held against the middle of the fresh runs, so a change of
//! the Python tool that moves a figure shows; the width still comes from the eight recorded runs (see `allowed`).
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
/// `shift` is for fresh runs, whose middle is not the middle of the eight: while they lie inside the recorded range, the two
/// middles are at most half that range apart, and that half is added. Four runs alone are too few to give the width: held
/// against four of the eight recorded runs by this rule, about eight figures of each class fall outside for no reason.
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
/// `fresh`, when given, holds the runs the figures are compared with instead.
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

fn compare(class: &str, dev: &dyn Device) {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/quick.json");
    let recorded = read(p.as_ref());
    // a folder that is named but holds no file for this class is an error, never a silent return to the recorded runs
    let fresh = std::env::var_os("DSDM_QUICK_FRESH").map(|d| {
        let p = std::path::Path::new(&d).join(format!("quick_{class}.json"));
        println!("class {class}: against fresh runs");
        read(&p)[class].take()
    });
    let r = measure_device(dev, "quick", 88200, None, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    let bad = outside(class, &r["metrics"], &recorded[class], fresh.as_ref());
    assert!(
        bad.is_empty(),
        "class {class}: {} of {} figures outside:\n{}",
        bad.len(),
        recorded[class].as_object().unwrap().len(),
        bad.join("\n")
    );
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

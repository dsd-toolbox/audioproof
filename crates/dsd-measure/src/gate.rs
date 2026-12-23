//! Release gate: compare two device results figure by figure (port of `gate.py`).

use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::path::Path;

pub const GATE_METRICS: &[(&str, &[&str], &str, f64)] = &[
    (
        "SINAD, 1 kHz at 0 dB SACD",
        &["tone_0dbsacd", "sinad_db"],
        "higher",
        0.6,
    ),
    (
        "THD, 1 kHz at 0 dB SACD",
        &["tone_0dbsacd", "thd_db"],
        "lower",
        1.5,
    ),
    (
        "THD+N A-weighted, 1 kHz at 0 dB SACD",
        &["tone_0dbsacd", "thdn_a_db"],
        "lower",
        0.6,
    ),
    (
        "SINAD at the peak level",
        &["tone_peak", "sinad_db"],
        "higher",
        0.6,
    ),
    (
        "Dynamic range, A-weighted",
        &["dynamic_range", "dr_a_db"],
        "higher",
        0.5,
    ),
    (
        "Noise 20 Hz-20 kHz, A-weighted",
        &["noise", "a_weighted_dbfs"],
        "lower",
        0.2,
    ),
    (
        "Noise 20 Hz-20 kHz",
        &["noise", "unweighted_dbfs"],
        "lower",
        0.2,
    ),
    ("Gain error at 1 kHz", &["gain_error_db"], "abs", 0.001),
    (
        "Lowest level within 0.5 dB",
        &["linearity", "lowest_level_within_0p5_db"],
        "lower",
        6.1,
    ),
    (
        "Worst alias image",
        &["alias_tones", "worst_image_db"],
        "lower",
        6.0,
    ),
];

pub fn load_metrics(path: &Path) -> Result<Value> {
    let p = if path.is_dir() {
        path.join("results.json")
    } else {
        path.to_path_buf()
    };
    let text = std::fs::read_to_string(&p)
        .map_err(|_| Error::Format(format!("{}: no results.json here", p.display())))?;
    let data: Value =
        serde_json::from_str(&text).map_err(|e| Error::Format(format!("{}: {e}", p.display())))?;
    data.get("metrics")
        .cloned()
        .ok_or_else(|| Error::Format(format!("{} is not a device results file", p.display())))
}

fn get_f64(m: &Value, path: &[&str]) -> Option<f64> {
    let mut cur = m;
    for &k in path {
        cur = cur.get(k)?;
    }
    let v = cur.as_f64()?;
    v.is_finite().then_some(v)
}

pub fn check_same_conditions(old: &Value, new: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for (k, what) in [
        ("analysis_version", "analysis version"),
        ("device_class", "device class"),
        ("dsd_rate", "DSD rate"),
    ] {
        match (old.get(k), new.get(k)) {
            (None, None) => out.push(format!(
                "{what} is not recorded in the old result and the new result"
            )),
            (None, _) => out.push(format!("{what} is not recorded in the old result")),
            (_, None) => out.push(format!("{what} is not recorded in the new result")),
            (Some(a), Some(b)) if a != b => out.push(format!("{what} differs ({a} and {b})")),
            _ => {}
        }
    }
    out
}

pub fn compare(old: &Value, new: &Value, scale: f64) -> Vec<Value> {
    GATE_METRICS
        .iter()
        .map(|&(label, path, better, rep)| {
            let a = get_f64(old, path);
            let b = get_f64(new, path);
            let tol = rep * scale;
            let (change, verdict) = match (a, b) {
                (None, None) => (None, "not measured"),
                (None, Some(_)) => (None, "new"),
                (Some(_), None) => (None, "missing"),
                (Some(x), Some(y)) => {
                    let gain = match better {
                        "higher" => y - x,
                        "lower" => x - y,
                        "abs" => x.abs() - y.abs(),
                        _ => 0.0,
                    };
                    let v = if gain > tol {
                        "better"
                    } else if gain < -tol {
                        "worse"
                    } else {
                        "same"
                    };
                    (Some(y - x), v)
                }
            };
            json!({
                "label": label,
                "key": path.join("."),
                "old": a,
                "new": b,
                "change": change,
                "repeatability": tol,
                "verdict": verdict,
            })
        })
        .collect()
}

pub fn passed(rows: &[Value]) -> bool {
    let compared = rows
        .iter()
        .any(|r| matches!(r["verdict"].as_str(), Some("better" | "same" | "worse")));
    compared
        && !rows
            .iter()
            .any(|r| matches!(r["verdict"].as_str(), Some("worse" | "missing")))
}

pub fn format_table(rows: &[Value], old_name: &str, new_name: &str) -> String {
    let fmt = |v: &Value| v.as_f64().map_or("-".to_string(), |x| format!("{x:.3}"));
    let mut lines = vec![format!(
        "{:<38}  {:>10}  {:>10}  {:>10}  {:>8}  verdict",
        "Figure", old_name, new_name, "change", "tol"
    )];
    for r in rows {
        let ch = r["change"]
            .as_f64()
            .map_or("-".to_string(), |x| format!("{x:+.3}"));
        lines.push(format!(
            "{:<38}  {:>10}  {:>10}  {:>10}  {:>8.3}  {}",
            r["label"].as_str().unwrap_or(""),
            fmt(&r["old"]),
            fmt(&r["new"]),
            ch,
            r["repeatability"].as_f64().unwrap_or(0.0),
            r["verdict"].as_str().unwrap_or(""),
        ));
    }
    let ok = passed(rows);
    lines.push(String::new());
    lines.push(if ok {
        "PASS: no figure is worse beyond repeatability".into()
    } else {
        "FAIL: at least one figure is worse beyond repeatability or missing".into()
    });
    lines.join("\n")
}

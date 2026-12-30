//! Release gate: compare two device results figure by figure (port of `gate.py`).
//!
//! The rule behind it: **nothing measured is never a pass.** A figure that is missing, on either side or on both, fails the
//! gate, unless the test cannot give it for this device or the caller accepts it by name. Silence is no low noise either: a noise
//! figure that is silent in the new result only has the verdict `silent`, which fails too unless it is accepted.

use crate::error::{Error, Result};
use crate::levels::{db_of, db_value, noise_of};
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

/// The whole `results.json` of a device, from the file or its folder.
pub fn load_result(path: &Path) -> Result<Value> {
    let p = if path.is_dir() {
        path.join("results.json")
    } else {
        path.to_path_buf()
    };
    let text = std::fs::read_to_string(&p)
        .map_err(|_| Error::Format(format!("{}: no results.json here", p.display())))?;
    let data: Value =
        serde_json::from_str(&text).map_err(|e| Error::Format(format!("{}: {e}", p.display())))?;
    match data.get("metrics") {
        Some(Value::Object(_)) => Ok(data),
        _ => Err(Error::Format(format!(
            "{} is not a device results file",
            p.display()
        ))),
    }
}

fn get_f64(m: &Value, path: &[&str]) -> Option<f64> {
    let mut cur = m;
    for &k in path {
        cur = cur.get(k)?;
    }
    let read = if is_noise(path) { noise_of } else { db_of };
    read(cur).filter(|v| *v < f64::INFINITY)
}

/// Is this the level of the noise with a silent input? A converter that mutes its output there has none to read, so silence
/// never wins this figure.
pub(crate) fn is_noise(path: &[&str]) -> bool {
    path[0] == "noise"
}

/// Why two results cannot be compared: a condition that differs or is not recorded, or a test that failed.
pub fn check_same_conditions(old: &Value, new: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for (part, k, what) in [
        ("metrics", "analysis_version", "analysis version"),
        ("metrics", "device_class", "device class"),
        ("metrics", "dsd_rate", "DSD rate"),
        ("run", "output_rate", "output rate"),
        ("run", "in_rate", "PCM rate of the test signals"),
        ("run", "source_dsd_rate", "DSD source"),
        ("run", "profile", "profile"),
        ("run", "tests", "list of tests"),
    ] {
        let read = |r: &Value| -> Option<Value> {
            let mut v = r[part].get(k)?.clone();
            // no figure compared here comes from the stress test, which older results do not have
            if let (true, Some(list)) = (k == "tests", v.as_array_mut()) {
                list.retain(|t| t != "stress");
            }
            Some(v)
        };
        match (read(old), read(new)) {
            (None, None) => out.push(format!(
                "{what} is not recorded in the old result and the new result"
            )),
            (None, _) => out.push(format!("{what} is not recorded in the old result")),
            (_, None) => out.push(format!("{what} is not recorded in the new result")),
            (Some(a), Some(b)) if a != b => out.push(format!("{what} differs ({a} and {b})")),
            _ => {}
        }
    }
    // a result without the entry is one of one channel, as all were before there was a choice
    let channels = |r: &Value| r["run"].get("channels").cloned().unwrap_or(json!(1));
    let (a, b) = (channels(old), channels(new));
    for (name, n) in [("old", &a), ("new", &b)] {
        if !matches!(n.as_u64(), Some(1 | 2)) {
            out.push(format!(
                "the number of channels in the {name} result is {n}, not 1 or 2"
            ));
        }
    }
    if a != b {
        out.push(format!("number of channels differs ({a} and {b})"));
    }
    // recorded only where it is not the usual one
    let format = |r: &Value| {
        let f = r["run"].get("input_format").cloned();
        f.unwrap_or(json!("pcm32"))
    };
    let (a, b) = (format(old), format(new));
    if a != b {
        out.push(format!("format of the PCM input differs ({a} and {b})"));
    }
    // older results do not have it: there was one decoder
    let decoder = |r: &Value| {
        let db = r["run"].get("decoder_stop_band_db").cloned();
        db.unwrap_or(json!(160))
    };
    let (a, b) = (decoder(old), decoder(new));
    if a != b {
        out.push(format!("stop band of the decoder differs ({a} and {b} dB)"));
    }
    // older results do not have it: there was one modulator
    let modulator = |r: &Value| {
        let name = r["run"].get("reference_modulator").cloned();
        name.unwrap_or(json!("usual"))
    };
    let (a, b) = (modulator(old), modulator(new));
    if a != b {
        out.push(format!("reference modulator differs ({a} and {b})"));
    }
    for (name, r) in [("old", old), ("new", new)] {
        match r["errors"].as_array() {
            Some(e) if e.is_empty() => {}
            Some(e) => out.push(format!("tests failed in the {name} result: {}", json!(e))),
            None => out.push(format!(
                "failed tests are not recorded in the {name} result"
            )),
        }
    }
    out
}

/// Can this figure not exist for the device? Only class A has alias images, and the test itself may say that it cannot be made
/// (no test tone fits above an output rate of 352.8 kHz).
fn not_applicable(r: &Value, test: &str) -> bool {
    let class_b_or_c = r["metrics"]["device_class"]
        .as_str()
        .is_some_and(|c| c != "A");
    let said = r["not_run"][test]
        .as_str()
        .is_some_and(|w| !w.starts_with("failed"));
    test == "alias_tones" && (class_b_or_c || said)
}

/// Compare every figure of [`GATE_METRICS`] in two whole results. `scale` widens or narrows the repeatability; a figure named in
/// `accept` (its key, such as `alias_tones.worst_image_db`) may be missing, and a noise figure may be silent.
pub fn compare(old: &Value, new: &Value, scale: f64, accept: &[String]) -> Result<Vec<Value>> {
    if !(scale.is_finite() && scale > 0.0) {
        return Err(Error::Invalid(format!(
            "the scale has to be a number above 0, not {scale}"
        )));
    }
    let key = |path: &[&str]| path.join(".");
    if let Some(k) = accept
        .iter()
        .find(|k| !GATE_METRICS.iter().any(|m| key(m.1) == **k))
    {
        let all: Vec<String> = GATE_METRICS.iter().map(|m| key(m.1)).collect();
        return Err(Error::Invalid(format!(
            "there is no figure {k:?}; the figures are {}",
            all.join(", ")
        )));
    }
    Ok(GATE_METRICS
        .iter()
        .map(|&(label, path, better, rep)| {
            let a = get_f64(&old["metrics"], path);
            let b = get_f64(&new["metrics"], path);
            let tol = rep * scale;
            let absent = |verdict| {
                if not_applicable(old, path[0]) && not_applicable(new, path[0]) {
                    (None, "not applicable")
                } else if accept.contains(&key(path)) {
                    (None, "accepted")
                } else {
                    (None, verdict)
                }
            };
            let (change, verdict) = match (a, b) {
                (None, None) => absent("not measured"),
                (None, Some(_)) => absent("new"),
                (Some(_), None) => absent("missing"),
                (Some(x), Some(y)) if is_noise(path) && y < x && y == f64::NEG_INFINITY => {
                    absent("silent")
                }
                (Some(x), Some(y)) => {
                    let gain = match better {
                        _ if x == y => 0.0, // also when both are silent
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
                    (Some(if x == y { 0.0 } else { y - x }), v)
                }
            };
            json!({
                "label": label,
                "key": key(path),
                "old": a.map(db_value),
                "new": b.map(db_value),
                "change": change,
                "repeatability": tol,
                "verdict": verdict,
            })
        })
        .collect())
}

/// Pass: at least one figure was compared, none is worse, and none is missing without a reason.
pub fn passed(rows: &[Value]) -> bool {
    let is = |r: &Value, v: &[&str]| r["verdict"].as_str().is_some_and(|x| v.contains(&x));
    rows.iter().any(|r| is(r, &["better", "same"]))
        && rows
            .iter()
            .all(|r| is(r, &["better", "same", "accepted", "not applicable"]))
}

pub fn format_table(rows: &[Value], old_name: &str, new_name: &str) -> String {
    let fmt = |v: &Value| db_of(v).map_or("-".to_string(), |x| format!("{x:.3}"));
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
        "PASS: no figure is worse beyond repeatability, and none is missing without a reason".into()
    } else {
        "FAIL: a figure is worse beyond repeatability, silent in the new result only, or not measured on both sides".into()
    });
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A converter with exact silence at its output can be compared, with itself and with a noisy one.
    #[test]
    fn exact_silence_is_compared() {
        let result = |noise: Value| json!({"metrics": {"noise": {"unweighted_dbfs": noise}}});
        let (silent, noisy) = (result(json!("-inf")), result(json!(-140.0)));
        let old_form = result(json!(-2997.1));
        let judged = |old: &Value, new: &Value, accept: &[String]| {
            let rows = compare(old, new, 1.0, accept).unwrap();
            let text = format_table(&rows, "old", "new");
            let row = rows.iter().find(|r| r["key"] == "noise.unweighted_dbfs");
            assert!(text.contains("-inf"), "{text}");
            row.unwrap()["verdict"].clone()
        };
        let verdict = |old: &Value, new: &Value| judged(old, new, &[]);
        assert_eq!(verdict(&silent, &silent), "same");
        assert_eq!(verdict(&silent, &noisy), "worse");
        // a converter that mutes its output is not a quieter one
        assert_eq!(verdict(&noisy, &silent), "silent");
        assert_eq!(verdict(&noisy, &old_form), "silent");
        assert_eq!(verdict(&old_form, &silent), "same");
        assert_eq!(verdict(&silent, &old_form), "same");
        let accept = ["noise.unweighted_dbfs".to_string()];
        assert_eq!(judged(&noisy, &silent, &accept), "accepted");
        assert_eq!(judged(&silent, &noisy, &accept), "worse");
    }

    /// One silent noise figure fails the gate beside figures that are the same, until it is accepted.
    #[test]
    fn a_silent_noise_fails_unless_accepted() {
        let row = |verdict: &str| json!({"verdict": verdict});
        assert!(!passed(&[row("same"), row("silent")]));
        assert!(passed(&[row("same"), row("accepted")]));
    }
}

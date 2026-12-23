//! `analyse_file` on a small DSD64 file against what the Python 0.1.4 reports for the same file.
use dsd_measure::control::NoControl;
use dsd_measure::fileanalysis::analyse_file;
use serde_json::Value;
use std::path::Path;

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn matches_python() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let want: Value =
        serde_json::from_slice(&std::fs::read(dir.join("file.json")).unwrap()).unwrap();
    let want = &want["result"];
    let got = analyse_file(&dir.join("file.dsf"), &NoControl, true, Some("t")).unwrap();
    assert_eq!(got["sha256"], want["sha256"]);
    assert_eq!(got["file"], want["file"]);
    // levels and DR are rounded to 0.01 dB in the report; allow one unit in the last printed digit
    let mut worst: f64 = 0.0;
    for k in [
        "peak_dbfs",
        "rms_dbfs",
        "peak_db_sacd",
        "rms_db_sacd",
        "crest_db",
    ] {
        let d = (num(&got["levels"][0][k]) - num(&want["levels"][0][k])).abs();
        println!(
            "level {k}: {} vs {} (diff {d:.3e})",
            got["levels"][0][k], want["levels"][0][k]
        );
        worst = worst.max(d);
    }
    assert!(worst <= 0.0100001, "levels differ by {worst}");
    println!(
        "DR {} (rust) vs {} (python); dr_db {} vs {}",
        got["dr"]["dr"], want["dr"]["dr"], got["dr"]["dr_db"], want["dr"]["dr_db"]
    );
    assert_eq!(
        got["dr"]["dr"], want["dr"]["dr"],
        "the reported DR must be the same"
    );
    assert!((num(&got["dr"]["dr_db"]) - num(&want["dr"]["dr_db"])).abs() <= 0.0100001);
    assert_eq!(got["dr"]["blocks"], want["dr"]["blocks"]);
    for (g, w) in got["bands"]
        .as_array()
        .unwrap()
        .iter()
        .zip(want["bands"].as_array().unwrap())
    {
        let d = (num(&g["db"][0]) - num(&w["db"][0])).abs();
        println!(
            "band {}: {} vs {} (diff {d:.3})",
            g["band"], g["db"][0], w["db"][0]
        );
        assert!(d <= 0.0100001, "band {} differs by {d}", g["band"]);
    }
    let (gf, wf) = (
        got["spectrum"]["f"].as_array().unwrap(),
        want["spectrum"]["f"].as_array().unwrap(),
    );
    assert_eq!(gf, wf, "thinned frequency grid");
    let (g, w) = (
        got["spectrum"]["db"][0].as_array().unwrap(),
        want["spectrum"]["db"][0].as_array().unwrap(),
    );
    let mut diffs: Vec<(f64, f64, f64, f64)> = g
        .iter()
        .zip(w)
        .zip(gf)
        .map(|((a, b), f)| ((num(a) - num(b)).abs(), num(f), num(a), num(b)))
        .collect();
    diffs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    println!(
        "{} of {} points; top differences (diff, Hz, rust dB, python dB): {:?}",
        diffs.iter().filter(|d| d.0 > 0.01).count(),
        diffs.len(),
        &diffs[..5]
    );
    // Python runs this FFT in float32 (noise floor near -140 dB re a 0 dB SACD sine); the f64 Rust
    // result is the more exact one there. Above -150 dB the two must agree to the printed 0.01 dB.
    let above: Vec<&(f64, f64, f64, f64)> = diffs.iter().filter(|d| d.3 > -120.0).collect();
    let worst = above.iter().map(|d| d.0).fold(0.0, f64::max);
    println!(
        "{} points above -120 dB, worst diff there {worst:.4} dB",
        above.len()
    );
    assert!(
        worst <= 0.01 + 1e-9,
        "spectrum differs by {worst} dB above -120 dB"
    );
}

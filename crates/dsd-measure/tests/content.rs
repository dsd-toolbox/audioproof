//! `content::analyse` against Python's `content.analyse`.
use dsd_measure::content::analyse;
use dsd_measure::control::NoControl;
use serde_json::Value;
use std::path::Path;

#[test]
fn wav_tracks_match_python() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let want: Value =
        serde_json::from_slice(&std::fs::read(dir.join("content.json")).unwrap()).unwrap();
    for (name, file) in [
        ("st32", "content_st32.wav"),
        ("mono48", "content_mono48.wav"),
    ] {
        let got = analyse(&dir.join(file), &NoControl).unwrap();
        let w = &want[name];
        for (k, v) in w.as_object().unwrap() {
            // every figure is rounded to 0.01 in the report: allow one unit of the last digit
            match (&got[k], v) {
                (Value::Number(a), Value::Number(b))
                    if k != "rate_hz" && k != "channels" && k != "clipped_runs" && k != "dr" =>
                {
                    let d = (a.as_f64().unwrap() - b.as_f64().unwrap()).abs();
                    println!("{name} {k}: {a} vs {b}");
                    assert!(d <= 0.0100001, "{name} {k}: {a} vs {b}");
                }
                (Value::Array(a), Value::Array(b)) => {
                    for (x, y) in a.iter().zip(b) {
                        assert!(
                            (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 0.0100001,
                            "{name} {k}"
                        );
                    }
                }
                _ => assert_eq!(&got[k], v, "{name} {k}"),
            }
        }
    }
}

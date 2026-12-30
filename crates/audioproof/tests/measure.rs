//! `measure_device` (class B, the built-in modulator as the device, DSD64, the `tiny` profile) against two Python realisations.
mod common;
use audioproof::control::NoControl;
use audioproof::device::ReferenceDevice;
use audioproof::measure::measure_device;
use common::*;
use serde_json::Value;

#[test]
fn class_b_measurement_matches_python() {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/measure.json");
    let want: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let dev = ReferenceDevice::new(2822400);
    let mut got = measure_device(&dev, "tiny", 44100, None, &NoControl).unwrap();
    // newer than the stored results; tests/analyse.rs holds it against the calculated density
    got["metrics"]["ultrasonic"]
        .as_object_mut()
        .unwrap()
        .remove("density_narrow_dbfs_hz")
        .unwrap();
    println!("not_run {:?} errors {:?}", got["not_run"], got["errors"]);
    assert_eq!(
        got["errors"].as_array().unwrap().len(),
        0,
        "{}",
        got["not_run"]
    );
    wide_thd_below_its_bound(&got["metrics"]);
    let not_compared = |m: &mut Value| {
        // Python's is 8 to 13 dB too good (its test tones cancelled in pairs); src/floor.rs holds ours against the filters' taps
        m["reference_floor"]["decoder_alone"]
            .as_object_mut()
            .unwrap()
            .remove("alias_rejection_db")
            .unwrap();
        for f in ["5000", "10000", "15000"] {
            m["thd_wide_vs_frequency"]
                .as_object_mut()
                .unwrap()
                .remove(f);
        }
    };
    not_compared(&mut got["metrics"]);
    // new since the figures refer to the level of the input: the built-in modulator changes the level by nothing
    let level = got["metrics"]
        .as_object_mut()
        .unwrap()
        .remove("level")
        .unwrap();
    assert!(
        level["measured_db"].as_f64().unwrap().abs() < 1e-4,
        "{level}"
    );
    // the check between the channels, also newer; src/stereo.rs holds it against known faults
    let channels = got["metrics"]
        .as_object_mut()
        .unwrap()
        .remove("channels")
        .unwrap();
    assert_eq!(channels["faults"], serde_json::json!([]), "{channels}");
    got["metrics"]["analysis_version"] = want["v0"]["metrics"]["analysis_version"].clone();
    let vs: Vec<Value> = ["v0", "v1"]
        .iter()
        .map(|k| {
            let mut m = want[k]["metrics"].clone();
            not_compared(&mut m);
            m
        })
        .collect();
    // newer, and not for the built-in modulator
    let not_run = got["not_run"].as_object_mut().unwrap();
    assert!(not_run.remove("stress").is_some());
    assert_eq!(got["not_run"], want["v0"]["not_run"]);
    // the noise realisation differs between runs: the figures must lie in the spread of two Python runs widened a good deal
    // dB figures: 6 dB at least (figures read from a few noise bins: IMD moved 1.2 dB, crosstalk 0.8 dB between two Python runs, and Rust sits 4 dB away on crosstalk); everything
    // else: 25 % of its value. The stages themselves are checked against identical inputs to 1e-9 in `analyse`, `content` and `floor`.
    in_envelope_min("metrics", &got["metrics"], &vs, 4.0, 1e-9, &|k, mean| {
        if k.contains("_db") || k.contains("dbfs") {
            6.0
        } else {
            0.25 * mean.abs() + 0.01
        }
    });
}

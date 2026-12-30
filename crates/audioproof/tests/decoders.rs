//! The null test on a DSD file, converters that take or write DSD, and the signals command. `cp {input} {output}` is the
//! perfect DSD-to-DSD converter, so what comes out is known.
#![cfg(unix)]

use audioproof::control::NoControl;
use audioproof::decode::StopBand;
use audioproof::decoders::{null_file, write_signals, Decoder};
use audioproof::device::{CliDevice, DeviceClass, ReferenceDevice};
use audioproof::measure::measure_device;
use audioproof::modcheck::{self, ModcheckOptions};
use audioproof::nulltest::NullOptions;
use serde_json::Value;
use std::path::{Path, PathBuf};

fn multitone(dir: &Path) -> PathBuf {
    let only = ["multitone".to_string()];
    let r = write_signals(dir, DeviceClass::A, "quick", 88200, Some(&only), &NoControl).unwrap();
    let names: Vec<&str> = r["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["file"].as_str().unwrap())
        .collect();
    // the level of the converter is measured first, whatever test is asked for
    assert_eq!(names, ["level_2822400_88200.dsf", "multitone.dsf"], "{r}");
    dir.join("multitone.dsf")
}

fn pair(source: &Path, a: &str, b: &str) -> Value {
    let d = [Decoder::parse(a).unwrap(), Decoder::parse(b).unwrap()];
    null_file(source, &d, &NullOptions::default(), &NoControl).unwrap()
}

#[test]
fn decoders_are_compared_on_one_dsd_file() {
    let tmp = tempfile::tempdir().unwrap();
    let src = multitone(tmp.path());

    let same = pair(&src, "reference@88200", "reference@88200");
    assert_eq!(same["pairs"][0]["verdict"]["tier"], "identical", "{same}");
    assert_eq!(same["devices"][0]["rate"], 88200);
    assert_eq!(same["versions"]["reference_chain"], 3);

    // a converter that writes DSD: a copy is no difference
    let copy = pair(&src, "reference@352800", "copy=dsd:cp {input} {output}");
    assert_eq!(copy["pairs"][0]["verdict"]["tier"], "identical", "{copy}");
    assert_eq!(copy["pairs"][0]["b"], "copy");

    assert!(src.is_file(), "the user's file is gone");

    // a converter that takes PCM and writes DSD: this program's own modulator, once as it is and once 1 dB down
    let me = env!("CARGO_BIN_EXE_audioproof");
    let modulate = format!("pcm88200:dsd:{me} modulate {{input}} {{output}} 11289600");
    let r = pair(&src, "reference@352800", &format!("own={modulate}"));
    let depth = r["pairs"][0]["verdict"]["depth_db"].as_f64().unwrap();
    println!("the reference chain once more through DSD256: {depth:.1} dB");
    assert!(depth > 100.0 && depth < 200.0, "{depth}");
    let ch = &r["pairs"][0]["result"]["channels"][0];
    assert!(ch["gain_db"].as_f64().unwrap().abs() < 0.01, "{ch}");
    assert_eq!(ch["polarity_inverted"], false);
}

#[test]
fn a_known_fault_has_the_depth_it_should() {
    // twenty tones, and the same with one more tone 80 dB below their sum
    use audioproof::nulltest::{compare, ArrayTrack};
    use std::f64::consts::PI;
    let fs = 88200.0;
    let sine = |f: f64, a: f64, i: usize| a * (2.0 * PI * f * i as f64 / fs + f).sin();
    let y: Vec<f64> = (0..6 * 88200)
        .map(|i| (0..20).map(|k| sine(97.3 * 1.29f64.powi(k), 0.02, i)).sum())
        .collect();
    let a = 0.02 * 20f64.sqrt() * 1e-4;
    let z: Vec<f64> = y
        .iter()
        .enumerate()
        .map(|(i, v)| v + sine(3456.7, a, i))
        .collect();
    let track = |d: Vec<f64>| ArrayTrack {
        data: vec![d],
        rate: 88200,
    };
    let r = compare(&track(y), &track(z), &NullOptions::default(), None).unwrap();
    let depth = r["verdict"]["depth_db"].as_f64().unwrap();
    assert!((depth - 80.0).abs() < 0.1, "{depth}");
}

#[test]
fn wrong_decoders_are_refused() {
    for bad in [
        "nothing",
        "reference@fast",
        "x=mytool {input}",
        "x={input} {output} 'open",
    ] {
        assert!(Decoder::parse(bad).is_err(), "{bad}");
    }
    let tmp = tempfile::tempdir().unwrap();
    let src = multitone(tmp.path());
    let d = [
        Decoder::parse("reference").unwrap(),
        Decoder::parse("lazy=true {input} {output}").unwrap(),
    ];
    let e = null_file(&src, &d, &NullOptions::default(), &NoControl).unwrap_err();
    assert!(e.to_string().contains("wrote no file"), "{e}");
}

/// A class B device that is given DSD64: the copy has to measure like the reference modulator itself.
#[test]
fn a_dsd_converter_is_measured_like_a_modulator() {
    let only = ["levels".to_string(), "noise".to_string()];
    let run = |dev: &dyn audioproof::device::Device| {
        let r = measure_device(dev, "tiny", 88200, Some(&only), &NoControl).unwrap();
        assert!(
            r["errors"].as_array().unwrap().is_empty(),
            "{}",
            r["not_run"]
        );
        r["metrics"].clone()
    };
    let copy = run(&CliDevice {
        name: "copy".into(),
        command: "cp {input} {output}".into(),
        dsd_rate: 2_822_400,
        gain_db: 0.0,
        source_dsd: Some(2_822_400),
        rates: vec![],
    });
    let own = run(&ReferenceDevice::new(2_822_400));
    let near = |what: &str, a: &Value, b: &Value, tol: f64| {
        let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
        assert!((a - b).abs() < tol, "{what}: {a} against {b}");
    };
    let sinad = |m: &Value| m["tone_0dbsacd"]["sinad_db"].clone();
    near("SINAD", &sinad(&copy), &sinad(&own), 1.5);
    near("gain", &copy["gain_error_db"], &own["gain_error_db"], 0.001);
}

/// modcheck with a DSD source, on the copy: what the device reads is what the source reads, and the source is as quiet as the
/// reference modulator is at its rate.
#[test]
fn modcheck_takes_a_dsd64_source() {
    modcheck_takes_a_source("dsd64", 2_822_400, -144.0);
}

#[test]
fn modcheck_takes_a_dsd128_source() {
    modcheck_takes_a_source("dsd128", 5_644_800, -173.0);
}

#[test]
fn modcheck_takes_a_dsd256_source() {
    modcheck_takes_a_source("dsd256", 11_289_600, -175.0);
}

fn modcheck_takes_a_source(name: &str, rate: u32, thdn_db: f64) {
    let r = modcheck::run(
        &ModcheckOptions {
            command: Some("cp {input} {output}".into()),
            source_dsd: Some(rate),
            rates: vec![rate],
            form: "gate".into(),
            in_rate: 88200,
            out_dir: None,
            gain_db: 0.0,
            at_loop: false,
            input_format: None,
            stimuli: None,
            floor: true,
            noise_modulation: false,
            stop_band: StopBand::Db160,
        },
        &NoControl,
    )
    .unwrap();
    assert_eq!(r["source"], name);
    let rate = &r["rates"][0];
    assert!(
        rate["errors"].as_array().unwrap().is_empty(),
        "{}",
        rate["errors"]
    );
    let (src, dev) = (
        r["source_figures"].as_object().unwrap(),
        rate["figures"].as_object().unwrap(),
    );
    for (k, v) in src {
        assert_eq!(Some(v), dev.get(k), "{k}");
    }
    assert!(src.len() > 10);
    let own = src["thdn_0_db"].as_f64().unwrap();
    println!("{name}: {own:.1} dB THD+N at 0 dB SACD");
    assert!(own < thdn_db, "{own}");
    // the response is judged over the source's own, and the file is clean again after the burst
    assert_eq!(dev["ripple_db"].as_f64().unwrap(), 0.0);
    assert_eq!(dev["overload_recovered"], true);
    assert!(rate["tables"]["burst_saturated"] == true);
    // the source is the floor of a copy
    let rows = rate["verdict"].as_array().unwrap();
    let row = rows.iter().find(|r| r["key"] == "thdn_0_db").unwrap();
    assert_eq!(row["test_signal_db"], row["value"]);
    assert_eq!(row["at_floor"], true);
}

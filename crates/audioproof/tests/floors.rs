//! The floors beside the figures: the reference chain and the test file, and the mark on a figure that is close to one of them.
#![cfg(feature = "cli")]
use audioproof::control::NoControl;
use audioproof::converter::{Converter, Program};
use audioproof::device::CliDevice;
use audioproof::floor::{encode_decode_h, median, slice, NFFT, REF_FS};
use audioproof::levels::ref_dbfs;
use audioproof::modcheck::{self, ModcheckOptions};
use audioproof::signals::{coherent_freq, sine};
use audioproof::wav::Subtype;
use audioproof::{analyse, floors, repeat, stereo};
use serde_json::Value;

/// The built-in modulator as a command.
fn modulator() -> String {
    let program = env!("CARGO_BIN_EXE_audioproof");
    // single quotes: backslashes of Windows stay as they are
    format!("'{program}' modulate {{input}} {{output}} {{rate}}")
}

/// The built-in modulator, given as a command, reads its own floor in every figure that has one.
#[test]
fn modcheck_marks_the_reference_modulator_at_its_own_floor() {
    let r = modcheck::run(
        &ModcheckOptions {
            command: Some(modulator()),
            source_dsd64: false,
            rates: vec![2_822_400],
            form: "gate".into(),
            in_rate: 88_200,
            out_dir: None,
            gain_db: 0.0,
            at_loop: false,
            stimuli: None,
            floor: true,
        },
        &NoControl,
    )
    .unwrap();
    let table = modcheck::table(&r);
    println!("{table}");
    let mut seen = 0;
    for row in r["rates"][0]["verdict"].as_array().unwrap() {
        let (Some(v), Some(f)) = (row["value"].as_f64(), row["reference_db"].as_f64()) else {
            continue;
        };
        assert!((v - f).abs() < 0.1, "{row}");
        assert_eq!(row["at_floor"], true, "{row}");
        seen += 1;
    }
    assert!(seen >= 14, "{seen} figures with a floor");
    assert!(table.contains("| Test file | DSD64 (reference row) | Floor at DSD64 |"));
    assert!(table.contains("\\* Within 6 dB"));
}

/// 16-bit files bound a modulator at DSD128 far above the reference chain: the mark comes from the file.
#[test]
fn a_figure_that_is_the_test_file_is_marked() {
    let device = CliDevice {
        name: "modulator".into(),
        command: modulator(),
        dsd_rate: 5_644_800,
        gain_db: 0.0,
        source_dsd: None,
        rates: vec![],
    };
    let dev = Converter::new(Program::B(device)).with_format(Subtype::Pcm16);
    let only = ["levels".to_string()];
    let ctl = &NoControl;
    let mut r = stereo::measure(&dev, "tiny", 88_200, Some(&only), 1, 1, 1, ctl).unwrap();
    assert!(repeat::table(&r["metrics"]).is_none());
    floors::add(&mut r, &dev, 88_200, ctl).unwrap();
    println!("{}", repeat::table(&r["metrics"]).unwrap());
    let figures = &r["metrics"]["floors"]["figures"];
    for key in ["tone_0dbsacd.sinad_db", "tone_peak.sinad_db"] {
        let f = &figures[key];
        let db = |k: &str| f[k].as_f64().unwrap();
        assert!((db("value_db") - db("test_signal_db")).abs() < 0.5, "{f}");
        assert!(db("reference_db") > db("value_db") + 40.0, "{f}");
        assert_eq!(f["at_floor"], true, "{f}");
    }
    assert_eq!(figures["gain_error_db"]["at_floor"], false);
    assert!(figures["gain_error_db"]["reference_db"].is_null());
    // this modulator leaves the level as it is
    for (key, level) in [
        ("tone_0dbsacd.sinad_db", 0.0),
        ("tone_peak.sinad_db", 3.098),
    ] {
        let at = figures[key]["loop_input_db_sacd"].as_f64().unwrap();
        assert!((at - level).abs() < 0.01, "{key}: {at}");
    }
    assert!(repeat::table(&r["metrics"]).unwrap().contains("loop input"));
}

/// The floor is one draw of a chaotic loop. Eight inputs that differ in the last digits give it within 0.5 dB.
#[test]
fn the_floor_is_the_same_within_half_a_db() {
    let f0 = coherent_freq(1000.0, f64::from(REF_FS), NFFT);
    let x = sine(f0, ref_dbfs(), 88_200.0, 194_040, 0.0);
    for rate in [2_822_400, 5_644_800] {
        let mut all: Vec<f64> = (0..8)
            .map(|k| {
                let scale = 1.0 + f64::from(k) * 1e-12;
                let ctl = &NoControl;
                let (y, _) =
                    encode_decode_h(&x, 88_200, rate, None, scale, REF_FS, 20_000.0, ctl).unwrap();
                let y = slice(&y, -(NFFT as isize) - 3000, -3000);
                let fs = f64::from(REF_FS);
                let m = analyse::tone_metrics(y, fs, f0, NFFT, (20.0, 20_000.0), 9, None);
                m["thdn_db"].as_f64().unwrap()
            })
            .collect();
        let middle = median(&mut all);
        println!("{rate}: {middle:.2}, {:.2} to {:.2}", all[0], all[7]);
        assert!(all[7] - middle <= 0.5 && middle - all[0] <= 0.5, "{all:?}");
    }
}

/// `measure` prints the floors for a single run too, and the result has them.
#[test]
fn measure_shows_the_floors() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("r.json");
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .args(["measure", "--device", "reference", "--class", "A"])
        .args(["--profile", "tiny", "--only", "levels", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stderr);
    println!("{text}");
    assert!(o.status.success());
    assert!(text.contains("reference chain") && text.contains("at the floor"));
    let r: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let f = &r["metrics"]["floors"]["figures"]["tone_0dbsacd.sinad_db"];
    // the less good end of the range in docs/accuracy.md
    assert_eq!(f["reference_db"], 144.6);
    assert_eq!(f["at_floor"], true);
    assert!(f["test_signal_db"].is_null());
    // a decoder has no loop
    assert!(f["loop_input_db_sacd"].is_null() && !text.contains("oop input"));
}

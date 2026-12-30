//! The floors beside the figures: the reference chain and the test file, and the mark on a figure that is close to one of them.
#![cfg(feature = "cli")]
use audioproof::control::NoControl;
use audioproof::converter::{Converter, Program};
use audioproof::decode::StopBand;
use audioproof::device::CliDevice;
use audioproof::floor::{encode_decode_h, median, slice, NFFT, REF_FS};
use audioproof::levels::{peak_dbfs, ref_dbfs};
use audioproof::modcheck::{self, ModcheckOptions};
use audioproof::pcm::PcmStream;
use audioproof::signals::{coherent_freq, sine};
use audioproof::wav::{write_wav, Subtype};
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
            source_dsd: None,
            rates: vec![2_822_400],
            form: "gate".into(),
            in_rate: 88_200,
            out_dir: None,
            gain_db: 0.0,
            at_loop: false,
            input_format: None,
            stimuli: None,
            floor: true,
            noise_modulation: true,
            stop_band: StopBand::Db160,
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
    // the same in the table of the noise against the level
    let noise = &r["rates"][0]["noise_modulation"];
    let rows = noise["levels"].as_array().unwrap();
    assert_eq!((rows.len(), &noise["runs"]), (7, &Value::from(8)));
    assert_eq!(rows[0]["level_db_sacd"], "-inf");
    assert!(rows[0]["loop_input_db_sacd"].is_null());
    for (k, row) in rows.iter().enumerate() {
        let of = |key: &str| row[key].as_f64().unwrap();
        assert!(
            (of("noise_dbfs") - of("reference_dbfs")).abs() < 0.1,
            "{row}"
        );
        assert!(of("lowest_dbfs") <= of("noise_dbfs") && of("noise_dbfs") <= of("highest_dbfs"));
        assert_eq!(row["at_floor"], true, "{row}");
        if k > 0 {
            let level = 20.0 * k as f64 - 120.0;
            assert_eq!(of("level_db_sacd"), level);
            assert!((of("loop_input_db_sacd") - level).abs() < 0.01, "{row}");
            // the rounding of the 32-bit file: 2^-62 / 12 up to 44.1 kHz
            assert!((of("test_signal_dbfs") + 197.9).abs() < 0.5, "{row}");
        }
    }
    assert!(table.contains("DSD64: noise 20 Hz-20 kHz in dBFS beside a 1 kHz tone, 8 runs"));
    assert!(table.contains("From -100 to 0 dB SACD the noise changes by"));
    assert!(table.contains("| Test file | DSD64 (reference row) | Floor at DSD64 |"));
    assert!(table.contains("\\* Within 6 dB"));
}

/// A converter without a usable output: the table of the noise is a fault like any other signal that could not be measured.
#[cfg(unix)]
#[test]
fn a_noise_table_that_cannot_be_measured_is_an_error() {
    let r = modcheck::run(
        &ModcheckOptions {
            command: Some("cp {input} {output}".into()),
            source_dsd: None,
            rates: vec![2_822_400],
            form: "gate".into(),
            in_rate: 88_200,
            out_dir: None,
            gain_db: 0.0,
            at_loop: false,
            input_format: None,
            stimuli: None,
            floor: true,
            noise_modulation: true,
            stop_band: StopBand::Db160,
        },
        &NoControl,
    )
    .unwrap();
    let rate = &r["rates"][0];
    let errors = rate["errors"].as_array().unwrap();
    let ours = errors
        .iter()
        .filter(|e| e.as_str().unwrap().starts_with("noise at silence"));
    assert_eq!(ours.count(), 1, "{errors:?}");
    let levels = &rate["noise_modulation"]["levels"];
    assert_eq!(levels, &serde_json::json!([]));
    assert_eq!(rate["limits_met"], false);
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

/// Known answer of the test files themselves, written and read back: a stage that changes nothing. A 32-bit file has the noise of its
/// rounding, a step^2 / 12 up to half the rate. A 64-bit float file gives back every bit, so what is left is the calculated sine: the
/// rounding of its phase, which grows with the frequency.
#[test]
fn a_float_file_does_not_bound_the_figures() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    let (rate, n) = (88_200, 1 << 16);
    let fs = f64::from(rate);
    for (hz, level, least) in [
        (1000.0, ref_dbfs(), 250.0),
        (1000.0, peak_dbfs(), 250.0),
        (15_000.0, -12.0412, 230.0),
    ] {
        let f0 = coherent_freq(hz, fs, n);
        let x = sine(f0, level, fs, n, 0.0);
        let read = |format: Subtype| -> f64 {
            write_wav(&path, std::slice::from_ref(&x), rate, format).unwrap();
            let (y, _) = PcmStream::open(&path).unwrap().read_all().unwrap();
            assert!(format != Subtype::Float64 || y[0] == x);
            let m = analyse::tone_metrics(&y[0], fs, f0, n, (20.0, 20_000.0), 9, None);
            m["sinad_db"].as_f64().unwrap()
        };
        let (whole, float) = (read(Subtype::Pcm32), read(Subtype::Float64));
        println!("{hz} Hz at {level:.2} dBFS: 32 bits {whole:.2}, 64-bit float {float:.2}");
        let noise = 2f64.powi(-62) / 12.0 * (20_000.0 - 20.0) / (fs / 2.0);
        let want = level - 10.0 * (2.0 * noise).log10();
        assert!((whole - want).abs() < 0.3, "{whole} {want}");
        assert!(float >= least, "{float}");
    }
}

/// `--input-format float64` reaches the converter: the files are 64-bit float, the result says so, and they are no floor any more.
#[test]
fn modcheck_and_measure_give_float_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
    let json =
        |file: String| -> Value { serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap() };
    let start = |args: &[&str]| {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(args)
            .args(["--input-format", "float64"])
            .output()
            .unwrap();
        println!(
            "{}",
            String::from_utf8_lossy(&[o.stdout, o.stderr].concat())
        );
        o.status.code()
    };
    let (stimuli, out) = (path("stimuli"), path("out"));
    let mut args = vec!["modcheck", "--rates", "64", "--no-floor"];
    let command = modulator();
    args.extend(["--command", &command, "--stimuli", &stimuli, "-o", &out]);
    // status 1: no rate that is judged
    assert_eq!(start(&args), Some(1));
    let wav = std::fs::read(path("stimuli/tone_0-88200.wav")).unwrap();
    assert_eq!((wav[20], wav[34]), (3, 64), "floating point, 64 bits");
    let r = json(path("out/modcheck.json"));
    assert_eq!(r["input_format"], "float64");
    assert_eq!(r["rates"][0]["errors"], serde_json::json!([]));

    let (command, out) = (modulator(), path("measure.json"));
    let mut args = vec!["measure", "--class", "B", "--profile", "tiny"];
    args.extend(["--only", "levels", "--device", &command, "--out", &out]);
    assert_eq!(start(&args), Some(0));
    let r = json(out.clone());
    assert_eq!(r["run"]["input_format"], "float64");
    let f = &r["metrics"]["floors"]["figures"]["tone_0dbsacd.sinad_db"];
    assert!(f["test_signal_db"].as_f64().unwrap() >= 250.0, "{f}");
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

/// `--stop-band 220` reaches every decoding: the built-in modulator at DSD256 and its floor read more than 10 dB lower than the known
/// figure with 160 dB, which is -178, and the report names the decoder.
#[test]
fn modcheck_reads_with_the_stop_band_asked_for() {
    let r = modcheck::run(
        &ModcheckOptions {
            command: Some(modulator()),
            source_dsd: None,
            rates: vec![11_289_600],
            form: "gate".into(),
            in_rate: 88_200,
            out_dir: None,
            gain_db: 0.0,
            at_loop: false,
            input_format: Some(Subtype::Float64),
            stimuli: None,
            floor: true,
            noise_modulation: false,
            stop_band: StopBand::Db220,
        },
        &NoControl,
    )
    .unwrap();
    let table = modcheck::table(&r);
    println!("{table}");
    assert_eq!(r["decoder_stop_band_db"], 220);
    assert!(table.contains("a stop band of 220 dB"));
    let rows = r["rates"][0]["verdict"].as_array().unwrap();
    let row = rows.iter().find(|v| v["key"] == "thdn_0_db").unwrap();
    for k in ["value", "reference_db"] {
        assert!(row[k].as_f64().unwrap() < -188.0, "{row}");
    }
}

/// The same in `measure`, whose floor is calculated anew: the recorded range is that of 160 dB. The result says which decoder it was,
/// and `gate` refuses to compare it with one of 160 dB.
#[test]
fn measure_reads_with_the_stop_band_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let measure = |more: &[&str]| -> (Value, String) {
        let out = dir.path().join("r.json");
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(["measure", "--device", "reference", "--class", "B"])
            .args(["--rate", "11289600", "--profile", "tiny"])
            .args(["--only", "levels"])
            .args(more)
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&o.stderr).into_owned();
        println!("{text}");
        assert!(o.status.success());
        let r = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        (r, text)
    };
    let sinad = |r: &Value, key: &str| {
        let f = &r["metrics"]["floors"]["figures"]["tone_0dbsacd.sinad_db"];
        f[key].as_f64().unwrap()
    };
    let (usual, text) = measure(&[]);
    assert!(text.contains("a stop band of 160 dB"));
    assert_eq!(usual["run"]["decoder_stop_band_db"], 160);
    // the less good end of the range in docs/accuracy.md
    assert_eq!(sinad(&usual, "reference_db"), 173.61);
    let (deep, text) = measure(&["--stop-band", "220"]);
    assert!(text.contains("a stop band of 220 dB"));
    assert_eq!(deep["run"]["decoder_stop_band_db"], 220);
    for key in ["value_db", "reference_db"] {
        assert!(sinad(&deep, key) > 188.0, "{key}: {}", sinad(&deep, key));
    }
    let why = audioproof::gate::check_same_conditions(&usual, &deep);
    assert!(why.iter().any(|w| w.contains("stop band")), "{why:?}");
    assert!(audioproof::gate::check_same_conditions(&usual, &usual).is_empty());
}

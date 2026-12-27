//! Tests for step 2: outformat, gate, nulltest, modcheck, class A/C devices, finish_result,
//! rate_table, and plot data arrays.

use audioproof::control::{Control, NoControl};
use audioproof::device::{
    CliDevice, Device, DeviceClass, DsdOut, ReferenceDevice, Work, PEAK_LIMIT,
};
use audioproof::error::{Error, Result};
use audioproof::gate;
use audioproof::levels::{db_of, db_to_amp, peak_dbfs, ref_dbfs};
use audioproof::measure::{finish_result, measure_device, measure_device_jobs};
use audioproof::modcheck;
use audioproof::nulltest::{self, ArrayTrack, NullLimits, NullOptions};
use audioproof::outformat::{self, AudioFormat};
use audioproof::signals;
use audioproof::wav::{write_wav, Subtype};
use serde_json::{json, Map, Value};
use std::sync::Mutex;

#[test]
fn outformat_sinad_bounds_and_wav() {
    let f16 = AudioFormat {
        container: "wav".into(),
        kind: "int".into(),
        bits: 16,
        rate: 44100,
        channels: 2,
    };
    assert!(f16.limits_result());
    let s16 = outformat::quantisation_sinad_db(16, 44100, 20000.0, 0.0, false);
    assert!((s16 - 92.5).abs() < 0.2, "16-bit 44.1k SINAD {s16}");
    let s16d = outformat::quantisation_sinad_db(16, 44100, 20000.0, 0.0, true);
    assert!((s16 - s16d - outformat::TPDF_COST_DB).abs() < 1e-9);
    let f32 = AudioFormat {
        container: "wav".into(),
        kind: "float".into(),
        bits: 32,
        rate: 352800,
        channels: 2,
    };
    assert!(!f32.limits_result());
    assert!(outformat::warning(&f32, "ffmpeg").is_none());
    assert!(outformat::warning(&f16, "ffmpeg")
        .unwrap()
        .contains("pcm_f32le"));

    let p = std::env::temp_dir().join(format!("dsdm-outfmt-{}.wav", std::process::id()));
    write_wav(&p, &[vec![0.0; 128]], 48000, Subtype::Pcm24).unwrap();
    let got = outformat::wav_format(&p).unwrap();
    let _ = std::fs::remove_file(&p);
    assert_eq!(got.kind, "int");
    assert_eq!(got.bits, 24);
    assert_eq!(got.rate, 48000);
}

/// A whole result with every figure of the gate.
fn result_for_gate() -> Value {
    json!({
        "metrics": {
            "analysis_version": 4, "device_class": "A", "dsd_rate": 2822400,
            "tone_0dbsacd": {"sinad_db": 120.0, "thd_db": -130.0, "thdn_a_db": -122.0}, "tone_peak": {"sinad_db": 118.0},
            "dynamic_range": {"dr_a_db": 125.0}, "noise": {"a_weighted_dbfs": -140.0, "unweighted_dbfs": -138.0}, "gain_error_db": 0.0,
            "linearity": {"lowest_level_within_0p5_db": -120.0}, "alias_tones": {"worst_image_db": -110.0},
        },
        "run": {"profile": "gate", "in_rate": 88200, "source_dsd_rate": null, "output_rate": 88200, "tests": ["levels", "noise", "alias_tones"]},
        "not_run": {}, "errors": [],
    })
}

#[test]
fn gate_compares_metrics() {
    let old = result_for_gate();
    let mut ok = old.clone();
    ok["metrics"]["tone_0dbsacd"]["sinad_db"] = json!(120.2);
    assert!(gate::check_same_conditions(&old, &ok).is_empty());
    let rows = gate::compare(&old, &ok, 1.0, &[]).unwrap();
    assert!(
        gate::passed(&rows),
        "{}",
        gate::format_table(&rows, "old", "new")
    );
    let mut bad = ok.clone();
    bad["metrics"]["tone_0dbsacd"]["sinad_db"] = json!(115.0);
    let rows = gate::compare(&old, &bad, 1.0, &[]).unwrap();
    assert!(!gate::passed(&rows));
    assert!(gate::format_table(&rows, "old", "new").contains("worse"));
}

/// Nothing measured is never a pass: a figure missing in the old result, the new one or both fails, unless it is accepted by
/// name or cannot exist for the device.
#[test]
fn the_gate_does_not_pass_what_was_not_measured() {
    let full = result_for_gate();
    let mut gap = full.clone();
    gap["metrics"]["dynamic_range"]["dr_a_db"] = Value::Null;
    let pass = |o: &Value, n: &Value, accept: &[String]| {
        gate::passed(&gate::compare(o, n, 1.0, accept).unwrap())
    };
    for (o, n) in [(&full, &gap), (&gap, &full), (&gap, &gap)] {
        assert!(!pass(o, n, &[]));
        assert!(pass(o, n, &["dynamic_range.dr_a_db".into()]));
    }
    assert!(gate::compare(&full, &full, 1.0, &["dynamic_range".into()]).is_err());
    // no alias images: a modulator has none, and above 352.8 kHz the test cannot make them; not asked for is another matter
    let mut none = full.clone();
    none["metrics"]
        .as_object_mut()
        .unwrap()
        .remove("alias_tones");
    assert!(!pass(&none, &none, &[]));
    let mut failed = none.clone();
    failed["not_run"]["alias_tones"] = json!("failed: the converter ended with status 1");
    assert!(!pass(&failed, &failed, &[]));
    let mut cannot = none.clone();
    cannot["not_run"]["alias_tones"] = json!("output rate of 352.8 kHz or more");
    assert!(pass(&cannot, &cannot, &[]));
    assert!(!pass(&full, &cannot, &[]));
    none["metrics"]["device_class"] = json!("B");
    assert!(pass(&none, &none, &[]));
}

#[test]
fn the_gate_refuses_other_conditions_and_scales_that_turn_it_off() {
    let a = result_for_gate();
    for scale in [f64::NAN, 0.0, -1.0, f64::INFINITY] {
        assert!(gate::compare(&a, &a, scale, &[]).is_err(), "{scale}");
    }
    for (part, key, other) in [
        ("run", "output_rate", json!(176400)),
        ("run", "in_rate", json!(44100)),
        ("run", "source_dsd_rate", json!(2822400)),
        ("run", "profile", json!("quick")),
        ("run", "tests", json!(["levels"])),
        ("metrics", "dsd_rate", json!(5644800)),
    ] {
        let mut b = a.clone();
        b[part][key] = other;
        assert_eq!(gate::check_same_conditions(&a, &b).len(), 1, "{key}");
        b[part].as_object_mut().unwrap().remove(key);
        assert_eq!(
            gate::check_same_conditions(&a, &b).len(),
            1,
            "{key} not recorded"
        );
    }
    // the gate uses no figure of the stress test, and older results do not have it
    let mut b = a.clone();
    b["run"]["tests"] = json!(["levels", "noise", "alias_tones", "stress"]);
    assert!(gate::check_same_conditions(&a, &b).is_empty());
    let mut b = a.clone();
    b["errors"] = json!(["noise"]);
    assert_eq!(gate::check_same_conditions(&a, &b).len(), 1);
}

/// A class A device of which only the PCM side counts: what it gives back is made by `f` from the reference decoder's output at
/// 352.8 kHz.
struct Shaped {
    inner: ReferenceDevice,
    rate: u32,
    f: fn(Vec<f64>) -> Vec<f64>,
}

impl Device for Shaped {
    fn name(&self) -> &str {
        "shaped"
    }
    fn dsd_rate(&self) -> u32 {
        2_822_400
    }
    fn klass(&self) -> DeviceClass {
        DeviceClass::A
    }
    fn dsd_to_pcm(
        &self,
        d: &DsdOut,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let (y, _) = self.inner.dsd_to_pcm(d, tag, w, c)?;
        Ok((y.into_iter().map(self.f).collect(), self.rate))
    }
}

fn shaped(rate: u32, f: fn(Vec<f64>) -> Vec<f64>) -> Shaped {
    Shaped {
        inner: ReferenceDevice::new_class_a(2_822_400, 352_800),
        rate,
        f,
    }
}

/// A silent output has no noise. It once read as a dynamic range of 2991 dB; it is not measured, and the run fails.
#[test]
fn silence_has_no_dynamic_range() {
    let only = ["levels".to_string()];
    let measure = |f: fn(Vec<f64>) -> Vec<f64>| {
        measure_device(&shaped(352_800, f), "tiny", 88_200, Some(&only), &NoControl).unwrap()
    };
    let r = measure(|y| vec![0.0; y.len()]);
    assert_eq!(r["errors"], json!(["levels"]));
    assert!(r["metrics"]["dynamic_range"]["dr_a_db"].is_null());
    assert!(r["not_run"]["levels"]
        .as_str()
        .unwrap()
        .contains("the 1 kHz tone at 0 dB SACD is not in the output"));
    // a converter that mutes quiet parts loses the tone as well; at 44.1 kHz no DSD noise is left that would keep it open
    let gated = Shaped {
        inner: ReferenceDevice::new_class_a(2_822_400, 44_100),
        rate: 44_100,
        f: |y| {
            y.into_iter()
                .map(|v| if v.abs() < 0.002 { 0.0 } else { v })
                .collect()
        },
    };
    let r = measure_device(&gated, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!(["levels"]));
    assert!(r["metrics"]["dynamic_range"]["dr_a_db"].is_null());
    assert_eq!(r["run"]["output_rate"], 44_100);
    assert!(r["not_run"]["levels"]
        .as_str()
        .unwrap()
        .contains("not in the output at its level"));
    let r = measure(|y| y);
    assert_eq!(r["errors"], json!([]));
    assert!(r["metrics"]["dynamic_range"]["dr_a_db"].as_f64().unwrap() > 140.0);
}

/// Known answer for the alias images of a decoder. The device averages two neighbouring samples at 352.8 kHz, sixteen times over,
/// and then keeps every eighth: a tone at f comes through with cos(pi f / 352800) to the 16th power, and what lies above
/// 22.05 kHz folds down whole. (One average alone lets so much noise of the DSD fold as well that it moves the reading by 0.03 dB.)
#[test]
fn alias_images_have_the_size_the_filter_gives_them() {
    let dev = shaped(44_100, |mut y| {
        for _ in 0..16 {
            let mut before = 0.0;
            for v in y.iter_mut() {
                (before, *v) = (*v, 0.5 * (*v + before));
            }
        }
        y.into_iter().step_by(8).collect()
    });
    let only = ["alias_tones".to_string()];
    let r = measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    let rows = r["metrics"]["alias_tones"]["rows"].as_array().unwrap();
    assert!(rows.len() >= 5, "{}", r["not_run"]);
    for row in rows {
        let f = row["tone_hz"].as_f64().unwrap();
        let want = 16.0 * 20.0 * (std::f64::consts::PI * f / 352_800.0).cos().log10();
        let got = row["image_db"].as_f64().unwrap();
        println!("{f:.0} Hz: {got:.4} dB, calculated {want:.4} dB");
        assert!(
            (got - want).abs() < 0.02,
            "{f} Hz: {got}, calculated {want}"
        );
        assert!(
            (row["alias_hz"].as_f64().unwrap() - (44_100.0 - f)).abs() < 1.4,
            "{row}"
        );
    }
}

/// A figure without a value is no pass in modcheck either, except a search for tones that found none.
#[test]
fn modcheck_does_not_pass_a_figure_without_a_value() {
    let mut f = Map::new();
    f.insert("dr_20k_db".into(), Value::Null);
    f.insert("idle_line_20k_dbfs".into(), Value::Null);
    let rows = modcheck::judge(&f, "gate", None, modcheck::LIMITS);
    let pass = |k: &str| rows.iter().find(|r| r["key"] == k).unwrap()["pass"].clone();
    assert_eq!(pass("dr_20k_db"), false);
    assert_eq!(pass("idle_line_20k_dbfs"), true);
    assert_eq!(pass("thdn_0_db"), false);
}

#[test]
fn nulltest_identical_delayed_inverted_and_gain() {
    let fs = 44100u32;
    let n = fs as usize * 4;
    let mut rng = audioproof::rng::Pcg64::seed(42);
    let sig: Vec<f64> = (0..n)
        .map(|_| 0.4 * (rng.random() - rng.random()))
        .collect();
    let a = ArrayTrack {
        data: vec![sig.clone()],
        rate: fs,
    };
    let opts = NullOptions::default();

    let r0 = nulltest::compare(&a, &a, &opts, None).unwrap();
    assert_eq!(r0["channels"][0]["identical"], json!(true));
    assert_eq!(r0["verdict"]["tier"], json!("identical"));

    // Delay by 12 samples, invert polarity, scale by 0.5 (-6.02 dB)
    let delay = 12usize;
    let mut b_sig = vec![0.0; delay];
    b_sig.extend(sig.iter().take(n - delay).map(|v| -0.5 * v));
    let b = ArrayTrack {
        data: vec![b_sig],
        rate: fs,
    };
    let r1 = nulltest::compare(&a, &b, &opts, None).unwrap();
    let ch = &r1["channels"][0];
    let dl = ch["delay_samples"].as_f64().unwrap();
    assert!((dl - delay as f64).abs() < 0.01, "delay {dl}");
    assert_eq!(ch["polarity_inverted"], json!(true));
    let gdb = ch["gain_db"].as_f64().unwrap();
    assert!((gdb - 6.0206).abs() < 0.05, "gain_db {gdb}");
    assert!(
        ch["null_depth_db"].as_f64().unwrap() > 100.0,
        "depth {}",
        ch["null_depth_db"]
    );
}

#[test]
fn modcheck_helpers() {
    assert_eq!(modcheck::parse_rate("512").unwrap(), 512 * 44_100);
    assert_eq!(modcheck::parse_rate("DSD1024").unwrap(), 1024 * 44_100);
    assert_eq!(modcheck::parse_rate("512x48").unwrap(), 512 * 48_000);
    assert!(modcheck::parse_rate("bogus").is_err());

    let mut f = Map::new();
    f.insert("noise_20k_dbfs".into(), json!(-145.0));
    f.insert("stable_peak".into(), json!(true));
    let limits: Vec<_> = modcheck::LIMITS
        .iter()
        .copied()
        .filter(|l| l.key == "noise_20k_dbfs")
        .collect();
    let rows = modcheck::judge(&f, "gate", None, &limits);
    assert_eq!(rows[0]["pass"], json!(true));
    assert!(
        (modcheck::effective_limit("max", Some(-130.0), Some("sum"), Some(-130.0)).unwrap()
            - (-126.5))
            .abs()
            < 0.1
    );
}

/// Every row is measured, those of the second channel too, and the built-in modulator is inside its own limits.
#[cfg(feature = "cli")]
#[test]
fn modcheck_passes_the_reference_modulator() {
    let dir = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .args(["modcheck", "--reference", "--rates", "512", "-o"])
        .arg(dir.path())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(!text.contains("not measured"), "{text}");
}

#[test]
fn finish_result_moves_decoder_only_for_class_b() {
    let dev_b = ReferenceDevice::new(2822400);
    assert_eq!(dev_b.klass(), DeviceClass::B);
    let raw = json!({
        "metrics": {
            "impulse": {"output_rate": 352800},
            "filter_summary": {"minus_3_db_hz": 21000.0},
            "group_delay_us": {"at_1k": 100.0},
            "step": {"overshoot_pct": 1.0},
            "gain_error_db": 0.01
        },
        "plots": {
            "impulse": {},
            "filter": {},
            "group_delay": {},
            "step": {},
            "levels": {}
        }
    });
    let out = finish_result(raw, &dev_b);
    assert!(out["metrics"].get("impulse").is_none());
    assert!(out["metrics"]["reference_decoder_only"]
        .get("impulse")
        .is_some());
    assert!(out["plots"].get("impulse").is_none());
    assert!(out["plots"].get("levels").is_some());
}

#[test]
fn class_a_measure_device_and_plots() {
    let dev = ReferenceDevice::new_class_a(2822400, 44100);
    let only: Vec<String> = ["levels", "noise", "alias_tones"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let res = measure_device(&dev, "tiny", 44100, Some(&only), &NoControl).unwrap();
    assert_eq!(
        res["errors"].as_array().unwrap().len(),
        0,
        "{}",
        res["not_run"]
    );
    assert_eq!(res["metrics"]["device_class"], json!("A"));
    assert!(res["metrics"]["output_format"].is_object());
    assert_eq!(
        res["metrics"]["tone_peak"]["design_floor"]["runs"],
        json!(8)
    );
    assert!(
        res["metrics"]["alias_tones"]["worst_image_db"]
            .as_f64()
            .unwrap()
            < -80.0
    );
    for k in ["levels", "spectrum_1k", "noise", "alias"] {
        assert!(res["plots"].get(k).is_some(), "missing plot {k}");
    }
}

#[test]
fn class_c_rate_null_runs() {
    let dev = ReferenceDevice::new_class_c(2822400, 5644800);
    let only: Vec<String> = ["rate_null"].iter().map(|s| s.to_string()).collect();
    let res = measure_device(&dev, "tiny", 44100, Some(&only), &NoControl).unwrap();
    assert_eq!(
        res["errors"].as_array().unwrap().len(),
        0,
        "{}",
        res["not_run"]
    );
    assert_eq!(res["metrics"]["device_class"], json!("C"));
    let ndb = db_of(&res["metrics"]["rate_null"]["null_db"]).unwrap();
    assert!(ndb < -100.0, "rate_null null_db {ndb}");
}

#[test]
fn rate_table_runs_extra_rate() {
    let dev = ReferenceDevice::new_class_a(2822400, 44100).with_rates(vec![5644800]);
    let only: Vec<String> = ["rate_table"].iter().map(|s| s.to_string()).collect();
    let res = measure_device(&dev, "tiny", 44100, Some(&only), &NoControl).unwrap();
    assert_eq!(
        res["errors"].as_array().unwrap().len(),
        0,
        "{}",
        res["not_run"]
    );
    assert!(
        res["metrics"]["rates"]["DSD128"]["thdn_db"]
            .as_f64()
            .unwrap()
            < -120.0
    );
    let _ = signals::sine(1000.0, -6.0, 44100.0, 10, 0.0);
}

/// The rows of a class B device are at their own rate: every row once held the figures of the device's main rate.
#[test]
fn class_b_rate_table_is_at_the_extra_rate() {
    let dev = ReferenceDevice::new(2822400).with_rates(vec![5644800]);
    let r = measure_device(
        &dev,
        "tiny",
        88200,
        Some(&["rate_table".to_string()]),
        &NoControl,
    )
    .unwrap();
    assert!(r["errors"].as_array().unwrap().is_empty(), "{r}");
    let row = &r["metrics"]["rates"]["DSD128"];
    // DSD64 reads about -147 dB; Python 0.1.4 read -175.8 dB at DSD128
    assert!(row["thdn_db"].as_f64().unwrap() < -170.0, "{row}");
    // the wider analysis band of a rate above DSD64
    assert_eq!(row["ultrasonic"]["bin_hz"], 5.38330078125, "{row}");
}

/// A device that cannot change its rate says so instead of measuring at another one.
#[test]
fn a_device_with_one_rate_refuses_another() {
    let dev = audioproof::device::CliDevice {
        name: "one rate".into(),
        command: "true".into(),
        dsd_rate: 2822400,
        gain_db: 0.0,
        source_dsd: None,
        rates: vec![],
    };
    let mut work = Work::new(None).unwrap();
    let r = dev.pcm_to_dsd_at(5644800, &[vec![0.0; 10]], 88200, "t", &mut work, &NoControl);
    let e = r.err().unwrap().to_string();
    assert!(e.contains("at 2822400 Hz only, not at 5644800 Hz"), "{e}");
}

/// The step of a decoder at an output rate other than the input's times a whole number. The edges were once looked for at
/// the class B grid's places: 3 of 8 were found, none on an edge, and the overshoot read 6e9 %. The figures are Python's.
#[test]
fn class_a_step_response_finds_all_edges() {
    let dev = ReferenceDevice::new_class_a(2822400, 44100);
    let only: Vec<String> = ["impulse", "noise"].map(String::from).to_vec();
    let r = measure_device(&dev, "tiny", 88200, Some(&only), &NoControl).unwrap();
    let st = &r["metrics"]["step"];
    assert_eq!(st["note"], "average of 8 rising edges");
    assert!((st["final"].as_f64().unwrap() - 1.0).abs() < 1e-5, "{st}");
    assert!(
        (st["overshoot_percent"].as_f64().unwrap() - 6.8112).abs() < 0.01,
        "{st}"
    );
    assert!(
        (st["settle_1pct_ms"].as_f64().unwrap() - 0.317460).abs() < 1e-3,
        "{st}"
    );
    // the band cut at half the output rate has Python's name
    assert!(
        r["metrics"]["noise"]["bands"]
            .get("20000-22050.0")
            .is_some(),
        "{}",
        r["metrics"]["noise"]["bands"]
    );
}

/// Notes which way each signal went, and can bend what a rate converter writes.
struct Watched {
    inner: ReferenceDevice,
    bend: f64,
    calls: Mutex<Vec<(&'static str, String)>>,
}

impl Watched {
    fn new(inner: ReferenceDevice, bend: f64) -> Self {
        Watched {
            inner,
            bend,
            calls: Mutex::new(vec![]),
        }
    }
    fn note(&self, way: &'static str, tag: &str) {
        self.calls.lock().unwrap().push((way, tag.to_string()));
    }
}

impl Device for Watched {
    fn name(&self) -> &str {
        "watched"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate()
    }
    fn klass(&self) -> DeviceClass {
        self.inner.klass()
    }
    fn target_rate(&self) -> Option<u32> {
        self.inner.target_rate()
    }
    fn output_format(&self) -> Option<AudioFormat> {
        self.inner.output_format()
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.note("pcm_to_dsd", tag);
        self.inner.pcm_to_dsd(x, fs, tag, work, ctl)
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        self.note("dsd_to_pcm", tag);
        self.inner.dsd_to_pcm(dsd, tag, work, ctl)
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.note("dsd_to_dsd", tag);
        if self.bend == 0.0 {
            return self.inner.dsd_to_dsd(dsd, tag, work, ctl);
        }
        // 88.2 kHz as in the product: at 352.8 kHz the ultrasonic noise of the DSD stays in the PCM and drives the second modulator
        // to its limit. What it does there differs from processor to processor. The cube of a signal up to 20 kHz reaches 60 kHz,
        // which mirrors to 28.2 kHz, so the audio band stays free of it.
        const MID: u32 = 88_200;
        let bent: Vec<f64> = dsd
            .decode(0, MID, 20000.0, ctl)?
            .iter()
            .map(|v| v + self.bend * v * v * v)
            .collect();
        let peak = bent.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(
            peak < PEAK_LIMIT,
            "{peak}: the modulator would cut this signal"
        );
        ReferenceDevice::new(self.inner.target_rate().unwrap()).pcm_to_dsd(
            &[bent],
            MID,
            tag,
            work,
            ctl,
        )
    }
}

/// The null that `rate_null` has to find for y + bend y^3, calculated from its test signal alone: no DSD, no filter, no modulator.
fn null_of_a_bend(bend: f64) -> f64 {
    let (x, _, bins) = audioproof::signals::multitone_standard(ref_dbfs(), None, Some(88_200.0));
    let y: Vec<f64> = x.iter().map(|v| v + bend * v * v * v).collect();
    let n = x.len();
    let (sx, sy) = (dsd_signal::fft::rfft(&x, n), dsd_signal::fft::rfft(&y, n));
    let mut gains: Vec<f64> = bins.iter().map(|&b| (sy[b] / sx[b]).norm()).collect();
    gains.sort_by(f64::total_cmp);
    let g = (gains[(gains.len() - 1) / 2] + gains[gains.len() / 2]) / 2.0;
    let band = |hz: f64| (hz * n as f64 / 88_200.0).round() as usize;
    let (mut signal, mut rest) = (0.0, 0.0);
    for k in band(20.0)..=band(20_000.0) {
        signal += sy[k].norm_sqr();
        rest += (sy[k] - sx[k] * g).norm_sqr();
    }
    10.0 * (rest / signal).log10()
}

/// The null of a rate converter is against its input. It was once against its own output, which hides its faults.
#[test]
fn the_rate_null_shows_a_converter_that_bends_the_signal() {
    let null = |bend: f64| {
        let dev = Watched::new(ReferenceDevice::new_class_c(2822400, 5644800), bend);
        let only = ["rate_null".to_string()];
        let r = measure_device(&dev, "quick", 88200, Some(&only), &NoControl).unwrap();
        assert!(
            r["errors"].as_array().unwrap().is_empty(),
            "{}",
            r["not_run"]
        );
        db_of(&r["metrics"]["rate_null"]["null_db"]).unwrap()
    };
    let (good, bent, less) = (null(0.0), null(0.01), null(0.001));
    let (calc, calc_less) = (null_of_a_bend(0.01), null_of_a_bend(0.001));
    println!("null {good} dB, bent {bent} dB ({calc}), less {less} dB ({calc_less})");
    // the reference converter against itself: no difference at all
    assert!(good < -290.0, "{good}");
    // the measured nulls agree with the calculated ones to 0.0005 dB
    assert!((bent - calc).abs() < 0.01, "{bent}, calculated {calc}");
    assert!(
        (less - calc_less).abs() < 0.01,
        "{less}, calculated {calc_less}"
    );
}

/// Every signal of every test goes through the device by the way of its class, the idle pattern included.
#[test]
fn no_test_passes_the_device_by() {
    for (inner, way) in [
        (ReferenceDevice::new_class_a(2822400, 44100), "dsd_to_pcm"),
        (ReferenceDevice::new(2822400), "pcm_to_dsd"),
        (ReferenceDevice::new_class_c(2822400, 5644800), "dsd_to_dsd"),
    ] {
        let (class, dev) = (inner.klass(), Watched::new(inner, 0.0));
        let r = measure_device(&dev, "tiny", 44100, None, &NoControl).unwrap();
        assert!(
            r["errors"].as_array().unwrap().is_empty(),
            "{}",
            r["not_run"]
        );
        let calls = dev.calls.lock().unwrap();
        let wrong: Vec<_> = calls.iter().filter(|c| c.0 != way).collect();
        assert!(wrong.is_empty(), "{class:?}: {wrong:?}");
        let idle = calls.iter().any(|c| c.1 == "noise_idle");
        assert_eq!(idle, class != DeviceClass::B, "{class:?}");
        // an exactly silent answer is said to be one; with a modulator behind it there is always noise
        let silent = r["notes"].to_string().contains("digital silence");
        assert_eq!(silent, class == DeviceClass::A, "{class:?}: {}", r["notes"]);
    }
}

/// Tests that run side by side give the figures of a run one after the other, bit by bit.
#[test]
fn the_number_of_jobs_changes_no_figure() {
    use audioproof::measure::measure_device_jobs;
    for dev in [
        ReferenceDevice::new_class_a(2822400, 44100),
        ReferenceDevice::new(2822400),
    ] {
        let run = |jobs: usize| {
            let r = measure_device_jobs(&dev, "tiny", 44100, None, jobs, &NoControl).unwrap();
            assert!(
                r["errors"].as_array().unwrap().is_empty(),
                "{}",
                r["not_run"]
            );
            r
        };
        let (one, four) = (run(1), run(4));
        for part in [
            "metrics",
            "plots",
            "notes",
            "not_run",
            "reference_chain_ntf",
        ] {
            assert!(one[part] == four[part], "{part} differs with 4 jobs");
        }
        assert!(one["metrics"].as_object().unwrap().len() > 15);
    }
}

/// A modulator that takes its input down by 20 dB: the shaped noise at DSD64 is then far louder than the impulse that finds the
/// device delay. The delay once read 0.8 s for such a device, and the polarity test ended in a panic.
struct Quiet {
    inner: ReferenceDevice,
    late_s: f64,
}

impl Device for Quiet {
    fn name(&self) -> &str {
        "quiet"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate()
    }
    fn gain_db(&self) -> f64 {
        20.0
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let lead = (self.late_s * fs as f64) as usize;
        let y: Vec<Vec<f64>> = x
            .iter()
            .map(|c| {
                let late = std::iter::repeat_n(0.0, lead).chain(c.iter().map(|v| 0.1 * v));
                late.take(c.len()).collect()
            })
            .collect();
        self.inner.pcm_to_dsd(&y, fs, tag, work, ctl)
    }
}

#[test]
fn the_delay_is_found_under_loud_ultrasonic_noise() {
    for late_s in [0.0, 0.05] {
        let dev = Quiet {
            inner: ReferenceDevice::new(2822400),
            late_s,
        };
        let only = ["impulse", "polarity"].map(String::from);
        let r = measure_device(&dev, "tiny", 44100, Some(&only), &NoControl).unwrap();
        let s = r["metrics"]["latency"]["seconds"].as_f64().unwrap();
        assert!((s - late_s).abs() < 5e-5, "{s} for {late_s}");
        assert_eq!(r["metrics"]["polarity"], "normal");
    }
}

/// A device that answers with something else than the signal has no usable delay: that is said, not a crash.
#[test]
fn an_impossible_delay_is_not_measured() {
    let dev = Quiet {
        inner: ReferenceDevice::new(2822400),
        late_s: 0.6,
    };
    let only = ["polarity".to_string()];
    let r = measure_device(&dev, "tiny", 44100, Some(&only), &NoControl).unwrap();
    assert!(r["errors"].as_array().unwrap().is_empty());
    let why = r["not_run"]["polarity"].as_str().unwrap_or("none");
    assert!(why.contains("outside the test signal"), "{why}: {r}");
}

#[test]
fn a_test_name_that_does_not_exist_is_refused() {
    let dev = ReferenceDevice::new_class_a(2_822_400, 88_200);
    for only in [
        vec![],
        vec!["overlaod".to_string()],
        vec!["noise".to_string(), "x".to_string()],
    ] {
        let e = measure_device(&dev, "tiny", 44100, Some(&only), &NoControl).unwrap_err();
        assert!(e.to_string().contains("the tests are"), "{e}");
    }
}

/// A converter that is started as a command is told the rate; one that cannot be told has no rate table.
#[test]
fn a_command_is_told_the_rate_of_each_row() {
    let me = env!("CARGO_BIN_EXE_audioproof");
    let run = |rate: &str| {
        let dev = CliDevice {
            name: "me".into(),
            command: format!("'{me}' modulate {{input}} {{output}} {rate}"),
            dsd_rate: 2_822_400,
            gain_db: 0.0,
            source_dsd: None,
            rates: vec![5_644_800],
        };
        let only = ["rate_table".to_string()];
        measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap()
    };
    let told = run("{rate}");
    let thdn = &told["metrics"]["rates"]["DSD128"]["thdn_db"];
    assert!(thdn.as_f64().unwrap() < -170.0, "{told}");
    let fixed = run("2822400");
    assert!(fixed["metrics"]["rates"].is_null());
    assert_eq!(fixed["errors"], json!(["rate_table"]));
    assert!(
        fixed["not_run"]["rate_table"]
            .as_str()
            .unwrap()
            .contains("{rate}"),
        "{}",
        fixed["not_run"]
    );
}

/// Known answer: a tone goes through the built-in DSD64 to DSD256 converter and comes out as the same tone. What is left after
/// the calculated tone is taken away, with no fit of level, phase or delay, is an error of the tone itself and the noise of the chain. The converter once cut every sample at the peak level, with the ultrasonic noise
/// on it: at 0 dB SACD 61 dB below the tone was left.
#[test]
fn the_rate_converter_gives_back_the_tone_it_got() {
    let (fs, secs, f) = (88_200u32, 2usize, 997.0f64);
    let w = 2.0 * std::f64::consts::PI * f;
    for (level, floor) in [
        (ref_dbfs(), -140.0),
        (peak_dbfs(), -120.0),
        (ref_dbfs() - 60.0, -80.0),
    ] {
        let a = db_to_amp(level);
        let x: Vec<f64> = (0..secs * fs as usize)
            .map(|k| a * (w * k as f64 / fs as f64).sin())
            .collect();
        let mut work = Work::new(None).unwrap();
        let first = ReferenceDevice::new(2_822_400)
            .pcm_to_dsd(&[x], fs, "tone", &mut work, &NoControl)
            .unwrap();
        let dev = ReferenceDevice::new_class_c(2_822_400, 11_289_600);
        let out = dev
            .dsd_to_dsd(&first, "tone", &mut work, &NoControl)
            .unwrap();
        assert_eq!(out.rate, 11_289_600);
        let y = out.decode(0, 44_100, 20_000.0, &NoControl).unwrap();
        // whole periods of 1 s, away from both ends, and only the band up to 20 kHz
        let rest: Vec<f64> = (0..y.len())
            .map(|k| y[k] - a * (w * k as f64 / 44_100.0).sin())
            .collect();
        let n = 32_768;
        let p =
            audioproof::analyse::power_spectrum(&rest[22_050..], n, audioproof::analyse::Win::Bh7);
        let to = (20_000.0 * n as f64 / 44_100.0) as usize;
        let bin = (f * n as f64 / 44_100.0).round() as usize;
        let tone: f64 = p[bin - 10..=bin + 10].iter().sum();
        let noise: f64 = p[..to].iter().sum::<f64>() - tone;
        let db = |v: f64| 10.0 * (v / (a * a / 2.0)).log10();
        println!(
            "{level:.1} dBFS: tone {:.1} dB, noise {:.1} dB",
            db(tone),
            db(noise)
        );
        assert!(db(noise) < floor, "{level} dBFS: noise {} dB", db(noise));
        // the error of the tone comes from the first modulator and grows with the level: 4 parts in a million at the peak level
        assert!(
            db(tone) < floor.max(-106.0),
            "{level} dBFS: the tone is off by {} dB",
            db(tone)
        );
    }
}

/// Noise from `lo` to `hi` Hz, `secs` long.
fn band_noise(fs: u32, lo: f64, hi: f64, seed: u64) -> Vec<f64> {
    let n = 1usize << 20;
    let mut rng = audioproof::rng::Pcg64::seed(seed);
    let x: Vec<f64> = (0..n).map(|_| rng.random() - 0.5).collect();
    let mut s = dsd_signal::fft::rfft(&x, n);
    for (k, v) in s.iter_mut().enumerate() {
        let hz = k as f64 * fs as f64 / n as f64;
        if hz < lo || hz > hi {
            *v = dsd_signal::Complex64::new(0.0, 0.0);
        }
    }
    dsd_signal::fft::irfft(&s, n)
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
}

/// The audio band of the null is complete at every rate: at 44.1 and 48 kHz it once ended at 17.96 kHz, and a fault of -40 dB
/// above that read as a depth of 80 dB or more.
#[test]
fn the_null_sees_a_fault_near_20_khz() {
    for fs in [44_100u32, 48_000, 88_200, 96_000] {
        let music = band_noise(fs, 30.0, 17_000.0, 1);
        let fault = band_noise(fs, 18_200.0, 19_500.0, 2);
        let g = 0.01 * rms(&music) / rms(&fault);
        let b: Vec<f64> = music.iter().zip(&fault).map(|(m, f)| m + g * f).collect();
        let track = |x: Vec<f64>| ArrayTrack {
            data: vec![x],
            rate: fs,
        };
        let r = nulltest::compare(&track(music), &track(b), &NullOptions::default(), None).unwrap();
        let c = &r["channels"][0];
        let depth = c["null_depth_db"].as_f64().unwrap();
        assert!((depth - 40.0).abs() < 0.5, "{fs}: {depth}");
        // no gap and no overlap between the bands, up to the edge that is stated
        let bands = c["bands"].as_array().unwrap();
        for w in bands.windows(2) {
            assert_eq!(w[0]["high_hz"], w[1]["low_hz"], "{fs}");
        }
        let edge = c["null_band_hz"][1].as_f64().unwrap();
        assert!(
            bands
                .iter()
                .any(|b| (b["high_hz"].as_f64().unwrap() - edge).abs() < 0.1),
            "{fs}: {edge}"
        );
    }
}

/// Gain, delay and polarity are taken away before the comparison, so they have limits of their own.
#[test]
fn the_null_does_not_pass_another_level_polarity_or_delay() {
    let fs = 88_200u32;
    let music = band_noise(fs, 30.0, 20_000.0, 3);
    let run = |b: Vec<f64>, limits: Option<NullLimits>| {
        let a = ArrayTrack {
            data: vec![music.clone()],
            rate: fs,
        };
        let opts = NullOptions {
            limits,
            ..NullOptions::default()
        };
        nulltest::compare(
            &a,
            &ArrayTrack {
                data: vec![b],
                rate: fs,
            },
            &opts,
            None,
        )
        .unwrap()
    };
    let scaled =
        |db: f64| -> Vec<f64> { music.iter().map(|v| v * 10f64.powf(db / 20.0)).collect() };
    let same = run(music.clone(), Some(NullLimits::default()));
    assert_eq!(same["limits"]["pass"], true, "{}", same["limits"]);
    assert_eq!(same["verdict"]["tier"], "identical");
    assert!(run(music.clone(), None)["limits"].is_null());
    let inverted: Vec<f64> = music.iter().map(|v| -v).collect();
    let mut late = vec![0.0];
    late.extend(&music[..music.len() - 1]);
    for (b, word) in [
        (scaled(0.05), "gain"),
        (inverted.clone(), "polarity"),
        (late, "delay"),
    ] {
        let r = run(b, Some(NullLimits::default()));
        let e = r["limits"]["exceeded"].to_string();
        assert!(
            r["limits"]["pass"] == false && e.contains(word),
            "{word}: {e}"
        );
        if word != "delay" {
            assert_ne!(r["verdict"]["tier"], "identical", "{word}");
            assert!(
                r["verdict"]["details"].to_string().contains(word),
                "{}",
                r["verdict"]
            );
        }
    }
    let wide = NullLimits {
        gain_db: 0.1,
        inverted: true,
        ..NullLimits::default()
    };
    assert_eq!(
        run(scaled(0.05), Some(wide.clone()))["limits"]["pass"],
        true
    );
    assert_eq!(run(inverted, Some(wide))["limits"]["pass"], true);
}

/// One sample lost in the middle: no single delay fits, and the result says so instead of giving a depth.
#[test]
fn a_delay_that_moves_along_the_track_is_not_trusted() {
    let fs = 44_100u32;
    // 95 s: the delay is read in pieces of 12 s, and some of them have to lie on either side of the middle
    let music: Vec<f64> = (0..4)
        .flat_map(|k| band_noise(fs, 30.0, 18_000.0, 9 + k))
        .collect();
    let mut lost = music.clone();
    lost.remove(music.len() / 2);
    let track = |x: Vec<f64>| ArrayTrack {
        data: vec![x],
        rate: fs,
    };
    let opts = NullOptions {
        limits: Some(NullLimits::default()),
        ..NullOptions::default()
    };
    let r = nulltest::compare(&track(music.clone()), &track(lost), &opts, None).unwrap();
    assert_eq!(r["verdict"]["tier"], "untrustworthy", "{}", r["trust"]);
    assert!(r["trust"]["reason"].as_str().unwrap().contains("delay"));
    assert_eq!(r["limits"]["pass"], false);
    let mut bad = music.clone();
    bad[70_000] = f64::NAN;
    assert!(nulltest::compare(&track(music), &track(bad), &opts, None).is_err());
}

#[test]
fn a_tone_above_the_nyquist_frequency_has_no_lobe() {
    let p = vec![1.0; 100];
    assert_eq!(audioproof::analyse::lobe_power(&p, 500, 10), 0.0);
    assert_eq!(audioproof::analyse::lobe_power(&p, 50, 10), 21.0);
}

/// The recorded output rate is the one at the device's main rate, whichever test ended last.
#[test]
fn the_recorded_output_rate_does_not_come_from_the_rate_table() {
    /// Divides the DSD rate by 32: another DSD rate gives another PCM rate.
    struct Ratio;
    impl Device for Ratio {
        fn name(&self) -> &str {
            "ratio"
        }
        fn dsd_rate(&self) -> u32 {
            2_822_400
        }
        fn klass(&self) -> DeviceClass {
            DeviceClass::A
        }
        fn extra_rates(&self) -> &[u32] {
            &[5_644_800]
        }
        fn dsd_to_pcm(
            &self,
            d: &DsdOut,
            tag: &str,
            w: &mut Work,
            c: &dyn Control,
        ) -> Result<(Vec<Vec<f64>>, u32)> {
            ReferenceDevice::new_class_a(d.rate, d.rate / 32).dsd_to_pcm(d, tag, w, c)
        }
    }
    let only = ["noise", "rate_table"].map(String::from);
    let r = measure_device(&Ratio, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
    assert_eq!(r["run"]["output_rate"], 88_200);
}

/// A class B device that writes what the built-in modulator writes, and says that its level is to be raised.
struct Raised(f64);

impl Device for Raised {
    fn name(&self) -> &str {
        "raised"
    }
    fn dsd_rate(&self) -> u32 {
        2_822_400
    }
    fn extra_rates(&self) -> &[u32] {
        &[5_644_800]
    }
    fn gain_db(&self) -> f64 {
        self.0
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<DsdOut> {
        self.pcm_to_dsd_at(2_822_400, x, fs, tag, w, c)
    }
    fn pcm_to_dsd_at(
        &self,
        rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<DsdOut> {
        Ok(ReferenceDevice::new(rate)
            .pcm_to_dsd(x, fs, tag, w, c)?
            .with_gain_db(self.0))
    }
}

/// A decoder or converter with noise of its own, whose output is then turned up or down: `db` is not declared.
struct Turned {
    inner: ReferenceDevice,
    db: f64,
}

impl Turned {
    /// White noise at -100 dBFS, the same in every run, before the level is turned.
    fn noisy(mut ys: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
        let mut rng = audioproof::rng::Pcg64::seed(11);
        ys.iter_mut()
            .flatten()
            .for_each(|v| *v += (rng.random() - 0.5) * 12f64.sqrt() * 1e-5);
        ys
    }
}

impl Device for Turned {
    fn name(&self) -> &str {
        "turned"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate()
    }
    fn klass(&self) -> DeviceClass {
        self.inner.klass()
    }
    fn takes_full_scale(&self) -> bool {
        self.inner.takes_full_scale()
    }
    fn target_rate(&self) -> Option<u32> {
        self.inner.target_rate()
    }
    fn extra_rates(&self) -> &[u32] {
        if self.klass() == DeviceClass::B {
            &[5_644_800]
        } else {
            &[]
        }
    }
    fn dsd_to_pcm(
        &self,
        d: &DsdOut,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let (y, fs) = self.inner.dsd_to_pcm(d, tag, w, c)?;
        let g = db_to_amp(self.db);
        Ok((
            Self::noisy(y)
                .into_iter()
                .map(|c| c.iter().map(|v| v * g).collect())
                .collect(),
            fs,
        ))
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<DsdOut> {
        self.pcm_to_dsd_at(self.dsd_rate(), x, fs, tag, w, c)
    }
    fn pcm_to_dsd_at(
        &self,
        rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<DsdOut> {
        // a stream of bits cannot be turned down; its reading can, which is the same for every figure
        Ok(ReferenceDevice::new(rate)
            .pcm_to_dsd(x, fs, tag, w, c)?
            .with_gain_db(self.db))
    }
    fn dsd_to_dsd(&self, d: &DsdOut, tag: &str, w: &mut Work, c: &dyn Control) -> Result<DsdOut> {
        Ok(self.inner.dsd_to_dsd(d, tag, w, c)?.with_gain_db(self.db))
    }
}

/// Every number below `v`, with its place; the level of exact silence is one too.
fn numbers(v: &Value, at: &str, out: &mut Vec<(String, f64)>) {
    match v {
        Value::Object(o) => o
            .iter()
            .for_each(|(k, v)| numbers(v, &format!("{at}/{k}"), out)),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .for_each(|(i, v)| numbers(v, &format!("{at}/{i}"), out)),
        _ => out.extend(db_of(v).map(|x| (at.to_string(), x))),
    }
}

/// A converter gets no better by turning its level down. The same one at -12, 0 and +6 dB has the same figures, all of them: noise
/// in every band, dynamic range, aliases, images, multitone and the plots. Only the level itself is another.
#[test]
fn turning_the_level_down_improves_no_figure() {
    // every test there is
    for inner in [
        ReferenceDevice::new_class_a(2_822_400, 88_200),
        ReferenceDevice::new(2_822_400),
        ReferenceDevice::new_class_c(2_822_400, 5_644_800),
    ] {
        let class = inner.klass();
        let (rate, out, target) = (inner.dsd_rate, inner.out_rate, inner.target_rate);
        let run = |db: f64| {
            let inner = match class {
                DeviceClass::A => ReferenceDevice::new_class_a(rate, out),
                DeviceClass::B => ReferenceDevice::new(rate),
                DeviceClass::C => ReferenceDevice::new_class_c(rate, target),
            };
            let dev = Turned { inner, db };
            let r = measure_device_jobs(&dev, "tiny", 88_200, None, 4, &NoControl).unwrap();
            assert_eq!(r["errors"], json!([]), "{class:?} {db}: {}", r["not_run"]);
            assert!(
                (r["metrics"]["level"]["measured_db"].as_f64().unwrap() - db).abs() < 0.001,
                "{class:?} {}",
                r["metrics"]["level"]
            );
            assert_eq!(
                r["metrics"]["level"]["measured_db"],
                r["metrics"]["level"]["deviation_db"]
            );
            // only a decoder writes words
            assert_eq!(
                r["plots"]["noise"]["ref_24bit_tpdf"].is_f64(),
                class == DeviceClass::A
            );
            let mut n = vec![];
            for part in ["metrics", "plots"] {
                numbers(&r[part], part, &mut n);
            }
            n.retain(|(k, _)| {
                // where the level itself is the figure
                !k.contains("/level/")
                    && !k.ends_with("/level_db")
                    && !k.ends_with("gain_error_db")
                    && !k.ends_with("rate_null/gain_db")
            });
            n
        };
        let base = run(0.0);
        assert!(
            base.iter()
                .any(|(k, _)| k == "metrics/noise/a_weighted_dbfs")
                && base.len() > 100,
            "{}",
            base.len()
        );
        for db in [-12.0, 6.0] {
            let turned = run(db);
            assert_eq!(turned.len(), base.len(), "{class:?} {db}");
            for ((k, a), (_, b)) in base.iter().zip(&turned) {
                // the same samples times a constant: only the last bits differ, which shows in figures of silence alone
                // the noise of 24-bit words stays where it is in the output, so against the input it moves the other way
                let b = &(if k.ends_with("ref_24bit_tpdf") {
                    b + db
                } else {
                    *b
                });
                let off = (a - b).abs();
                assert!(
                    off < 1e-3 || (*a < -250.0 && *b < -250.0),
                    "{class:?} at {db} dB, {k}: {a} became {b}"
                );
            }
        }
    }
}

/// A stand-in made of a function: what a class A decoder does to its samples, or how loud a class B modulator is for an input rate.
struct Odd {
    inner: ReferenceDevice,
    pcm: fn(Vec<f64>) -> Vec<f64>,
    gain_at: fn(u32) -> f64,
}

impl Device for Odd {
    fn name(&self) -> &str {
        "odd"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate()
    }
    fn klass(&self) -> DeviceClass {
        self.inner.klass()
    }
    fn dsd_to_pcm(
        &self,
        d: &DsdOut,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let (y, fs) = self.inner.dsd_to_pcm(d, tag, w, c)?;
        Ok((y.into_iter().map(self.pcm).collect(), fs))
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        w: &mut Work,
        c: &dyn Control,
    ) -> Result<DsdOut> {
        Ok(self
            .inner
            .pcm_to_dsd(x, fs, tag, w, c)?
            .with_gain_db((self.gain_at)(fs)))
    }
}

fn odd_decoder(pcm: fn(Vec<f64>) -> Vec<f64>) -> Odd {
    Odd {
        inner: ReferenceDevice::new_class_a(2_822_400, 88_200),
        pcm,
        gain_at: |_| 0.0,
    }
}

/// White noise with this rms, the same every time.
fn hiss(y: Vec<f64>, rms: f64) -> Vec<f64> {
    let mut rng = audioproof::rng::Pcg64::seed(23);
    y.iter()
        .map(|v| v + (rng.random() - 0.5) * 12f64.sqrt() * rms)
        .collect()
}

/// A converter that turns down only what is quiet has its full level at 0 dB SACD. Its -60 dB tone is 10 dB low, and so is its noise:
/// it has gained nothing.
#[test]
fn turning_quiet_passages_down_gains_no_dynamic_range() {
    let only = ["levels".to_string()];
    let dr = |dev: &Odd| {
        let m = measure_device(dev, "tiny", 88_200, Some(&only), &NoControl).unwrap()["metrics"]
            .clone();
        assert!(
            m["level"]["measured_db"].as_f64().unwrap().abs() < 0.01,
            "{}",
            m["level"]
        );
        (
            m["dynamic_range"]["dr_db"].as_f64().unwrap(),
            m["linearity"]["error_at"]["-66"].as_f64().unwrap(),
        )
    };
    let (plain, straight) = dr(&odd_decoder(|y| hiss(y, 1e-5)));
    let (expander, bent) = dr(&odd_decoder(|y| {
        let y = hiss(y, 1e-5);
        // pieces of 10 ms: 10 dB down when their peak is below -40 dBFS
        y.chunks(882)
            .flat_map(|p| {
                let top = p.iter().fold(0.0f64, |t, v| t.max(v.abs()));
                let g = if top < 0.01 { db_to_amp(-10.0) } else { 1.0 };
                p.iter().map(move |v| v * g).collect::<Vec<_>>()
            })
            .collect()
    }));
    // the tone at 0 dB SACD has -9.03 dBFS rms, the noise -100 dBFS up to 44.1 kHz, of which 20 kHz count
    let want = -9.03 + 100.0 - 10.0 * (20_000f64 / 44_100.0).log10();
    assert!((plain - want).abs() < 0.2, "{plain}, calculated {want}");
    assert!((plain - expander).abs() < 0.1, "{plain} became {expander}");
    assert!(
        straight.abs() < 0.1 && (bent + 10.0).abs() < 0.1,
        "{straight} {bent}"
    );
}

/// A modulator that is 12 dB quieter for 44.1 kHz input: the J-Test has that rate, the other tests do not.
#[test]
fn the_level_is_read_for_every_input_rate() {
    let only = ["jtest", "noise"].map(String::from);
    let run = |gain_at: fn(u32) -> f64| {
        let dev = Odd {
            inner: ReferenceDevice::new(2_822_400),
            pcm: |y| y,
            gain_at,
        };
        let r = measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
        assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
        let mut n = vec![];
        numbers(&r["metrics"], "", &mut n);
        n
    };
    let (even, uneven) = (
        run(|_| 0.0),
        run(|fs| if fs == 44_100 { -12.0 } else { 0.0 }),
    );
    assert!(even.iter().any(|(k, _)| k.starts_with("/jtest/")));
    for ((k, a), (_, b)) in even.iter().zip(&uneven) {
        assert!((a - b).abs() < 1e-3, "{k}: {a} became {b}");
    }
}

/// Where the level cannot be read, nothing is measured.
#[test]
fn a_level_that_cannot_be_read_gives_no_figure() {
    let only = ["levels", "noise", "alias_tones"].map(String::from);
    for (what, dev) in [
        (
            "45 dB down",
            odd_decoder(|y| y.iter().map(|v| v * db_to_amp(-45.0)).collect()),
        ),
        // the tone has an rms of -9.03 dBFS, the noise lies 15 dB below it
        (
            "a tone in noise",
            odd_decoder(|y| hiss(y, db_to_amp(-24.03))),
        ),
        ("silence", odd_decoder(|y| vec![0.0; y.len()])),
    ] {
        let r = measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
        assert_eq!(
            r["errors"],
            json!(["levels", "noise", "alias_tones"]),
            "{what}"
        );
        assert!(
            r["not_run"]["noise"]
                .as_str()
                .unwrap()
                .contains("not in the output at a level that can be read"),
            "{what}: {}",
            r["not_run"]
        );
        for k in [
            "noise",
            "dynamic_range",
            "alias_tones",
            "level",
            "gain_error_db",
        ] {
            assert!(r["metrics"][k].is_null(), "{what}: {k}");
        }
    }
    // 35 dB down is unusual, and it is measured
    let quiet = odd_decoder(|y| y.iter().map(|v| v * db_to_amp(-35.0)).collect());
    let r = measure_device(&quiet, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
    assert!((r["metrics"]["level"]["measured_db"].as_f64().unwrap() + 35.0).abs() < 0.001);
}

/// A declared gain is checked, not believed: what is left of it is reported, and no figure depends on it.
#[test]
fn a_wrong_declaration_moves_no_figure() {
    let only = ["levels", "noise"].map(String::from);
    let run = |db: f64| {
        measure_device(&Raised(db), "tiny", 88_200, Some(&only), &NoControl).unwrap()["metrics"]
            .clone()
    };
    let (none, six) = (run(0.0), run(6.0));
    // the converter writes 0 dB; +6 dB were declared to make up for a loss that is not there
    let level = |m: &Value, k: &str| m["level"][k].as_f64().unwrap();
    assert!(
        level(&six, "measured_db").abs() < 0.001 && (level(&six, "declared_db") + 6.0).abs() < 1e-9
    );
    assert!((level(&six, "deviation_db") - 6.0).abs() < 0.001);
    assert!((six["gain_error_db"].as_f64().unwrap() - 6.0).abs() < 0.001);
    for path in [
        "/noise/a_weighted_dbfs",
        "/noise_wide/96000-192000",
        "/ultrasonic/density_dbfs_hz/100000",
        "/dynamic_range/dr_a_db",
    ] {
        let at = |m: &Value| m.pointer(path).and_then(Value::as_f64).unwrap();
        assert!(
            (at(&none) - at(&six)).abs() < 1e-3,
            "{path}: {} {}",
            at(&none),
            at(&six)
        );
    }
}

/// `gate`: the noisy converter, turned down by 12 dB, is not better in any figure, and its level is a fault.
#[test]
fn the_gate_does_not_reward_a_lower_level() {
    let only = ["levels", "noise", "alias_tones"].map(String::from);
    let run = |db: f64| {
        let inner = ReferenceDevice::new_class_a(2_822_400, 88_200);
        measure_device(
            &Turned { inner, db },
            "tiny",
            88_200,
            Some(&only),
            &NoControl,
        )
        .unwrap()
    };
    let rows = gate::compare(&run(0.0), &run(-12.0), 1.0, &[]).unwrap();
    let verdict = |label: &str| {
        rows.iter()
            .find(|r| r["label"].as_str().unwrap().starts_with(label))
            .unwrap()["verdict"]
            .clone()
    };
    assert!(rows.iter().all(|r| r["verdict"] != "better"), "{rows:?}");
    assert_eq!(verdict("Gain error"), "worse");
    assert!(!gate::passed(&rows));
}

/// A silent device does not recover from an overload "in 0 ms", and its delay is not the place where the search began.
#[test]
fn a_silent_device_has_no_delay_and_no_recovery() {
    let only = ["overload", "polarity", "impulse"].map(String::from);
    let silent = shaped(352_800, |y| vec![0.0; y.len()]);
    let r = measure_device(&silent, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!(["impulse", "polarity", "overload"]));
    assert!(r["metrics"]["overload_recovery"].is_null() && r["metrics"]["latency"].is_null());
    assert!(r["not_run"]["overload"]
        .as_str()
        .unwrap()
        .contains("the 1 kHz tone at 0 dB SACD is not in the output"));
    // a converter that passes the tone and swallows a single impulse gets as far as the impulse, and no further
    let swallows = shaped(352_800, |y| {
        let rms = (y.iter().map(|v| v * v).sum::<f64>() / y.len() as f64).sqrt();
        y.into_iter()
            .map(|v| if rms < 0.2 { 0.0 } else { v })
            .collect()
    });
    let r = measure_device(&swallows, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!(["impulse", "polarity", "overload"]));
    assert!(r["metrics"]["overload_recovery"].is_null() && r["metrics"]["latency"].is_null());
    assert!(r["not_run"]["overload"]
        .as_str()
        .unwrap()
        .contains("impulse is not in the output"));
}

/// A DSD64 decoder with 48, 96 or 192 kHz output. `levels` crashed there, because one sample was missing; and the figures have to be
/// those of the same decoder at 44.1 kHz.
#[test]
fn a_decoder_with_an_output_of_48_to_192_khz_is_measured() {
    use audioproof::decode::to_rate;
    let only = ["levels", "noise", "multitone"].map(String::from);
    let run =
        |dev: &dyn Device| measure_device(dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    let base = run(&ReferenceDevice::new_class_a(2_822_400, 44_100));
    for dev in [
        shaped(48_000, |y| to_rate(&y, 352_800, 48_000, 20_000.0).unwrap()),
        shaped(96_000, |y| to_rate(&y, 352_800, 96_000, 20_000.0).unwrap()),
        shaped(192_000, |y| {
            to_rate(&y, 352_800, 192_000, 20_000.0).unwrap()
        }),
    ] {
        let r = run(&dev);
        assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
        // its period is no whole number of samples at these rates, and the result says so
        assert!(r["not_run"]["multitone"]
            .as_str()
            .unwrap()
            .contains("not on the 44.1 kHz grid"));
        // measured: at most 0.06 dB apart
        for path in [
            "/dynamic_range/dr_a_db",
            "/noise/a_weighted_dbfs",
            "/gain_error_db",
        ] {
            let at = |m: &Value| m["metrics"].pointer(path).and_then(Value::as_f64).unwrap();
            assert!(
                (at(&r) - at(&base)).abs() < 0.2,
                "{path} at {} Hz: {} against {}",
                dev.rate,
                at(&r),
                at(&base)
            );
        }
    }
}

/// The signals of `measure` repeat on the 44.1 kHz grid. At a DSD rate of the 48 kHz family some tests failed one by one and one
/// crashed; it is refused as a whole.
#[test]
fn a_dsd_rate_of_the_48_khz_family_is_refused() {
    for dev in [
        ReferenceDevice::new_class_a(3_072_000, 48_000),
        ReferenceDevice::new(3_072_000),
        ReferenceDevice::new_class_c(2_822_400, 6_144_000),
        ReferenceDevice::new(2_822_400).with_rates(vec![6_144_000]),
    ] {
        let e = measure_device(&dev, "tiny", 88_200, None, &NoControl).unwrap_err();
        assert!(e.to_string().contains("multiples of 44.1 kHz"), "{e}");
    }
}

/// Every test needs the level first. A device that fails there is run once, not once more by each test. The only further run is the
/// one with two channels, which finds a converter for stereo only; one that hangs does not get it (`a_hanging_converter_is_run_once` in bad_devices.rs).
#[test]
fn a_device_that_fails_at_the_level_is_run_once() {
    struct Broken(ReferenceDevice, std::sync::Mutex<Vec<usize>>);
    impl Device for Broken {
        fn name(&self) -> &str {
            "broken"
        }
        fn dsd_rate(&self) -> u32 {
            self.0.dsd_rate()
        }
        fn klass(&self) -> DeviceClass {
            DeviceClass::A
        }
        fn dsd_to_pcm(
            &self,
            d: &DsdOut,
            _: &str,
            _: &mut Work,
            _: &dyn Control,
        ) -> Result<(Vec<Vec<f64>>, u32)> {
            self.1.lock().unwrap().push(d.channels());
            Err(Error::Invalid("the converter is broken".into()))
        }
    }
    let dev = Broken(
        ReferenceDevice::new_class_a(2_822_400, 88_200),
        Default::default(),
    );
    let only = ["levels", "noise"].map(String::from);
    let r = measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!(["levels", "noise"]));
    for t in &only {
        let why = r["not_run"][t].as_str().unwrap();
        assert!(why.contains("is broken"), "{t}: {why}");
    }
    assert_eq!(*dev.1.lock().unwrap(), [1, 2]);
}

//! Tests for step 2: outformat, gate, nulltest, modcheck, class A/C devices, finish_result,
//! rate_table, and plot data arrays.

use dsd_measure::control::{Control, NoControl};
use dsd_measure::device::{CliDevice, Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use dsd_measure::error::Result;
use dsd_measure::gate;
use dsd_measure::levels::{db_to_amp, peak_dbfs, ref_dbfs};
use dsd_measure::measure::{finish_result, measure_device};
use dsd_measure::modcheck;
use dsd_measure::nulltest::{self, ArrayTrack, NullOptions};
use dsd_measure::outformat::{self, AudioFormat};
use dsd_measure::signals;
use dsd_measure::wav::{write_wav, Subtype};
use serde_json::{json, Map};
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

#[test]
fn gate_compares_metrics() {
    let old = json!({
        "analysis_version": 2,
        "device_class": "A",
        "dsd_rate": 2822400,
        "tone_0dbsacd": {"sinad_db": 120.0, "thd_db": -130.0},
        "noise": {"a_weighted_dbfs": -140.0}
    });
    let new_ok = json!({
        "analysis_version": 2,
        "device_class": "A",
        "dsd_rate": 2822400,
        "tone_0dbsacd": {"sinad_db": 120.2, "thd_db": -130.5},
        "noise": {"a_weighted_dbfs": -140.1}
    });
    assert!(gate::check_same_conditions(&old, &new_ok).is_empty());
    let rows = gate::compare(&old, &new_ok, 1.0);
    assert!(
        gate::passed(&rows),
        "{}",
        gate::format_table(&rows, "old", "new")
    );

    let mut new_bad = new_ok.clone();
    new_bad["tone_0dbsacd"]["sinad_db"] = json!(115.0);
    let rows_bad = gate::compare(&old, &new_bad, 1.0);
    assert!(!gate::passed(&rows_bad));
    assert!(gate::format_table(&rows_bad, "old", "new").contains("worse"));
}

#[test]
fn nulltest_identical_delayed_inverted_and_gain() {
    let fs = 44100u32;
    let n = fs as usize * 4;
    let mut rng = dsd_measure::rng::Pcg64::seed(42);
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
    let rows = modcheck::judge(&f, "gate", None, &modcheck::LIMITS[..1]);
    assert_eq!(rows[0]["pass"], json!(true));
    assert!(
        (modcheck::effective_limit("max", Some(-130.0), Some("sum"), Some(-130.0)).unwrap()
            - (-126.5))
            .abs()
            < 0.1
    );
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
    let ndb = res["metrics"]["rate_null"]["null_db"].as_f64().unwrap();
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
    let dev = dsd_measure::device::CliDevice {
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
        let bent: Vec<f64> = dsd
            .decode(0, 352_800, 20000.0, ctl)?
            .iter()
            .map(|v| v + self.bend * v * v * v)
            .collect();
        ReferenceDevice::new(self.inner.target_rate().unwrap()).pcm_to_dsd(
            &[bent],
            352_800,
            tag,
            work,
            ctl,
        )
    }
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
        r["metrics"]["rate_null"]["null_db"].as_f64().unwrap()
    };
    let (good, bent, less) = (null(0.0), null(0.01), null(0.001));
    println!("null {good} dB, bent {bent} dB, less {less} dB");
    // the reference converter against itself: no difference at all
    assert!(good < -290.0, "{good}");
    // the Python tool on the same two converters (y + bend * y^3 between decoder and modulator, DSD64 to DSD128)
    assert!((bent - -70.3235).abs() < 0.2, "{bent}");
    assert!((less - -90.3195).abs() < 0.2, "{less}");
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
    use dsd_measure::measure::measure_device_jobs;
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
    let me = env!("CARGO_BIN_EXE_dsd-measure");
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
        let p = dsd_measure::analyse::power_spectrum(
            &rest[22_050..],
            n,
            dsd_measure::analyse::Win::Bh7,
        );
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

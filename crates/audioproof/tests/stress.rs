//! The stress test against modulators whose fault at full scale is known: one that latches, one that oscillates after the burst, one
//! that only gets noisy, one that falls silent, one with an offset, and one that does nothing wrong.

use audioproof::control::{Control, NoControl};
use audioproof::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use audioproof::dsd::{write_file, DsdFile, Kind};
use audioproof::error::{Error, Result};
use audioproof::measure::measure_device;
use audioproof::rng::Pcg64;
use serde_json::{json, Value};

const DSD64: u32 = 2_822_400;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    /// constant full output from the first loud sample on
    Latches,
    /// a full-scale oscillation at 4.7 kHz from the end of the loud signal on
    Oscillates,
    /// white noise of -60 dB from the end of the loud signal on
    StaysNoisy,
    /// the same noise, but only during the loud signal
    NoisyMeanwhile,
    /// the same noise for 0.3 s after the loud signal
    ComesBackLate,
    /// a tenth of full scale during the loud signal
    Offset,
    /// nothing from the end of the loud signal on
    Mute,
    /// an error for anything above 0.72
    GivesUp,
}

/// The built-in modulator with a limiter: within 1 ms of a sample above 0.72 the signal is turned down by 24 dB. The loud signals
/// have such a sample in every millisecond, so all of them come out 24 dB lower and otherwise unchanged. 12 dB are not enough:
/// between the samples, random signs 6 dB above full scale go far beyond their own level and overload the modulator.
struct Limited {
    klass: DeviceClass,
    fault: Fault,
}

/// First and last loud sample.
fn loud(x: &[f64]) -> Option<(usize, usize)> {
    let over = |v: &f64| v.abs() > 0.72;
    Some((x.iter().position(over)?, x.iter().rposition(over)?))
}

impl Limited {
    fn convert(&self, x: &[f64], fs: u32, work: &mut Work, ctl: &dyn Control) -> Result<DsdOut> {
        let near = fs as usize / 1000;
        let mut y = x.to_vec();
        let mut done = 0;
        for i in (0..x.len()).filter(|&i| x[i].abs() > 0.72) {
            let end = (i + near + 1).min(x.len());
            for v in &mut y[i.saturating_sub(near).max(done).min(end)..end] {
                *v /= 16.0;
            }
            done = end;
        }
        let burst = loud(x);
        if let Some((from, to)) = burst {
            let mut rng = Pcg64::seed(9);
            // rms 0.001
            let mut hiss = |part: &mut [f64]| {
                let half = 0.001 * 3f64.sqrt();
                part.iter_mut()
                    .for_each(|v| *v += half * (2.0 * rng.random() - 1.0));
            };
            let late = (to + 3 * fs as usize / 10).min(y.len());
            match self.fault {
                Fault::StaysNoisy => hiss(&mut y[to..]),
                Fault::ComesBackLate => hiss(&mut y[to..late]),
                Fault::NoisyMeanwhile => hiss(&mut y[from..to]),
                Fault::Offset => y[from..to].iter_mut().for_each(|v| *v += 0.1),
                Fault::Mute => y[to..].fill(0.0),
                Fault::GivesUp => return Err(Error::Format("overload".into())),
                _ => {}
            }
        }
        let out = ReferenceDevice::new(DSD64).pcm_to_dsd(&[y], fs, "limited", work, ctl)?;
        let ratio = (DSD64 / fs) as usize;
        let Some((from, to)) = burst else {
            return Ok(out);
        };
        let mut bits = out.bits(0, 0, out.samples())?;
        match self.fault {
            Fault::Latches => bits[from * ratio..].fill(1),
            Fault::Oscillates => bits[to * ratio..]
                .iter_mut()
                .enumerate()
                .for_each(|(i, b)| *b = if i / 300 % 2 == 0 { 1 } else { -1 }),
            _ => return Ok(out),
        }
        let path = work.path("edited.dsf");
        write_file(&path, Kind::Dsf, &[bits], DSD64)?;
        Ok(DsdOut::from_one(DsdFile::open(&path)?))
    }
}

impl Device for Limited {
    fn name(&self) -> &str {
        "limited"
    }
    fn dsd_rate(&self) -> u32 {
        DSD64
    }
    fn klass(&self) -> DeviceClass {
        self.klass
    }
    fn target_rate(&self) -> Option<u32> {
        (self.klass == DeviceClass::C).then_some(DSD64)
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        _: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.convert(&x[0], fs, work, ctl)
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        _: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let x = dsd.decode(0, 88_200, 20_000.0, ctl)?;
        self.convert(&x, 88_200, work, ctl)
    }
}

fn measured(klass: DeviceClass, fault: Fault, profile: &str) -> Value {
    let only = ["stress".to_string()];
    let dev = Limited { klass, fault };
    let r = measure_device(&dev, profile, 88_200, Some(&only), &NoControl).unwrap();
    assert_eq!(r["errors"], json!([]), "{fault:?}: {}", r["not_run"]);
    r
}

fn rows(r: &Value) -> &Vec<Value> {
    r["metrics"]["stress"]["rows"].as_array().unwrap()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("no number: {v}"))
}

/// Class B with a fault: twelve rows, and the sentences that go with them.
fn class_b(fault: Fault) -> (Value, Vec<String>, bool) {
    let r = measured(DeviceClass::B, fault, "tiny");
    let s = &r["metrics"]["stress"];
    println!("{fault:?}: {:#}", s["rows"]);
    assert_eq!(rows(&r).len(), 12);
    assert_eq!(s["not_measured"], json!([]));
    let fail = r["FAIL"].as_array().into_iter().flatten();
    let fail = fail.map(|f| f.as_str().unwrap().to_string()).collect();
    let never = !s["not_back"].as_array().unwrap().is_empty();
    (r, fail, never)
}

/// White noise of rms 0.001 at 88.2 kHz, read from `lo` Hz to 20 kHz, in dBFS.
fn hiss_dbfs(lo: f64) -> f64 {
    -60.0 + 10.0 * 2f64.log10() + 10.0 * ((20_000.0 - lo) / 44_100.0).log10()
}

#[test]
fn a_limiter_is_no_fault_and_its_level_is_read() {
    let (r, fail, never) = class_b(Fault::None);
    assert!(fail.is_empty() && !never, "{fail:?}");
    assert!(r.get("FAIL").is_none());
    for row in rows(&r) {
        assert!(
            (num(&row["level_change_db"]) + 24.08).abs() < 0.1,
            "{row:#}"
        );
        assert!(num(&row["noise_dbfs"]) < -100.0, "{row:#}");
        assert!(num(&row["offset"]).abs() < 0.001, "{row:#}");
        assert!(num(&row["longest_run_ms"]) < 0.1, "{row:#}");
        assert_eq!(row["recovered"], true);
        assert!(num(&row["recovery_ms"]) <= 40.0, "{row:#}");
        assert_eq!(row["fault"], Value::Null);
    }
}

#[test]
fn a_modulator_that_latches_is_a_fail_at_the_top() {
    let (r, fail, never) = class_b(Fault::Latches);
    assert!(never);
    assert_eq!(fail.len(), 1, "{fail:?}");
    assert!(
        fail[0].starts_with("the output stands still at constant full output"),
        "{fail:?}"
    );
    assert!(fail[0].contains("square 1 kHz at full scale"), "{fail:?}");
    assert!(
        fail[0].contains("random signs 6 dB above full scale"),
        "{fail:?}"
    );
    for row in rows(&r) {
        assert_eq!(row["fault"], "stands still");
        assert!((num(&row["offset"]) - 1.0).abs() < 1e-9, "{row:#}");
        assert!(num(&row["longest_run_ms"]) > 900.0, "{row:#}");
        assert_eq!(row["recovery_ms"], Value::Null);
    }
    // the first words of the file
    let text = serde_json::to_string_pretty(&r).unwrap();
    assert!(text.starts_with("{\n  \"FAIL\": [\n"), "{}", &text[..80]);
}

#[test]
fn a_modulator_that_oscillates_afterwards_never_comes_back() {
    let (r, fail, never) = class_b(Fault::Oscillates);
    assert!(never && fail.is_empty(), "{fail:?}");
    for row in rows(&r) {
        assert_eq!(row["recovered"], false);
        // a square wave at full scale has its fundamental 2.1 dB above it
        let loud = num(&row["after"]["noise_dbfs"]);
        assert!(loud > 0.0, "{row:#}");
        assert!(num(&row["noise_dbfs"]) < -100.0, "{row:#}");
    }
}

#[test]
fn noise_after_and_during_the_signal_has_its_level() {
    let (r, fail, never) = class_b(Fault::StaysNoisy);
    assert!(never && fail.is_empty(), "{fail:?}");
    for row in rows(&r) {
        let after = num(&row["after"]["noise_dbfs"]);
        assert!((after - hiss_dbfs(300.0)).abs() < 0.5, "{row:#}");
        assert!(num(&row["before"]["noise_dbfs"]) < -100.0, "{row:#}");
        assert!(num(&row["noise_dbfs"]) < -100.0, "{row:#}");
    }
    let (r, fail, never) = class_b(Fault::NoisyMeanwhile);
    assert!(!never && fail.is_empty(), "{fail:?}");
    for row in rows(&r) {
        let during = num(&row["noise_dbfs"]);
        assert!((during - hiss_dbfs(20.0)).abs() < 0.3, "{row:#}");
        assert_eq!(row["recovered"], true);
    }
}

#[test]
fn a_late_return_has_its_time() {
    let (r, fail, never) = class_b(Fault::ComesBackLate);
    assert!(!never && fail.is_empty(), "{fail:?}");
    for row in rows(&r) {
        let ms = num(&row["recovery_ms"]);
        assert!((ms - 300.0).abs() <= 25.0, "{row:#}");
    }
}

#[test]
fn an_offset_silence_and_an_error_are_faults() {
    let (r, fail, never) = class_b(Fault::Offset);
    assert!(!never);
    assert_eq!(fail.len(), 1, "{fail:?}");
    assert!(
        fail[0].contains("constant offset of up to 10 % of full scale"),
        "{fail:?}"
    );
    for row in rows(&r) {
        assert!((num(&row["offset"]) - 0.1).abs() < 0.001, "{row:#}");
    }
    let (_, fail, never) = class_b(Fault::Mute);
    assert!(never);
    assert!(
        fail.len() == 1 && fail[0].starts_with("the output falls silent"),
        "{fail:?}"
    );
    let (_, fail, _) = class_b(Fault::GivesUp);
    assert!(
        fail.len() == 1
            && fail[0].starts_with("the converter fails (")
            && fail[0].contains("overload"),
        "{fail:?}"
    );
}

/// The DSD a class C device gets holds the loud signals, although the built-in modulator cannot.
#[test]
fn class_c() {
    let r = measured(DeviceClass::C, Fault::None, "tiny");
    println!("{:#}", r["metrics"]["stress"]);
    assert!(r.get("FAIL").is_none(), "{}", r["FAIL"]);
    assert_eq!(rows(&r).len(), 6);
    for row in rows(&r) {
        assert_eq!(row["recovered"], true, "{row:#}");
        assert_eq!(row["in_rate"], Value::Null);
        let change = num(&row["level_change_db"]);
        assert!((change + 24.08).abs() < 0.1, "{row:#}");
        assert!(num(&row["noise_dbfs"]) < -100.0, "{row:#}");
    }
    let r = measured(DeviceClass::C, Fault::Latches, "tiny");
    assert_eq!(r["FAIL"].as_array().unwrap().len(), 1, "{}", r["FAIL"]);
}

/// The full profile plays every PCM rate. This modulator reads the 44.1 kHz family only, which is no fault.
#[test]
fn the_full_profile_plays_every_rate() {
    let r = measured(DeviceClass::B, Fault::None, "full");
    let s = &r["metrics"]["stress"];
    assert!(r.get("FAIL").is_none(), "{}", r["FAIL"]);
    let mut rates: Vec<u64> = rows(&r)
        .iter()
        .map(|r| r["in_rate"].as_u64().unwrap())
        .collect();
    rates.dedup();
    assert_eq!(rates, [44_100, 88_200, 176_400, 352_800]);
    assert_eq!(rows(&r).len(), 48);
    let missing = s["not_measured"].as_array().unwrap();
    let missing: Vec<u64> = missing
        .iter()
        .map(|m| m["in_rate"].as_u64().unwrap())
        .collect();
    assert_eq!(missing, [48_000, 96_000, 192_000, 384_000]);
}

/// The built-in modulator is a reference up to the peak level and no further, a decoder has no such test, and neither is an error.
#[test]
fn where_the_test_does_not_exist() {
    let only = ["stress".to_string()];
    for dev in [
        ReferenceDevice::new_class_a(DSD64, 88_200),
        ReferenceDevice::new(DSD64),
        ReferenceDevice::new_class_c(DSD64, DSD64),
    ] {
        let r = measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
        assert_eq!(r["not_applicable"], json!(["stress"]), "{r}");
        assert_eq!(r["errors"], json!([]));
    }
}

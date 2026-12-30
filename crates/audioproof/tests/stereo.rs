//! Two channels: the check between them, as a part of the crosstalk test, and `--channels 2`.

use audioproof::control::{Control, NoControl};
use audioproof::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use audioproof::error::{Error, Result};
use audioproof::measure::measure_device;
use audioproof::rng::Pcg64;
use audioproof::stereo::{measure, table};
use serde_json::{json, Value};

/// The built-in decoder with a fault that only stereo shows.
struct Faulty {
    inner: ReferenceDevice,
    fault: fn(&mut Vec<Vec<f64>>),
}

impl Faulty {
    fn new(fault: fn(&mut Vec<Vec<f64>>)) -> Self {
        Faulty {
            inner: ReferenceDevice::new_class_a(2_822_400, 44_100),
            fault,
        }
    }
}

impl Device for Faulty {
    fn name(&self) -> &str {
        "faulty"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate
    }
    fn klass(&self) -> DeviceClass {
        DeviceClass::A
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let (mut y, fs) = self.inner.dsd_to_pcm(dsd, tag, work, ctl)?;
        (self.fault)(&mut y);
        if y.is_empty() {
            return Err(Error::Invalid("this converter takes stereo only".into()));
        }
        Ok((y, fs))
    }
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn crosstalk(dev: &dyn Device) -> Value {
    let only = names(&["crosstalk"]);
    measure_device(dev, "tiny", 88_200, Some(&only), &NoControl).unwrap()
}

#[test]
fn the_built_in_converters_have_two_equal_channels() {
    for dev in [
        ReferenceDevice::new_class_a(2_822_400, 44_100),
        ReferenceDevice::new_class_a(2_822_400, 352_800),
        ReferenceDevice::new(2_822_400),
        ReferenceDevice::new_class_c(2_822_400, 5_644_800),
    ] {
        let r = crosstalk(&dev);
        let c = &r["metrics"]["channels"];
        println!("{:?} {}: {c}", dev.klass, dev.out_rate);
        assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
        assert_eq!((&c["faults"], &c["remarks"]), (&json!([]), &json!([])));
        assert_eq!(c["order"], "as_given");
        // the built-in ones have no dither
        assert_eq!(c["same_output_for_same_input"], true);
    }
}

#[test]
fn a_fault_between_the_channels_fails_the_crosstalk_test() {
    let failed = |fault: fn(&mut Vec<Vec<f64>>), words: &str| -> Value {
        let mut r = crosstalk(&Faulty::new(fault));
        assert_eq!(r["errors"], json!(["crosstalk"]), "{words}");
        let why = r["not_run"]["crosstalk"].as_str().unwrap().to_string();
        assert!(why.contains(words), "{words}: {why}");
        r["metrics"].take()
    };
    let swap = |y: &mut Vec<Vec<f64>>| {
        if y.len() == 2 {
            y.swap(0, 1)
        }
    };
    let m = failed(swap, "swapped");
    assert!(m.get("crosstalk").is_none(), "of the wrong channels: {m}");
    let late = |y: &mut Vec<Vec<f64>>| {
        if y.len() == 2 {
            y[1].insert(0, 0.0);
            y[1].pop();
        }
    };
    let m = failed(late, "22.676 us later");
    assert!(m.get("crosstalk").is_some());
    let loud = |y: &mut Vec<Vec<f64>>| {
        if y.len() == 2 {
            y[1].iter_mut().for_each(|v| *v *= 1.01)
        }
    };
    failed(loud, "+0.086 dB");
}

/// The right channel alone has noise at -80 dBFS. One channel does not show it; two do, and the figure is that of the right one.
#[test]
fn the_less_good_channel_is_the_result() {
    let dev = Faulty::new(|y| {
        if y.len() == 2 {
            let mut rng = Pcg64::seed(9);
            y[1].iter_mut()
                .for_each(|v| *v += (rng.random() - 0.5) * 2.45e-4);
        }
    });
    let only = names(&["levels", "noise", "polarity", "crosstalk"]);
    let run = |channels| {
        let c = &NoControl;
        measure(&dev, "tiny", 88_200, Some(&only), 1, 2, channels, c).unwrap()
    };
    let (one, two) = (run(1), run(2));
    assert!(table(&one["metrics"]).is_none() && one["run"].get("channels").is_none());
    let text = table(&two["metrics"]).unwrap();
    println!("{text}\n{}", two["timing_s"]);
    assert_eq!(two["errors"], json!([]), "{}", two["not_run"]);
    assert_eq!(two["run"]["channels"], 2);
    let noise = |v: &Value| v["metrics"]["noise"]["unweighted_dbfs"].as_f64().unwrap();
    let rows = two["metrics"]["channel_comparison"].as_array().unwrap();
    let row = rows
        .iter()
        .find(|r| r["key"] == "noise.unweighted_dbfs")
        .unwrap();
    assert_eq!(row["worse"], "right");
    assert_eq!(row["right"], noise(&two));
    assert_eq!(noise(&two["right"]), noise(&two));
    // the left channel reads as it does alone, although the other one plays
    let left = row["left"].as_f64().unwrap();
    assert!((left - noise(&one)).abs() < 0.5, "{left}, {}", noise(&one));
    assert!(noise(&two) > left + 30.0, "{} {left}", noise(&two));
    // a result of one channel is not compared with one of two
    let bad = audioproof::gate::check_same_conditions(&one, &two).join("; ");
    assert!(bad.contains("number of channels"), "{bad}");
    for n in [json!("2"), json!(null), json!(0)] {
        let mut odd = two.clone();
        odd["run"]["channels"] = n;
        let bad = audioproof::gate::check_same_conditions(&odd, &odd).join("; ");
        assert!(bad.contains("not 1 or 2"), "{bad}");
    }
}

#[test]
fn a_modulator_is_measured_on_both_channels() {
    let dev = ReferenceDevice::new(2_822_400);
    let only = names(&["levels", "stability"]);
    let r = measure(&dev, "tiny", 88_200, Some(&only), 1, 2, 2, &NoControl).unwrap();
    assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
    println!("{}", table(&r["metrics"]).unwrap());
    for v in [&r, &r["right"]] {
        let sinad = v["metrics"]["tone_0dbsacd"]["sinad_db"].as_f64().unwrap();
        assert!(sinad > 140.0, "{sinad}");
    }
}

/// One sentence that says what to do, and not one failure for every test.
#[test]
fn a_converter_for_stereo_only_is_told_so() {
    let dev = Faulty::new(|y| {
        if y.len() == 1 {
            y.clear()
        }
    });
    let only = names(&["levels", "noise", "polarity"]);
    let run = |channels| {
        let c = &NoControl;
        measure(&dev, "tiny", 88_200, Some(&only), 1, 1, channels, c)
    };
    let e = run(1).unwrap_err();
    assert!(matches!(e, Error::StereoOnly(_)), "{e}");
    assert!(e.to_string().contains("--channels 2"), "{e}");
    let r = run(2).unwrap();
    assert_eq!(r["errors"], json!([]), "{}", r["not_run"]);
    assert!(run(3).is_err());
}

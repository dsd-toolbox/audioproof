//! Repeatability intervals over whole measurements: two decoders a known 3 dB apart are told apart, two equal ones are not.
use dsd_measure::control::{Control, NoControl};
use dsd_measure::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use dsd_measure::repeat::{
    check_comparable, compare, format_comparison, measure_repeated, table, MIN_RUNS,
};
use dsd_measure::rng::Pcg64;
use dsd_measure::Result;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

/// The reference decoder with white noise of a known level added to its output, new noise for every signal.
struct Noisy {
    inner: ReferenceDevice,
    rms_dbfs: f64,
    seed: AtomicU64,
}

impl Noisy {
    fn new(rms_dbfs: f64, seed: u64) -> Self {
        Noisy {
            inner: ReferenceDevice::new_class_a(2_822_400, 44_100),
            rms_dbfs,
            seed: AtomicU64::new(seed),
        }
    }
}

impl Device for Noisy {
    fn name(&self) -> &str {
        "noisy decoder"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate()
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
        let (mut ys, fs) = self.inner.dsd_to_pcm(dsd, tag, work, ctl)?;
        let mut rng = Pcg64::seed(self.seed.fetch_add(1, Ordering::Relaxed));
        // uniform noise of width w has an rms of w / sqrt(12)
        let w = 10f64.powf(self.rms_dbfs / 20.0) * 12f64.sqrt();
        for v in ys.iter_mut().flatten() {
            *v += (rng.random() - 0.5) * w;
        }
        Ok((ys, fs))
    }
}

fn metrics(dev: &dyn Device) -> Value {
    let only = ["levels".to_string(), "noise".to_string()];
    let r = measure_repeated(dev, "tiny", 44_100, Some(&only), MIN_RUNS, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    println!("{}\n", table(&r["metrics"]).unwrap());
    r["metrics"].clone()
}

fn verdict<'a>(rows: &'a [Value], key: &str) -> &'a str {
    let row = rows.iter().find(|r| r["key"] == key);
    row.unwrap_or_else(|| panic!("no row {key}"))["verdict"]
        .as_str()
        .unwrap()
}

/// The figures that read the added noise and nothing else.
const NOISE_FIGURES: [&str; 5] = [
    "tone_0dbsacd.sinad_db",
    "tone_0dbsacd.thdn_a_db",
    "dynamic_range.dr_a_db",
    "noise.a_weighted_dbfs",
    "noise.unweighted_dbfs",
];

#[test]
fn three_db_is_marked_and_another_seed_is_not() {
    let a = metrics(&Noisy::new(-100.0, 1_000));
    let same = metrics(&Noisy::new(-100.0, 2_000));
    let worse = metrics(&Noisy::new(-97.0, 3_000));

    let rep = &a["repeatability"];
    assert_eq!(rep["runs"], MIN_RUNS);
    for k in NOISE_FIGURES {
        let f = &rep["figures"][k];
        assert_eq!(f["values"].as_array().unwrap().len(), MIN_RUNS, "{k}");
        assert!(f["half_db"].as_f64().unwrap() > 0.0, "{k}: {f}");
        assert_eq!(f["at_floor"], false, "{k}: {f}");
    }

    assert!(check_comparable(&a, &same).is_empty());
    let rows = compare(&a, &same);
    println!("{}\n", format_comparison(&rows, "a", "same"));
    for r in &rows {
        assert_ne!(r["verdict"], "differs", "{r}");
    }

    let rows = compare(&a, &worse);
    println!("{}\n", format_comparison(&rows, "a", "worse"));
    for k in NOISE_FIGURES {
        assert_eq!(verdict(&rows, k), "differs", "{k}");
    }
    let noise = rows.iter().find(|r| r["key"] == "noise.unweighted_dbfs");
    let change = noise.unwrap()["change_db"].as_f64().unwrap();
    assert!((change - 3.0).abs() < 0.2, "{change}");
    // the level is the same in both
    assert_eq!(verdict(&rows, "gain_error_db"), "not told apart");
}

/// The reference decoder itself reads the noise of the chain, so none of its noise figures is judged.
#[test]
fn a_figure_at_the_floor_is_never_marked() {
    let clean = metrics(&ReferenceDevice::new_class_a(2_822_400, 44_100));
    let noisy = metrics(&Noisy::new(-100.0, 4_000));
    let rows = compare(&clean, &noisy);
    println!("{}\n", format_comparison(&rows, "clean", "noisy"));
    for k in NOISE_FIGURES {
        assert_eq!(verdict(&rows, k), "at the floor", "{k}");
    }
}

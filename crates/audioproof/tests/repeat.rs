//! Repeatability intervals over whole measurements: two decoders a known 3 dB apart are told apart, two equal ones are not.
use audioproof::control::{Control, NoControl};
use audioproof::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use audioproof::repeat::{
    check_comparable, compare, format_comparison, measure_repeated, table, verdict as whole,
    MIN_RUNS,
};
use audioproof::rng::Pcg64;
use audioproof::Result;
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

fn measured(dev: &dyn Device) -> Value {
    let only = ["levels".to_string(), "noise".to_string()];
    let r = measure_repeated(dev, "tiny", 44_100, Some(&only), MIN_RUNS, 2, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["not_run"]);
    println!("{}\n", table(&r["metrics"]).unwrap());
    r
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
fn three_db_is_marked_another_seed_and_the_floor_are_not() {
    let (noisy, other_seed) = (Noisy::new(-100.0, 1_000), Noisy::new(-100.0, 2_000));
    let worse = Noisy::new(-97.0, 3_000);
    let clean = ReferenceDevice::new_class_a(2_822_400, 44_100);
    // four independent measurements of eight runs each: at the same time, to keep the test short
    let devices: [&dyn Device; 4] = [&noisy, &other_seed, &worse, &clean];
    let m: Vec<Value> = std::thread::scope(|s| {
        let jobs: Vec<_> = devices.map(|d| s.spawn(move || measured(d))).into();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    for r in &m[1..] {
        assert!(check_comparable(&m[0], r).is_empty());
    }
    let [a, same, worse, clean] = [0, 1, 2, 3].map(|i| &m[i]["metrics"]);

    let rep = &a["repeatability"];
    assert_eq!(rep["runs"], MIN_RUNS);
    for k in NOISE_FIGURES {
        let f = &rep["figures"][k];
        assert_eq!(f["values"].as_array().unwrap().len(), MIN_RUNS, "{k}");
        assert!(f["half_db"].as_f64().unwrap() > 0.0, "{k}: {f}");
        assert_eq!(f["at_floor"], false, "{k}: {f}");
    }

    let rows = compare(a, same);
    println!("{}\n", format_comparison(&rows, "a", "same"));
    for r in &rows {
        assert!(r["verdict"] != "worse" && r["verdict"] != "better", "{r}");
    }
    assert_eq!(whole(&rows), Some(true));

    let rows = compare(a, worse);
    println!("{}\n", format_comparison(&rows, "a", "worse"));
    for k in NOISE_FIGURES {
        assert_eq!(verdict(&rows, k), "worse", "{k}");
    }
    assert_eq!(whole(&rows), Some(false));
    let noise = rows.iter().find(|r| r["key"] == "noise.unweighted_dbfs");
    let change = noise.unwrap()["change_db"].as_f64().unwrap();
    assert!((change - 3.0).abs() < 0.2, "{change}");
    // the level is the same in both
    assert_eq!(verdict(&rows, "gain_error_db"), "not told apart");

    // the reference decoder itself reads the floor of the chain: the noisy one is worse by at least the difference
    let rows = compare(clean, a);
    println!("{}\n", format_comparison(&rows, "clean", "a"));
    for k in NOISE_FIGURES {
        assert_eq!(verdict(&rows, k), "worse", "{k}");
    }
    assert!(rows.iter().any(|r| r["at_least"] == true));
    assert_eq!(whole(&compare(clean, clean)), Some(true));
}

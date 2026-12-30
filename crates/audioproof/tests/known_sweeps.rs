//! The sweeps of a report as a whole, the rate table, image rejection and the stability figures, against converters whose faults are
//! known: each bends or shifts its input by a formula and gives it to the built-in modulator. `known_answers.rs` tests the analysers
//! behind these figures; here every row has to belong to its tone, its level or its rate as well.

use audioproof::analyse as an;
use audioproof::control::{Control, NoControl};
use audioproof::device::{Device, DsdOut, ReferenceDevice, Work};
use audioproof::error::Result;
use audioproof::measure::measure_device;
use serde_json::Value;
use std::f64::consts::PI;

const DSD64: u32 = 2_822_400;
const DSD128: u32 = 2 * DSD64;
const IN_RATE: u32 = 88_200;
/// 0 dB SACD.
const REF: f64 = 0.5;

/// What the fault does to the samples: `(input, DSD rate)` to samples and how many times the input rate they have.
type Fault = fn(&[f64], u32) -> (Vec<f64>, u32);

struct Faulty(ReferenceDevice, Fault);

impl Device for Faulty {
    fn name(&self) -> &str {
        "with a known fault"
    }
    fn dsd_rate(&self) -> u32 {
        self.0.dsd_rate()
    }
    fn extra_rates(&self) -> &[u32] {
        self.0.extra_rates()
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
        let mut times = 1;
        let y: Vec<Vec<f64>> = x
            .iter()
            .map(|x| {
                let (y, t) = (self.1)(x, rate);
                times = t;
                y
            })
            .collect();
        let o = self.0.pcm_to_dsd_at(rate, &y, times * fs, tag, w, c)?;
        println!("{tag}: {:?}", o.log);
        Ok(o)
    }
}

fn measure(dev: &Faulty, in_rate: u32, test: &str) -> Value {
    let r = measure_device(dev, "tiny", in_rate, Some(&[test.into()]), &NoControl).unwrap();
    assert_eq!(r["errors"], serde_json::json!([]), "{}", r["not_run"]);
    r
}

fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

fn near(what: &str, got: &Value, want: f64, within: f64) {
    let got = got
        .as_f64()
        .unwrap_or_else(|| panic!("{what}: no number, but {got}"));
    println!("{what}: reads {got}, is {want}");
    assert!(
        (got - want).abs() <= within,
        "{what}: reads {got}, is {want}, allowed {within}"
    );
}

/// The frequency the test plays for a nominal one: whole periods in the record of 2^18 samples at 352.8 kHz.
fn played(hz: f64) -> f64 {
    let line = 352_800.0 / (1u32 << 18) as f64;
    (hz / line).round() * line
}

const SLOPE: f64 = 0.1;

/// y = x + b d^2, where d is the step from the sample before. A sine of amplitude A has steps of amplitude g A with
/// g = 2 sin(pi f / fs), so its second harmonic has the amplitude b (g A)^2 / 2: 12 dB more for each octave, 2 dB for each dB.
fn slope(x: &[f64], _: u32) -> (Vec<f64>, u32) {
    let y = (0..x.len()).map(|k| {
        let d = x[k] - x[k.saturating_sub(1)];
        x[k] + SLOPE * d * d
    });
    (y.collect(), 1)
}

fn steps(hz: f64) -> f64 {
    2.0 * (PI * played(hz) / IN_RATE as f64).sin()
}

/// The second harmonic of [`slope`] against the tone, dB.
fn harmonic(hz: f64, a: f64) -> f64 {
    db(SLOPE * steps(hz).powi(2) * a / 2.0)
}

fn device(fault: Fault) -> Faulty {
    Faulty(ReferenceDevice::new(DSD128), fault)
}

#[test]
fn distortion_against_frequency() {
    let r = measure(&device(slope), IN_RATE, "thdn_freq");
    let m = &r["metrics"];
    for hz in [100, 1000, 5000] {
        let got = &m["thdn_vs_frequency"][hz.to_string()];
        near(&format!("{hz} Hz"), got, harmonic(hz as f64, REF), 0.05);
    }
    // from 10 kHz on the harmonic is above the audio band, where only the wide figure has it
    for hz in [5000, 15_000, 20_000] {
        let got = &m["thd_wide_vs_frequency"][hz.to_string()];
        near(
            &format!("{hz} Hz, wide"),
            got,
            harmonic(hz as f64, REF),
            0.05,
        );
    }
}

#[test]
fn distortion_against_level() {
    let r = measure(&device(slope), IN_RATE, "levels");
    let rows = &r["plots"]["levels"];
    // the tone at the peak level, 0 dB SACD, and 30 dB below it; further down there is only noise
    for (i, a) in [0.7143, REF, REF * amp(-30.0)].into_iter().enumerate() {
        near("level", &rows["level"][i], db(a), 1e-9);
        for key in ["thdn_db", "thd_db"] {
            let what = format!("{key} at {:.0} dBFS", db(a));
            near(&what, &rows[key][i], harmonic(1000.0, a), 0.05);
        }
    }
    let zero = &r["metrics"]["tone_0dbsacd"];
    near("0 dB SACD", &zero["thdn_db"], harmonic(1000.0, REF), 0.05);
}

/// x^2 of two tones of amplitude A1 and A2 has b A1 A2 at the difference of the frequencies, and [`slope`] g1 g2 times that.
#[test]
fn intermodulation_against_frequency() {
    let r = measure(&device(slope), IN_RATE, "imd_sweep");
    let m = &r["metrics"]["imd_sweep"];
    let half = REF / 2.0;
    let imd = |centre: f64| {
        let g = steps(centre - 500.0) * steps(centre + 500.0);
        db(SLOPE * g * half * half / (half * 2f64.sqrt()))
    };
    for c in [10_000, 12_000, 14_000, 16_000, 18_000, 19_500] {
        let got = &m["ccif_by_centre"][c.to_string()];
        near(&format!("pair round {c} Hz"), got, imd(c as f64), 0.05);
    }
    near("worst pair", &m["ccif_worst_db"], imd(19_500.0), 0.05);
    assert_eq!(m["ccif_worst_centre_hz"], 19_500);
}

const SQUARE: f64 = 0.01;

/// y = x + b x^2: the second harmonic is b A / 2 against the tone, and 60 Hz makes two sidebands of b A1 against 7 kHz.
fn square(x: &[f64], _: u32) -> (Vec<f64>, u32) {
    (x.iter().map(|x| x + SQUARE * x * x).collect(), 1)
}

#[test]
fn intermodulation_against_level() {
    let r = measure(&device(square), IN_RATE, "imd_sweep");
    let m = &r["metrics"]["imd_sweep"];
    let imd = |below: f64| db(SQUARE * 0.8 * REF * amp(below) * 2f64.sqrt());
    for (below, within) in [(0, 0.05), (-10, 0.05), (-20, 0.05), (-40, 0.3)] {
        let got = &m["smpte_by_level_db_sacd"][below.to_string()];
        near(&format!("{below} dB"), got, imd(below as f64), within);
    }
    near("worst level", &m["smpte_worst_db"], imd(0.0), 0.05);
}

/// Another gain and another distortion at DSD128 than at DSD64.
#[test]
fn rate_table() {
    let fault: Fault = |x, rate| {
        let (gain, b) = if rate == DSD128 {
            (0.9, 0.01)
        } else {
            (1.0, 0.003)
        };
        (x.iter().map(|x| gain * x + b * x * x).collect(), 1)
    };
    let dev = Faulty(
        ReferenceDevice::new(DSD64).with_rates(vec![DSD64, DSD128]),
        fault,
    );
    let r = measure(&dev, IN_RATE, "rate_table");
    for (name, gain, b) in [("DSD64", 1.0, 0.003), ("DSD128", 0.9, 0.01)] {
        let row = &r["metrics"]["rates"][name];
        let thd = db(b * REF / 2.0 / gain);
        near(&format!("{name}, level"), &row["level_db"], db(gain), 0.001);
        near(&format!("{name}, THD+N"), &row["thdn_db"], thd, 0.05);
        near(&format!("{name}, THD"), &row["thd_db"], thd, 0.05);
        near(&format!("{name}, SINAD"), &row["sinad_db"], -thd, 0.05);
    }
}

/// Twice as many samples, by a filter of 4095 taps: half a sample beside the old ones, 1 % below half the rate is still kept.
fn twice(x: &[f64]) -> Vec<f64> {
    const HALF: i64 = 1024;
    // a Blackman-Harris window over sin(t) / t, at odd multiples of half a sample
    let taps: Vec<f64> = (0..HALF)
        .map(|i| {
            let t = PI * (i as f64 + 0.5);
            let w = t / HALF as f64;
            let window =
                0.35875 + 0.48829 * w.cos() + 0.14128 * (2.0 * w).cos() + 0.01168 * (3.0 * w).cos();
            window * t.sin() / t
        })
        .collect();
    let at = |k: i64| {
        usize::try_from(k)
            .ok()
            .and_then(|k| x.get(k))
            .unwrap_or(&0.0)
    };
    let mut y = Vec::with_capacity(2 * x.len());
    for (k, v) in x.iter().enumerate() {
        y.push(*v);
        let k = k as i64;
        let sum = |(i, h): (usize, &f64)| h * (at(k - i as i64) + at(k + 1 + i as i64));
        y.push(taps.iter().enumerate().map(sum).sum());
    }
    y
}

/// Every second sample with the other sign moves a tone f to the input rate minus f: an image of exactly this level.
#[test]
fn image_rejection() {
    fn with_image(x: &[f64], level: f64) -> (Vec<f64>, u32) {
        let mut y = twice(x);
        for pair in y.chunks_exact_mut(2) {
            pair[0] *= 1.0 + amp(level);
            pair[1] *= 1.0 - amp(level);
        }
        (y, 2)
    }
    let faults: [(f64, Fault); 2] = [
        (-40.0, |x, _| with_image(x, -40.0)),
        (-80.0, |x, _| with_image(x, -80.0)),
    ];
    for (level, fault) in faults {
        let r = measure(&device(fault), 44_100, "image_rejection");
        let m = &r["metrics"]["image_rejection"];
        let rows = m["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            let tone = row["tone_hz"].as_f64().unwrap();
            let what = format!("image of {tone:.0} Hz");
            near(&what, &row["image_db"], level, 0.1);
            near(&what, &row["image_hz"], 44_100.0 - tone, 1.0);
        }
        near("worst image", &m["worst_image_db"], level, 0.1);
    }
}

/// Bits whose density and runs can be counted by hand, fed in pieces that cut runs and windows.
#[test]
fn density_and_runs() {
    let ones = |n: usize| vec![1i8; n];
    let zeros = |n: usize| vec![-1i8; n];
    let mix = |n: usize| [1i8, 1, 1, -1].repeat(n);
    // three ones in four, so 21 of each 28; then a run of 12 zeros, and then, in the second case, one of 28 ones
    let first = [mix(50), zeros(12), mix(50)].concat();
    let second = [first.clone(), zeros(1), ones(28), zeros(3)].concat();
    // the window over the run of zeros: 16 other bits. The mix ends with a zero, which makes the run 13 long; one bit
    // later the window has the first 16 bits of the mix after it, 12 ones, and so has the last window before it
    let cases = [
        (&first, 21, 12, 13, 300, false),
        (&second, 28, 12, 28, 328, true),
    ];
    for (bits, most, least, run, count, saturated) in cases {
        for piece in [1, 7, 27, 28, 29, 1000] {
            let mut scan = an::StabilityScan::new(28);
            bits.chunks(piece).for_each(|b| scan.feed(b));
            let r = scan.report().unwrap();
            let what = format!("pieces of {piece}");
            near(&what, &r["max_density"], most as f64 / 28.0, 1e-12);
            near(&what, &r["min_density"], least as f64 / 28.0, 1e-12);
            let percent = |n: i32| 100.0 * (2.0 * n as f64 / 28.0 - 1.0);
            near(&what, &r["max_modulation_pct"], percent(most), 1e-9);
            near(&what, &r["min_modulation_pct"], percent(least), 1e-9);
            let mean = count as f64 / bits.len() as f64;
            near(&what, &r["mean_density"], mean, 1e-12);
            assert_eq!(r["longest_run"], run);
            assert_eq!(r["saturated"], saturated);
        }
        assert_eq!(an::longest_run(bits), run);
        let density = an::bit_density(bits, 28);
        let top = density.iter().copied().fold(0.0, f64::max);
        assert!((top - most as f64 / 28.0).abs() < 1e-12);
    }
}

/// A modulator whose distortion grows by 20 dB while it holds a tone.
#[test]
fn drift_during_the_hold() {
    let fault: Fault = |x, _| {
        let later = x.len() * 6 / 10;
        let b = |k: usize| if k < later { 0.001 } else { 0.01 };
        let y = x.iter().enumerate().map(|(k, x)| x + b(k) * x * x);
        (y.collect(), 1)
    };
    let r = measure(&device(fault), IN_RATE, "stability");
    let m = &r["metrics"]["stability"]["levels"]["0 dB SACD"];
    near("start", &m["thdn_start_db"], db(0.001 * REF / 2.0), 0.05);
    near("end", &m["thdn_end_db"], db(0.01 * REF / 2.0), 0.05);
    near("drift", &m["thdn_drift_db"], 20.0, 0.05);
}

#[test]
fn diagnose() {
    let small: Fault = |x, _| {
        let y = slope(x, 0).0;
        (x.iter().zip(y).map(|(x, y)| x + 0.3 * (y - x)).collect(), 1)
    };
    let none: Fault = |x, _| (x.to_vec(), 1);
    for (name, f) in [("0.1", slope as Fault), ("0.03", small), ("0", none)] {
        let r = measure(&device(f), IN_RATE, "thdn_freq");
        println!("{name}: {}", r["metrics"]["thdn_vs_frequency"]);
    }
    panic!("to see the output");
}

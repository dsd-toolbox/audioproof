//! Repeatability: the same measurement over several realisations of the test signals, and the comparison of two results that
//! rests on it.
//!
//! One run is one draw: another dither seed, tone phase, sub-sample offset or record start gives another bit stream and other
//! figures near the noise. [`measure_repeated`] runs the tests behind [`FIGURES`] once per [`Realisation`] and stores
//! an interval per figure in `metrics.repeatability`. [`compare`] marks a difference between two results only when the
//! intervals do not overlap and neither figure is at the floor of the reference chain.

use crate::control::Control;
use crate::device::{Device, DeviceClass};
use crate::error::{Error, Result};
use crate::floor::{chain_range, limit_for, reference_floor_at, MARGIN_DB};
use crate::gate;
use crate::measure::{measure_once, profile_tests, DesignCache, STEPS};
use crate::signals as sg;
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

/// The fewest realisations an interval is made of, and the usual number.
pub const MIN_RUNS: usize = 8;

/// The tests that are run again for every realisation: the ones that give [`FIGURES`].
pub const REPEATED_STEPS: [&str; 7] = [
    "levels",
    "noise",
    "imd",
    "multitone",
    "jtest",
    "alias_tones",
    "image_rejection",
];

/// One draw of what a test signal leaves open. Number 0 is the signal of a single run, sample for sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Realisation(pub u32);

impl Realisation {
    fn fraction(self, step: f64) -> f64 {
        (self.0 as f64 * step).fract()
    }
    /// Start phase of the tones in radians. Multiples of the golden ratio spread any number of draws evenly.
    fn start_phase(self) -> f64 {
        2.0 * PI * self.fraction(0.618_033_988_749_895)
    }
    /// How far the sampling instants are moved, in samples (0 to 1).
    fn offset(self) -> f64 {
        self.fraction(0.414_213_562_373_095)
    }
    /// Phase at sample 0 of a tone of `f0` Hz at the rate `fs`: the start phase and the sub-sample offset.
    pub fn phase(self, f0: f64, fs: f64) -> f64 {
        self.start_phase() + 2.0 * PI * f0 * self.offset() / fs
    }
    /// A sine of this realisation.
    pub fn tone(self, f0: f64, level_dbfs: f64, fs: u32, n: usize) -> Vec<f64> {
        sg::sine(f0, level_dbfs, fs as f64, n, self.phase(f0, fs as f64))
    }
    /// By how many seconds the multitone is moved. All its tones move together, so its crest factor stays.
    pub fn multitone_delay(self, fs: f64) -> f64 {
        (self.0 as f64 * 10_007.0 + self.offset()) / fs
    }
    /// The seed of a dither that uses `base` in a single run.
    pub fn seed(self, base: u64) -> u64 {
        base + 1000 * self.0 as u64
    }
    /// Samples of dithered silence before the record: 10 ms per realisation, a whole number at every usual rate, so the
    /// same time can be cut from the output again.
    pub fn lead(self, rate: u32) -> usize {
        (rate as u64 * self.0 as u64 / 100) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Better {
    Higher,
    Lower,
    /// An error with a sign: noise does not limit it, so it has no floor.
    Zero,
}

#[derive(Clone, Copy, Debug)]
enum Floor {
    /// A figure of the reference chain (class A and C) or the reference decoder (class B).
    Chain(&'static str),
    /// SINAD at the peak level: the design the modulator used there.
    Peak,
    /// No floor applies.
    None,
    /// There is a floor, and nobody measured it.
    Unknown,
}

/// One row of the tables.
pub struct Figure {
    label: &'static str,
    path: &'static [&'static str],
    better: Better,
    floor: Floor,
}

const fn fig(
    label: &'static str,
    path: &'static [&'static str],
    better: Better,
    floor: Floor,
) -> Figure {
    Figure {
        label,
        path,
        better,
        floor,
    }
}

/// The figures that get an interval, in table order.
pub const FIGURES: &[Figure] = &[
    fig(
        "SINAD, 1 kHz at 0 dB SACD",
        &["tone_0dbsacd", "sinad_db"],
        Better::Higher,
        Floor::Chain("sinad_db"),
    ),
    fig(
        "THD, 1 kHz at 0 dB SACD",
        &["tone_0dbsacd", "thd_db"],
        Better::Lower,
        Floor::Chain("thd_db"),
    ),
    fig(
        "THD+N A-weighted, 1 kHz at 0 dB SACD",
        &["tone_0dbsacd", "thdn_a_db"],
        Better::Lower,
        Floor::Chain("thdn_a_db"),
    ),
    fig(
        "SINAD at the peak level",
        &["tone_peak", "sinad_db"],
        Better::Higher,
        Floor::Peak,
    ),
    fig(
        "Dynamic range, A-weighted",
        &["dynamic_range", "dr_a_db"],
        Better::Higher,
        Floor::Chain("dr_a_db"),
    ),
    fig(
        "Noise 20 Hz-20 kHz, A-weighted",
        &["noise", "a_weighted_dbfs"],
        Better::Lower,
        Floor::Chain("noise_a_dbfs"),
    ),
    fig(
        "Noise 20 Hz-20 kHz",
        &["noise", "unweighted_dbfs"],
        Better::Lower,
        Floor::Chain("noise_dbfs"),
    ),
    fig(
        "IMD SMPTE",
        &["imd_smpte", "imd_db"],
        Better::Lower,
        Floor::Chain("imd_smpte_db"),
    ),
    fig(
        "IMD CCIF",
        &["imd_ccif", "imd_db"],
        Better::Lower,
        Floor::Chain("imd_ccif_db"),
    ),
    fig(
        "Multitone distortion-free range",
        &["multitone", "headline", "distortion_free_range_db"],
        Better::Higher,
        Floor::Chain("multitone_dfr_db"),
    ),
    fig(
        "Gain error at 1 kHz",
        &["gain_error_db"],
        Better::Zero,
        Floor::None,
    ),
    fig(
        "J-Test noise floor",
        &["jtest", "noise_floor_db"],
        Better::Lower,
        Floor::Unknown,
    ),
    fig(
        "Worst alias image",
        &["alias_tones", "worst_image_db"],
        Better::Lower,
        Floor::Unknown,
    ),
    fig(
        "Worst image of the input rate",
        &["image_rejection", "worst_image_db"],
        Better::Lower,
        Floor::Unknown,
    ),
];

fn get(m: &Value, path: &[&str]) -> Option<f64> {
    let v = path.iter().try_fold(m, |v, k| v.get(k))?.as_f64()?;
    v.is_finite().then_some(v)
}

/// The middle and the half width of the interval over `values`: the median, and the distance from it to the farthest value.
/// Both have two decimals and the width is rounded up, so the printed interval holds every value.
pub fn interval(values: &[f64]) -> Option<(f64, f64)> {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let (lo, hi) = (*v.first()?, *v.last()?);
    let n = v.len();
    let median = 0.5 * (v[(n - 1) / 2] + v[n / 2]);
    // + 0.0 turns a negative zero into zero
    let mid = (median * 100.0).round() / 100.0 + 0.0;
    let half = ((hi - mid).max(mid - lo).max(0.0) * 100.0 - 1e-6).ceil() / 100.0 + 0.0;
    Some((mid, half))
}

/// True when any part of the values is within [`MARGIN_DB`] of the floor or beyond it.
fn at_floor(better: Better, floor: f64, lo: f64, hi: f64) -> bool {
    match better {
        Better::Higher => hi >= floor - MARGIN_DB,
        Better::Lower => lo <= floor + MARGIN_DB,
        Better::Zero => false,
    }
}

/// The floor of one figure: the less good end of what the chain gives when only its last bits change, or its own figure at a
/// rate where that range was not measured. None when it is not known.
fn floor_of(
    fig: &Figure,
    metrics: &Value,
    dev: &dyn Device,
    reference: &mut Option<Value>,
    ctl: &dyn Control,
) -> Result<Option<f64>> {
    let dsd_in = dev.klass().is_dsd_in();
    let worse_end = if fig.better == Better::Higher { 0 } else { 1 };
    let path = match fig.floor {
        Floor::None | Floor::Unknown => return Ok(None),
        Floor::Peak if dsd_in => {
            let design = &metrics["tone_peak"]["design_floor"];
            let range = design["ranges"]["sinad_db"][worse_end].as_f64();
            return Ok(range.or(design["sinad_db"].as_f64()));
        }
        Floor::Peak => vec!["peak", "sinad_db"],
        Floor::Chain(key) => {
            if dsd_in {
                if let Some(v) = chain_range(dev.dsd_rate())[key][worse_end].as_f64() {
                    return Ok(Some(v));
                }
            }
            vec![key]
        }
    };
    if reference.is_none() {
        *reference = Some(match metrics.get("reference_floor") {
            Some(v) if v.is_object() => v.clone(),
            _ => reference_floor_at(dev.dsd_rate(), 88_200, ctl)?,
        });
    }
    let klass = match dev.klass() {
        DeviceClass::A => 'A',
        DeviceClass::B => 'B',
        DeviceClass::C => 'C',
    };
    let own = limit_for(klass, reference.as_ref().unwrap_or(&Value::Null));
    Ok(get(own, &path).or_else(|| get(&own["metric_floors"], &path)))
}

/// The progress of one run as a part of the progress of all.
struct Part<'a> {
    inner: &'a dyn Control,
    run: usize,
    runs: usize,
}

impl Control for Part<'_> {
    fn progress(&self, fraction: f64, text: &str) {
        self.inner.progress(
            (self.run as f64 + fraction) / self.runs as f64,
            &format!("{text} ({}/{})", self.run + 1, self.runs),
        );
    }
    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }
}

/// [`crate::measure::measure_device`] over `runs` realisations of the test signals.
///
/// The result is the one of a single run, with `metrics.repeatability` added: per figure the interval (`mid_db`, `half_db`), the values, the
/// floor and whether the figure is at it. Only [`REPEATED_STEPS`] run more than once. A figure that one run did not give
/// has no interval. `runs` is 1 (no intervals) or at least [`MIN_RUNS`].
pub fn measure_repeated(
    dev: &dyn Device,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    runs: usize,
    ctl: &dyn Control,
) -> Result<Value> {
    if runs != 1 && runs < MIN_RUNS {
        return Err(Error::Invalid(format!(
            "{runs} realisations: use 1, or at least {MIN_RUNS} for an interval"
        )));
    }
    let mut designs = DesignCache::new();
    if runs == 1 {
        return measure_once(
            dev,
            profile,
            in_rate,
            only,
            Realisation(0),
            &mut designs,
            ctl,
        );
    }
    let wanted: Vec<String> = match (only, profile_tests(profile)) {
        (Some(o), _) => o.to_vec(),
        (None, Some(p)) => p.iter().map(|s| s.to_string()).collect(),
        (None, None) => STEPS.iter().map(|s| s.to_string()).collect(),
    };
    let again: Vec<String> = wanted
        .into_iter()
        .filter(|s| REPEATED_STEPS.contains(&s.as_str()))
        .collect();
    let mut values: Vec<Vec<f64>> = FIGURES.iter().map(|_| vec![]).collect();
    let mut first = Value::Null;
    for run in 0..runs {
        let part = Part {
            inner: ctl,
            run,
            runs,
        };
        let steps = if run == 0 { only } else { Some(&again[..]) };
        let real = Realisation(run as u32);
        let r = measure_once(dev, profile, in_rate, steps, real, &mut designs, &part)?;
        for (fig, v) in FIGURES.iter().zip(&mut values) {
            v.extend(get(&r["metrics"], fig.path));
        }
        if run == 0 {
            first = r;
            continue;
        }
        // a test that fails in a later run is an error of the whole measurement
        for name in r["errors"].as_array().into_iter().flatten() {
            let name = name.as_str().unwrap_or("");
            let key = format!("{name} (realisation {run})");
            first["not_run"][&key] = r["not_run"][name].clone();
            if let Some(e) = first["errors"].as_array_mut() {
                e.push(json!(key));
            }
        }
    }
    let mut reference = None;
    let mut figures = Map::new();
    for (fig, v) in FIGURES.iter().zip(&values) {
        if v.len() < runs {
            continue;
        }
        let Some((mid, half)) = interval(v) else {
            continue;
        };
        let floor = floor_of(fig, &first["metrics"], dev, &mut reference, ctl)?;
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // null: there is a floor and it is not known
        let at = match (fig.floor, floor) {
            (Floor::None, _) => json!(false),
            (_, Some(x)) => json!(at_floor(fig.better, x, lo, hi)),
            (_, None) => Value::Null,
        };
        figures.insert(
            fig.path.join("."),
            json!({"mid_db": mid, "half_db": half, "values": v, "floor_db": floor, "at_floor": at}),
        );
    }
    first["metrics"]["repeatability"] = json!({
        "runs": runs,
        "varied": ["dither seed", "tone phase", "sub-sample offset", "record start"],
        "interval": "median, and the distance to the farthest run",
        "profile": profile,
        "in_rate": in_rate,
        "figures": figures,
    });
    Ok(first)
}

fn cell(v: &Value) -> Option<(f64, f64)> {
    Some((v["mid_db"].as_f64()?, v["half_db"].as_f64()?))
}

fn print_cell(v: &Value) -> String {
    cell(v).map_or("-".into(), |(m, h)| format!("{m:.2} +- {h:.2}"))
}

/// The table of one result (its `metrics`), or None when it was not measured over several realisations.
pub fn table(metrics: &Value) -> Option<String> {
    let rep = metrics.get("repeatability")?;
    let mut lines = vec![format!("{:<38}  {:>18}  note", "Figure (dB)", "value")];
    for fig in FIGURES {
        let f = &rep["figures"][fig.path.join(".")];
        if f.is_null() {
            continue;
        }
        let note = match f["at_floor"].as_bool() {
            Some(true) => "at the floor",
            Some(false) => "",
            None => "floor not known",
        };
        let row = format!("{:<38}  {:>18}  {note}", fig.label, print_cell(f));
        lines.push(row.trim_end().to_string());
    }
    lines.push(String::new());
    lines.push(format!(
        "Median of {} realisations +- the distance to the farthest one.",
        rep["runs"]
    ));
    Some(lines.join("\n"))
}

/// Why two results (their `metrics`) cannot be compared by their intervals. Empty means they can.
pub fn check_comparable(old: &Value, new: &Value) -> Vec<String> {
    let mut out = gate::check_same_conditions(old, new);
    for (m, name) in [(old, "old"), (new, "new")] {
        let runs = m["repeatability"]["runs"].as_u64().unwrap_or(0);
        if runs < MIN_RUNS as u64 {
            out.push(format!(
                "the {name} result has no repeatability intervals (measure it with --repeat {MIN_RUNS})"
            ));
        }
    }
    let rep = |m: &Value, k: &str| m["repeatability"][k].clone();
    for (a, b, what) in [
        (rep(old, "profile"), rep(new, "profile"), "profile"),
        (rep(old, "in_rate"), rep(new, "in_rate"), "input rate"),
        (
            old["output_format"]["rate"].clone(),
            new["output_format"]["rate"].clone(),
            "output rate",
        ),
    ] {
        if !a.is_null() && !b.is_null() && a != b {
            out.push(format!("{what} differs ({a} and {b})"));
        }
    }
    out
}

/// Two results (their `metrics`) figure by figure. The verdict is `differs` only when the intervals do not overlap and neither
/// figure is at the floor. Otherwise it says why nothing is marked: `not told apart`, `at the floor`, `floor not known` or
/// `not in both`.
pub fn compare(old: &Value, new: &Value) -> Vec<Value> {
    let mut rows = vec![];
    for fig in FIGURES {
        let key = fig.path.join(".");
        let a = &old["repeatability"]["figures"][&key];
        let b = &new["repeatability"]["figures"][&key];
        if a.is_null() && b.is_null() {
            continue;
        }
        let (mut change, mut half) = (Value::Null, Value::Null);
        let verdict = match (cell(a), cell(b)) {
            (Some((ma, ha)), Some((mb, hb))) => {
                let d = mb - ma;
                (change, half) = (json!(d), json!(ha + hb));
                // intervals that touch overlap; the small number is for the last bits of the sums
                let apart = d.abs() > ha + hb + 1e-9;
                match (a["at_floor"].as_bool(), b["at_floor"].as_bool()) {
                    (Some(true), _) | (_, Some(true)) => "at the floor",
                    _ if !apart => "not told apart",
                    (Some(false), Some(false)) => "differs",
                    _ => "floor not known",
                }
            }
            _ => "not in both",
        };
        rows.push(
            json!({"label": fig.label, "key": key, "old": a, "new": b, "change_db": change,
            "change_half_db": half, "verdict": verdict}),
        );
    }
    rows
}

pub fn format_comparison(rows: &[Value], old_name: &str, new_name: &str) -> String {
    let mut lines = vec![format!(
        "{:<38}  {:>18}  {:>18}  {:>18}  verdict",
        "Figure (dB)", old_name, new_name, "change"
    )];
    for r in rows {
        let change = match (r["change_db"].as_f64(), r["change_half_db"].as_f64()) {
            (Some(d), Some(h)) => format!("{d:+.2} +- {h:.2}"),
            _ => "-".into(),
        };
        lines.push(format!(
            "{:<38}  {:>18}  {:>18}  {:>18}  {}",
            r["label"].as_str().unwrap_or(""),
            print_cell(&r["old"]),
            print_cell(&r["new"]),
            change,
            r["verdict"].as_str().unwrap_or(""),
        ));
    }
    let n = rows.iter().filter(|r| r["verdict"] == "differs").count();
    lines.push(String::new());
    lines.push(format!(
        "{n} of {} figures differ: the intervals do not overlap and neither figure is at the floor.",
        rows.len()
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::NoControl;
    use crate::device::ReferenceDevice;
    use crate::measure::Chain;

    #[test]
    fn the_printed_interval_holds_every_value() {
        assert_eq!(interval(&[]), None);
        assert_eq!(interval(&[5.0; 8]), Some((5.0, 0.0)));
        assert_eq!(interval(&[1.0, 2.0, 4.0]), Some((2.0, 2.0)));
        assert_eq!(interval(&[1.0, 2.0, 3.0, 10.0]), Some((2.5, 7.5)));
        // rounded up, never down
        assert_eq!(interval(&[-0.001, 0.0, 0.001]), Some((0.0, 0.01)));
        let v = [-100.123, -99.987, -100.404, -100.001];
        let (m, h) = interval(&v).unwrap();
        assert!(v.iter().all(|x| (x - m).abs() <= h + 1e-9), "{m} {h}");
    }

    #[test]
    fn number_0_is_the_signal_of_a_single_run_and_the_others_are_not() {
        let r = Realisation(0);
        assert_eq!(
            r.tone(997.0, -6.0, 44_100, 500),
            sg::sine(997.0, -6.0, 44_100.0, 500, 0.0)
        );
        assert_eq!((r.seed(7), r.lead(88_200)), (7, 0));
        assert_eq!(r.multitone_delay(44_100.0), 0.0);
        let phases: Vec<f64> = (0..8)
            .map(|k| Realisation(k).phase(1000.0, 44_100.0))
            .collect();
        for (i, a) in phases.iter().enumerate() {
            for b in &phases[..i] {
                assert!((a - b).abs() > 0.1, "{phases:?}");
            }
        }
        // 10 ms per realisation is a whole number of samples at the usual rates
        for rate in [44_100, 48_000, 88_200, 96_000, 352_800, 384_000] {
            assert_eq!(Realisation(3).lead(rate) * 100, 3 * rate as usize);
        }
    }

    /// The moved multitone has the same tones at the same level: only their phases differ.
    #[test]
    fn a_moved_multitone_keeps_its_spectrum() {
        let fs = 44_100.0;
        let (a, _, bins) = sg::multitone_standard(-6.0, None, Some(fs));
        let (b, _, _) =
            sg::multitone_delayed(-6.0, None, Some(fs), Realisation(3).multitone_delay(fs));
        let level = |x: &[f64], k: usize| dsd_signal::fft::rfft(x, x.len())[k].norm();
        for &k in [bins[0], bins[15], bins[31]].iter() {
            let (la, lb) = (level(&a, k), level(&b, k));
            assert!((lb / la - 1.0).abs() < 1e-9, "bin {k}: {la} {lb}");
        }
        let far = a.iter().zip(&b).map(|(x, y)| (x - y).abs());
        assert!(far.fold(0.0, f64::max) > 0.1);
    }

    /// The record starts later at the device, and the same time is cut from its answer: a 10 kHz tone comes out where it did.
    /// Read at 44.1 kHz, where the decoder has removed the noise above the audio band, so even a slip of a thousandth of a
    /// sample would show.
    #[test]
    fn a_later_record_start_is_taken_out_of_the_answer() {
        const FS: u32 = 44_100;
        let x = sg::sine(10_000.0, -6.0, 88_200.0, 88_200, 0.0);
        let (from, to) = (FS as usize / 10, FS as usize * 9 / 10);
        for dev in [
            ReferenceDevice::new_class_a(2_822_400, FS),
            ReferenceDevice::new(2_822_400),
        ] {
            let play = |k: u32| {
                let mut ch = Chain::new(&dev, 88_200, &NoControl).unwrap();
                ch.real = Realisation(k);
                let whole = ch.run1(&x, "whole", None, FS).unwrap().0;
                let segs = [(from, to, usize::MAX)];
                let part = ch.run_segments(&x, "part", FS, &segs).unwrap().0.remove(0);
                (whole, part)
            };
            let ((whole, part), (late, late_part)) = (play(0), play(5));
            assert_eq!(whole.len(), late.len());
            for (name, a, b) in [
                ("run", &whole[from..to], &late[from..to]),
                ("run_segments", &part[..], &late_part[..]),
            ] {
                assert_eq!((a.len(), b.len()), (to - from, to - from));
                let power = |v: &mut dyn Iterator<Item = f64>| v.map(|x| x * x).sum::<f64>();
                let left = power(&mut a.iter().zip(b).map(|(x, y)| x - y));
                let left = (left / power(&mut a.iter().copied())).sqrt();
                println!("{:?} {name}: {left}", dev.klass);
                assert!(left < 1e-5, "{:?} {name}: {left}", dev.klass);
            }
        }
    }

    fn result(figures: &[(&str, f64, f64, Value)]) -> Value {
        let f: Map<String, Value> = figures
            .iter()
            .map(|(k, m, h, at)| {
                (
                    k.to_string(),
                    json!({"mid_db": m, "half_db": h, "at_floor": at}),
                )
            })
            .collect();
        json!({"analysis_version": 3, "device_class": "A", "dsd_rate": 2_822_400,
            "repeatability": {"runs": 8, "profile": "quick", "in_rate": 88_200, "figures": f}})
    }

    #[test]
    fn a_difference_is_marked_only_when_both_conditions_hold() {
        let k = "tone_0dbsacd.sinad_db";
        let verdict = |a: (f64, f64, Value), b: (f64, f64, Value)| {
            let rows = compare(
                &result(&[(k, a.0, a.1, a.2)]),
                &result(&[(k, b.0, b.1, b.2)]),
            );
            assert_eq!(rows.len(), 1);
            rows[0]["verdict"].as_str().unwrap().to_string()
        };
        let no = json!(false);
        let yes = json!(true);
        let v = |x: f64, h: f64, at: &Value| (x, h, at.clone());
        assert_eq!(verdict(v(100.0, 0.5, &no), v(103.0, 0.5, &no)), "differs");
        assert_eq!(verdict(v(103.0, 0.5, &no), v(100.0, 0.5, &no)), "differs");
        // touching intervals overlap
        assert_eq!(
            verdict(v(100.0, 0.5, &no), v(101.0, 0.5, &no)),
            "not told apart"
        );
        for (a, b) in [(&yes, &no), (&no, &yes), (&yes, &yes)] {
            assert_eq!(verdict(v(100.0, 0.5, a), v(140.0, 0.5, b)), "at the floor");
        }
        assert_eq!(
            verdict(v(100.0, 0.5, &no), v(140.0, 0.5, &Value::Null)),
            "floor not known"
        );
        let rows = compare(&result(&[(k, 100.0, 0.5, no)]), &result(&[]));
        assert_eq!(rows[0]["verdict"], "not in both");
    }

    #[test]
    fn the_floor_reaches_six_db_and_beyond() {
        assert!(at_floor(Better::Higher, 144.6, 138.0, 138.7));
        assert!(at_floor(Better::Higher, 144.6, 150.0, 151.0));
        assert!(!at_floor(Better::Higher, 144.6, 137.0, 138.5));
        assert!(at_floor(Better::Lower, -157.8, -151.9, -150.0));
        assert!(!at_floor(Better::Lower, -157.8, -151.7, -150.0));
    }

    #[test]
    fn results_that_do_not_belong_together_are_refused() {
        let a = result(&[]);
        assert!(check_comparable(&a, &a).is_empty());
        for (part, key, value) in [
            ("repeatability", "runs", json!(1)),
            ("repeatability", "profile", json!("full")),
            ("repeatability", "in_rate", json!(44_100)),
        ] {
            let mut b = a.clone();
            b[part][key] = value;
            assert_eq!(check_comparable(&a, &b).len(), 1, "{key}");
        }
        let (mut b, mut c) = (a.clone(), a.clone());
        b["output_format"] = json!({"rate": 44_100});
        c["output_format"] = json!({"rate": 352_800});
        assert_eq!(check_comparable(&b, &c).len(), 1);
    }

    #[test]
    fn too_few_realisations_are_refused() {
        let dev = ReferenceDevice::new(2_822_400);
        for runs in [0, 2, 7] {
            let r = measure_repeated(&dev, "tiny", 44_100, None, runs, &NoControl);
            assert!(matches!(r, Err(Error::Invalid(_))), "{runs}");
        }
    }
}

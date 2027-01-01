//! Repeatability: the same measurement over several realisations of the test signals, and the comparison of two results that
//! rests on it.
//!
//! One run is one draw: another dither seed, tone phase, sub-sample offset or record start gives another bit stream and other
//! figures near the noise. [`measure_repeated`] runs the tests behind [`FIGURES`] once per [`Realisation`] and stores
//! an interval per figure in `metrics.repeatability`. [`compare`] marks a difference between two results only when the
//! intervals do not overlap, and [`verdict`] says whether the new one is worse.

use crate::control::Control;
use crate::device::{Device, DeviceClass};
use crate::error::{Error, Result};
use crate::floor::{chain_range_with, limit_for, reference_floor_with, MARGIN_DB};
use crate::gate;
use crate::levels::{db_of, db_value, noise_of, sacd_text};
use crate::measure::{measure_once, profile_tests, DesignFloors, STEPS};
use crate::memory::keep_fewest;
use crate::signals as sg;
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

/// The fewest realisations an interval is made of, and the usual number.
pub const MIN_RUNS: usize = 8;

/// Two intervals that are wider than this together hide a factor of ten in level: that they overlap says nothing. A converter
/// that is mute in one of its runs has such an interval; those of an even one are a few dB at most.
pub const MAX_WIDTH_DB: f64 = 20.0;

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
pub(crate) enum Better {
    Higher,
    Lower,
    /// An error with a sign: noise does not limit it, so it has no floor.
    Zero,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Floor {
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
    pub(crate) path: &'static [&'static str],
    pub(crate) better: Better,
    pub(crate) floor: Floor,
}

impl Figure {
    /// The less good end of a range `[lowest, highest]`.
    pub(crate) fn worse_end(&self) -> usize {
        if self.better == Better::Higher {
            0
        } else {
            1
        }
    }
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

/// Label, path and better direction of [`FIGURES`], the direction in the words of [`gate::GATE_METRICS`].
pub(crate) fn figures(
) -> impl Iterator<Item = (&'static str, &'static [&'static str], &'static str)> {
    FIGURES.iter().map(|f| {
        let better = match f.better {
            Better::Higher => "higher",
            Better::Lower => "lower",
            Better::Zero => "abs",
        };
        (f.label, f.path, better)
    })
}

pub(crate) fn get(m: &Value, path: &[&str]) -> Option<f64> {
    db_of(path.iter().try_fold(m, |v, k| v.get(k))?).filter(|v| *v < f64::INFINITY)
}

/// The middle and the half width of the interval over `values`: the median, and the distance from it to the farthest value.
/// Both have two decimals and the width is rounded up, so the printed interval holds every value. Where only some values are minus
/// infinity (exact silence) the width is infinite.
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
pub(crate) fn at_floor(better: Better, floor: f64, lo: f64, hi: f64) -> bool {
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
    let worse_end = fig.worse_end();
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
                let range = chain_range_with(dev.dsd_rate(), dev.reference());
                if let Some(v) = range[key][worse_end].as_f64() {
                    return Ok(Some(v));
                }
            }
            vec![key]
        }
    };
    if reference.is_none() {
        *reference = Some(match metrics.get("reference_floor") {
            Some(v) if v.is_object() => v.clone(),
            _ => reference_floor_with(dev.dsd_rate(), 88_200, dev.reference(), ctl)?,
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
pub(crate) struct Part<'a> {
    pub inner: &'a dyn Control,
    pub run: usize,
    pub runs: usize,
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
    jobs: usize,
    ctl: &dyn Control,
) -> Result<Value> {
    if runs != 1 && runs < MIN_RUNS {
        return Err(Error::Invalid(format!(
            "{runs} realisations: use 1, or at least {MIN_RUNS} for an interval"
        )));
    }
    let floors = DesignFloors::default();
    if runs == 1 {
        return measure_once(
            dev,
            profile,
            in_rate,
            only,
            jobs,
            Realisation(0),
            &floors,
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
    if again.is_empty() {
        return Err(Error::Invalid(format!(
            "none of these tests is run again for an interval (use --repeat 1 for them); the ones that are: {}",
            REPEATED_STEPS.join(", ")
        )));
    }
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
        let r = measure_once(dev, profile, in_rate, steps, jobs, real, &floors, &part)?;
        for (fig, v) in FIGURES.iter().zip(&mut values) {
            v.extend(get(&r["metrics"], fig.path));
        }
        if run == 0 {
            first = r;
            continue;
        }
        for n in r["notes"].as_array().into_iter().flatten() {
            if let Some(all) = first["notes"].as_array_mut().filter(|a| !a.contains(n)) {
                all.push(n.clone());
            }
        }
        keep_fewest(&mut first, &r);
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
    let (mut figures, mut partly) = (Map::new(), vec![]);
    for (fig, v) in FIGURES.iter().zip(&values) {
        if v.is_empty() {
            continue; // its test did not run, or the device cannot have it: `not_run` has the reason
        }
        if v.len() < runs {
            partly.push(format!(
                "{} in {} of {runs} runs",
                fig.path.join("."),
                v.len()
            ));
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
            json!({"mid_db": db_value(mid), "half_db": half, "values": v.iter().copied().map(db_value).collect::<Vec<_>>(), "floor_db": floor, "at_floor": at}),
        );
    }
    // an interval that was asked for and is not there is no success
    if !partly.is_empty() {
        first["not_run"]["repeatability"] = json!(format!(
            "failed: a figure without an interval: {}",
            partly.join(", ")
        ));
        if let Some(e) = first["errors"].as_array_mut() {
            e.push(json!("repeatability"));
        }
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

/// Is every run of this figure within [`MARGIN_DB`] of its floor or beyond it? `at_floor` says that of any one run.
fn wholly_at_floor(better: Better, f: &Value) -> bool {
    match (cell(f), f["floor_db"].as_f64(), better) {
        (Some((mid, half)), Some(floor), Better::Higher) => mid - half >= floor - MARGIN_DB,
        (Some((mid, half)), Some(floor), Better::Lower) => mid + half <= floor + MARGIN_DB,
        _ => false,
    }
}

fn cell(v: &Value) -> Option<(f64, f64)> {
    Some((db_of(&v["mid_db"])?, v["half_db"].as_f64()?))
}

/// Exact silence in some of the runs only: there is a middle, and no width that is a number.
fn partly_silent(v: &Value) -> bool {
    !v["mid_db"].is_null() && v["half_db"].is_null()
}

fn print_cell(v: &Value) -> String {
    match cell(v) {
        Some((m, h)) => format!("{m:.2} +- {h:.2}"),
        None if partly_silent(v) => "partly silent".into(),
        None => "-".into(),
    }
}

/// The table of one result (its `metrics`): the figures, as intervals when it was measured over several realisations, with the
/// floors beside them when they are there ([`crate::floors::add`]). None when it has neither.
pub fn table(metrics: &Value) -> Option<String> {
    let (rep, floors) = (metrics.get("repeatability"), metrics.get("floors"));
    if rep.is_none() && floors.is_none() {
        return None;
    }
    let number = |v: &Value| db_of(v).map_or("-".into(), |x| format!("{x:.2}"));
    // only a converter with a modulator has a loop
    let level = |fig: &Figure| {
        floors.map_or(Value::Null, |f| {
            f["figures"][fig.path.join(".")]["loop_input_db_sacd"].clone()
        })
    };
    let levels = FIGURES.iter().any(|f| !level(f).is_null());
    let line = |label: &str, value: &str, input: &str, floor: [&str; 2], note: &str| {
        let mut beside = String::new();
        if levels {
            beside += &format!("  {input:>10}");
        }
        if floors.is_some() {
            beside += &format!("  {:>15}  {:>9}", floor[0], floor[1]);
        }
        let row = format!("{label:<38}  {value:>18}{beside}  {note}");
        row.trim_end().to_string()
    };
    let mut lines = vec![line(
        "Figure (dB)",
        "value",
        "loop input",
        ["reference chain", "test file"],
        "note",
    )];
    for fig in FIGURES {
        let of = |all: Option<&Value>| -> Value {
            all.map_or(Value::Null, |a| a["figures"][fig.path.join(".")].clone())
        };
        let (interval, floor) = (of(rep), of(floors));
        let value = match (interval.is_null(), floor.is_null()) {
            (false, _) => print_cell(&interval),
            (true, false) => number(&floor["value_db"]),
            (true, true) => continue,
        };
        let at = if floor.is_null() { &interval } else { &floor };
        let note = match at["at_floor"].as_bool() {
            Some(true) => "at the floor",
            Some(false) => "",
            None => "floor not known",
        };
        let (reference, signal) = (
            number(&floor["reference_db"]),
            number(&floor["test_signal_db"]),
        );
        let input = level(fig).as_f64().map_or("-".into(), sacd_text);
        lines.push(line(fig.label, &value, &input, [&reference, &signal], note));
    }
    lines.push(String::new());
    if let Some(r) = rep {
        lines.push(format!(
            "Median of {} realisations +- the distance to the farthest one.",
            r["runs"]
        ));
    }
    if levels {
        lines.push("Loop input: the level in dB SACD at which the test signal reaches the modulator's loop.".into());
    }
    if let Some(db) = floors.and_then(|f| f["decoder_stop_band_db"].as_u64()) {
        lines.push(crate::decode::decoder_line(db));
    }
    if let Some(name) = floors.and_then(|f| f["reference_modulator"].as_str()) {
        lines.push(format!(
            "Test signals: DSD from the reference modulator ({name})."
        ));
    }
    if floors.is_some() {
        lines.push(format!(
            "At the floor: within {MARGIN_DB} dB of the reference chain or of the test file, or beyond. The converter may be better than the figure says."
        ));
    }
    Some(lines.join("\n"))
}

/// Why two whole results cannot be compared by their intervals: what [`gate::check_same_conditions`] says, a failed test among
/// it, or no intervals. Empty means they can.
pub fn check_comparable(old: &Value, new: &Value) -> Vec<String> {
    let mut out = gate::check_same_conditions(old, new);
    for (r, name) in [(old, "old"), (new, "new")] {
        let runs = r["metrics"]["repeatability"]["runs"].as_u64().unwrap_or(0);
        if runs < MIN_RUNS as u64 {
            out.push(format!(
                "the {name} result has no repeatability intervals (measure it with --repeat {MIN_RUNS})"
            ));
        }
    }
    out
}

/// Two results (their `metrics`) figure by figure. `better` or `worse`: the intervals do not overlap. With one of the two at the
/// floor the true difference is at least that large (`at_least`), because the floor hides how good that one is. Otherwise the
/// verdict says why nothing is marked: `not told apart`, `at the floor` (both are, the less good one with every run),
/// `floor not known`, `silent` (a noise figure is exact silence in the new result only, which is no lower noise), `too uneven` (the
/// intervals are wider than [`MAX_WIDTH_DB`]) or `not in both`.
pub fn compare(old: &Value, new: &Value) -> Vec<Value> {
    let mut rows = vec![];
    for fig in FIGURES {
        let key = fig.path.join(".");
        let a = &old["repeatability"]["figures"][&key];
        let b = &new["repeatability"]["figures"][&key];
        // a figure that neither device can have; one that only one run lost has made its result refused
        if a.is_null() && b.is_null() {
            continue;
        }
        let (mut change, mut half) = (Value::Null, Value::Null);
        let mut at_least = false;
        let noise = gate::is_noise(fig.path);
        let read = |v: &Value| {
            let (mid, half) = cell(v)?;
            let mid = if noise { noise_of(&v["mid_db"])? } else { mid };
            Some((mid, half))
        };
        let verdict = match (read(a), read(b)) {
            (Some((ma, _)), Some((mb, _))) if noise && mb < ma && mb == f64::NEG_INFINITY => {
                "silent"
            }
            (Some((ma, ha)), Some((mb, hb))) => {
                let d = if ma == mb { 0.0 } else { mb - ma };
                (change, half) = (json!(d), json!(ha + hb));
                // intervals that touch overlap; the small number is for the last bits of the sums
                let apart = d.abs() > ha + hb + 1e-9;
                let worse = match fig.better {
                    Better::Higher => d < 0.0,
                    Better::Lower => d > 0.0,
                    Better::Zero => mb.abs() > ma.abs(),
                };
                let floors = (a["at_floor"].as_bool(), b["at_floor"].as_bool());
                // the less good one of the two, when their intervals are apart
                let lesser = if worse { b } else { a };
                match floors {
                    // before the floor: silence in one run looks like a figure far beyond it
                    _ if !apart && ha + hb > MAX_WIDTH_DB => "too uneven",
                    // one good run is not enough: the whole interval of the less good one has to be there
                    (Some(true), Some(true)) if !apart || wholly_at_floor(fig.better, lesser) => {
                        "at the floor"
                    }
                    _ if !apart => "not told apart",
                    (None, _) | (_, None) => "floor not known",
                    _ => {
                        at_least = if worse { floors.0 } else { floors.1 } == Some(true);
                        if worse {
                            "worse"
                        } else {
                            "better"
                        }
                    }
                }
            }
            _ if !a.is_null() && !b.is_null() && (partly_silent(a) || partly_silent(b)) => {
                "too uneven"
            }
            _ => "not in both",
        };
        rows.push(
            json!({"label": fig.label, "key": key, "old": a, "new": b, "change_db": change,
            "change_half_db": half, "at_least": at_least, "verdict": verdict}),
        );
    }
    rows
}

/// The verdicts that leave the question open.
const NO_ANSWER: [&str; 4] = ["floor not known", "silent", "too uneven", "not in both"];

/// `Some(false)`: a figure of the new result is worse. `None`: none is, but one could not be compared, or there is none at all.
/// `Some(true)`: every figure was compared and none is worse.
pub fn verdict(rows: &[Value]) -> Option<bool> {
    let any = |v: &str| rows.iter().any(|r| r["verdict"] == v);
    if any("worse") {
        Some(false)
    } else if rows.is_empty() || NO_ANSWER.iter().any(|v| any(v)) {
        None
    } else {
        Some(true)
    }
}

pub fn format_comparison(rows: &[Value], old_name: &str, new_name: &str) -> String {
    let mut lines = vec![format!(
        "{:<38}  {:>18}  {:>18}  {:>18}  verdict",
        "Figure (dB)", old_name, new_name, "change"
    )];
    for r in rows {
        let change = match (r["change_db"].as_f64(), r["change_half_db"].as_f64()) {
            // the floor hides how good one of the two is
            (Some(d), _) if r["at_least"] == true => format!("{d:+.2} or more"),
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
    let n = |v: &str| rows.iter().filter(|r| r["verdict"] == v).count();
    lines.push(String::new());
    lines.push(format!(
        "{} figures: {} worse, {} better, {} not compared ({}).",
        rows.len(),
        n("worse"),
        n("better"),
        NO_ANSWER.iter().map(|v| n(v)).sum::<usize>(),
        NO_ANSWER.join(", ")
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
                    json!({"mid_db": m, "half_db": h, "at_floor": at, "floor_db": 144.6}),
                )
            })
            .collect();
        json!({"errors": [], "not_run": {},
            "run": {"output_rate": 44_100, "in_rate": 88_200, "source_dsd_rate": null, "profile": "quick", "tests": ["levels"]},
            "metrics": {"analysis_version": 4, "device_class": "A", "dsd_rate": 2_822_400,
                "repeatability": {"runs": 8, "figures": f}}})
    }

    /// The verdict of one figure for two devices, and of the whole comparison.
    fn judged(k: &str, a: (f64, Value), b: (f64, Value)) -> (String, bool, Option<bool>) {
        let of = |v: (f64, Value)| result(&[(k, v.0, 0.5, v.1)])["metrics"].clone();
        let rows = compare(&of(a), &of(b));
        assert_eq!(rows.len(), 1);
        let text = rows[0]["verdict"].as_str().unwrap().to_string();
        (text, rows[0]["at_least"] == true, verdict(&rows))
    }

    #[test]
    fn a_difference_is_marked_when_the_intervals_are_apart() {
        let (sinad, thd, gain) = (
            "tone_0dbsacd.sinad_db",
            "tone_0dbsacd.thd_db",
            "gain_error_db",
        );
        let (no, yes) = (json!(false), json!(true));
        let no = |x: f64| (x, no.clone());
        let yes = |x: f64| (x, yes.clone());
        for (k, a, b, want) in [
            (sinad, no(100.0), no(103.0), ("better", false, Some(true))),
            (sinad, no(103.0), no(100.0), ("worse", false, Some(false))),
            (thd, no(-100.0), no(-103.0), ("better", false, Some(true))),
            (thd, no(-103.0), no(-100.0), ("worse", false, Some(false))),
            // an error is worse when it is larger, whatever its sign
            (gain, no(0.0), no(-6.0), ("worse", false, Some(false))),
            (gain, no(-6.0), no(0.0), ("better", false, Some(true))),
            // touching intervals overlap
            (
                sinad,
                no(100.0),
                no(101.0),
                ("not told apart", false, Some(true)),
            ),
            // the floor hides how good one of them is, not that the other one is worse
            (sinad, yes(140.0), no(90.0), ("worse", true, Some(false))),
            (sinad, no(90.0), yes(140.0), ("better", true, Some(true))),
            (
                sinad,
                yes(140.0),
                yes(143.0),
                ("at the floor", false, Some(true)),
            ),
            // apart, and nobody measured the floor: no verdict is no pass
            (
                sinad,
                no(100.0),
                (140.0, Value::Null),
                ("floor not known", false, None),
            ),
        ] {
            let (text, at_least, all) = judged(k, a.clone(), b.clone());
            assert_eq!((text.as_str(), at_least, all), want, "{k} {a:?} {b:?}");
        }
    }

    /// One run at the floor does not excuse seven that are far below it. The mark `at_floor` is set for both here.
    #[test]
    fn one_good_run_does_not_hide_a_loss() {
        let of = |mid: f64, half: f64| {
            result(&[("tone_0dbsacd.sinad_db", mid, half, json!(true))])["metrics"].clone()
        };
        // the floor is 144.6 dB, so the mark begins at 138.6 dB
        let (good, uneven, near) = (of(146.0, 1.0), of(125.0, 14.0), of(140.0, 1.0));
        for (old, new, want, all) in [
            (&good, &uneven, "worse", Some(false)),
            (&uneven, &good, "better", Some(true)),
            (&good, &near, "at the floor", Some(true)),
            (&near, &good, "at the floor", Some(true)),
        ] {
            let rows = compare(old, new);
            assert_eq!(
                (rows[0]["verdict"].as_str(), verdict(&rows)),
                (Some(want), all)
            );
            assert_eq!(rows[0]["at_least"], want != "at the floor");
        }
    }

    /// Nothing compared is never a pass.
    #[test]
    fn a_missing_figure_is_no_pass() {
        let one = result(&[("tone_0dbsacd.sinad_db", 100.0, 0.5, json!(false))])["metrics"].clone();
        let none = result(&[])["metrics"].clone();
        for (a, b) in [(&one, &none), (&none, &one)] {
            let rows = compare(a, b);
            assert_eq!(rows[0]["verdict"], "not in both");
            assert_eq!(verdict(&rows), None);
        }
        assert_eq!(verdict(&compare(&none, &none)), None);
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
        assert_eq!(check_comparable(&a, &a), Vec::<String>::new());
        for (path, value) in [
            ("/metrics/repeatability/runs", json!(1)),
            ("/run/profile", json!("full")),
            ("/run/in_rate", json!(44_100)),
            ("/run/output_rate", json!(352_800)),
            ("/errors", json!(["noise (realisation 3)"])),
        ] {
            let mut b = a.clone();
            *b.pointer_mut(path).unwrap() = value;
            assert_eq!(check_comparable(&a, &b).len(), 1, "{path}");
        }
    }

    /// A decoder that goes wrong in the fifth record it gets, the noise of the second run: it ends with an error, or writes silence.
    struct Fails(ReferenceDevice, std::sync::atomic::AtomicUsize, bool);

    impl Device for Fails {
        fn name(&self) -> &str {
            "fails once"
        }
        fn dsd_rate(&self) -> u32 {
            self.0.dsd_rate()
        }
        fn klass(&self) -> DeviceClass {
            DeviceClass::A
        }
        fn dsd_to_pcm(
            &self,
            d: &crate::device::DsdOut,
            tag: &str,
            w: &mut crate::device::Work,
            c: &dyn Control,
        ) -> Result<(Vec<Vec<f64>>, u32)> {
            let n = self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let (y, fs) = self.0.dsd_to_pcm(d, tag, w, c)?;
            match (n == 4, self.2) {
                (true, true) => Err(Error::Invalid("no luck".into())),
                (true, false) => Ok((y.iter().map(|c| vec![0.0; c.len()]).collect(), fs)),
                _ => Ok((y, fs)),
            }
        }
    }

    #[test]
    fn a_device_that_goes_wrong_in_one_of_the_runs_does_not_pass() {
        let only = ["noise".to_string()];
        let measure = |fails: bool| {
            let inner = ReferenceDevice::new_class_a(2_822_400, 44_100);
            let dev = Fails(inner, Default::default(), fails);
            measure_repeated(&dev, "tiny", 44_100, Some(&only), 8, 1, &NoControl).unwrap()
        };
        let error = measure(true);
        assert_eq!(
            error["errors"],
            json!(["noise (realisation 1)", "repeatability"])
        );
        assert!(!check_comparable(&error, &error).is_empty());
        // silence is a figure, endlessly far away from the others: the interval says nothing
        let mute = measure(false);
        assert_eq!(mute["errors"], json!([]));
        let rows = compare(&mute["metrics"], &mute["metrics"]);
        println!("{}", format_comparison(&rows, "mute", "mute"));
        assert_ne!(verdict(&rows), Some(true));
    }

    /// A decoder that rounds to 24 bits gives exact silence for dithered silence: in every run that is a figure.
    #[test]
    fn exact_silence_has_an_interval() {
        let inf = f64::NEG_INFINITY;
        assert_eq!(interval(&[inf; 8]), Some((inf, 0.0)));
        assert_eq!(
            interval(&[inf, -140.0, -140.0]),
            Some((-140.0, f64::INFINITY))
        );
        let of = |mid: Value, half: Value| {
            json!({"repeatability": {"figures": {"noise.unweighted_dbfs":
                {"mid_db": mid, "half_db": half, "floor_db": -170.0, "at_floor": false}}}})
        };
        let silent = of(json!("-inf"), json!(0.0));
        let noisy = of(json!(-140.0), json!(0.1));
        let partly = of(json!(-140.0), Value::Null);
        let old_form = of(json!(-2997.1), json!(0.1));
        let verdict = |a: &Value, b: &Value| {
            let rows = compare(a, b);
            println!("{}", format_comparison(&rows, "old", "new"));
            rows[0]["verdict"].clone()
        };
        assert_eq!(verdict(&silent, &silent), "not told apart");
        assert_eq!(verdict(&silent, &noisy), "worse");
        // a converter that mutes its output is not a quieter one, and the question stays open
        assert_eq!(verdict(&noisy, &silent), "silent");
        assert_eq!(super::verdict(&compare(&noisy, &silent)), None);
        assert_eq!(verdict(&noisy, &old_form), "silent");
        assert_eq!(verdict(&old_form, &silent), "not told apart");
        assert_eq!(verdict(&noisy, &partly), "too uneven");
    }

    #[test]
    fn repeating_nothing_is_refused() {
        let dev = ReferenceDevice::new_class_a(2_822_400, 44_100);
        let only = ["polarity".to_string()];
        let r = measure_repeated(&dev, "tiny", 44_100, Some(&only), 8, 1, &NoControl);
        assert!(r.unwrap_err().to_string().contains("none of these tests"));
    }

    #[test]
    fn too_few_realisations_are_refused() {
        let dev = ReferenceDevice::new(2_822_400);
        for runs in [0, 2, 7] {
            let r = measure_repeated(&dev, "tiny", 44_100, None, runs, 1, &NoControl);
            assert!(matches!(r, Err(Error::Invalid(_))), "{runs}");
        }
    }
}

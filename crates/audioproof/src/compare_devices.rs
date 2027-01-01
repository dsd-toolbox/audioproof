//! Many converters, one table: every converter gets the same test signals, and the built-in one of its class, measured the same
//! way, stands beside it as the floor of the method.
//!
//! Only converters of one class at one DSD rate can be compared, so the rows come in groups. Every figure is referred to the level
//! of the input (see [`crate::measure::Chain::run`]): a converter that turns the level down does not look better or worse for it,
//! and what it does to the level has a column of its own.

use crate::control::{CancelOnly, Control};
use crate::converter::{Converter, Program, SPEED_RUNS, SPEED_SECONDS};
use crate::decoders::versions;
use crate::device::{Device, DeviceClass, ReferenceDevice};
use crate::error::{Error, Result};
use crate::floor::MARGIN_DB;
use crate::levels::{db_of, db_value, noise_of};
use crate::measure::{check_dsd_rates, Profile};
use crate::repeat::Part;
use crate::stereo;
use crate::wav::Subtype;
use serde_json::{json, Map, Value};
use std::cmp::Ordering;

/// One row to be: a converter at one DSD rate.
pub struct Entry {
    pub name: String,
    /// What the converter calls its version, for the result.
    pub version: Option<String>,
    pub converter: Converter,
    /// PCM rate of the test signals: what a class B converter reads.
    pub in_rate: u32,
    /// 1 or 2. A converter that takes stereo only is measured with 2 in any case.
    pub channels: u32,
}

/// How everything is measured.
pub struct Settings<'a> {
    pub profile: &'a str,
    /// 1, or the number of realisations for intervals ([`crate::repeat`]).
    pub repeat: usize,
    pub jobs: usize,
    /// One of [`SORT_KEYS`].
    pub sort: &'a str,
}

struct Column {
    key: &'static str,
    title: &'static str,
    /// Where the figure is in the metrics: the first that is there.
    paths: &'static [&'static [&'static str]],
    higher: bool,
    /// A row without it is not complete.
    needed: bool,
}

const FIGURES: [Column; 6] = [
    Column {
        key: "sinad",
        title: "SINAD (dB)",
        paths: &[&["tone_0dbsacd", "sinad_db"]],
        higher: true,
        needed: true,
    },
    Column {
        key: "thd",
        title: "THD (dB)",
        paths: &[&["tone_0dbsacd", "thd_db"]],
        higher: false,
        needed: true,
    },
    Column {
        key: "dr",
        title: "DR(A) (dB)",
        paths: &[&["dynamic_range", "dr_a_db"]],
        higher: true,
        needed: true,
    },
    Column {
        key: "noise",
        title: "Noise(A) (dBFS)",
        paths: &[&["noise", "a_weighted_dbfs"]],
        higher: false,
        needed: true,
    },
    Column {
        key: "imd",
        title: "IMD (dB)",
        paths: &[&["imd_ccif", "imd_db"]],
        higher: false,
        needed: true,
    },
    // aliases of a decoder, images of a modulator; there are none to see at an output rate of 352.8 kHz or for class C
    Column {
        key: "images",
        title: "Images (dB)",
        paths: &[
            &["alias_tones", "worst_image_db"],
            &["image_rejection", "worst_image_db"],
        ],
        higher: false,
        needed: false,
    },
];

/// The tests that give [`FIGURES`].
const TESTS: [&str; 5] = ["levels", "noise", "imd", "alias_tones", "image_rejection"];

/// What the rows of a group can be sorted by, best first.
pub const SORT_KEYS: [&str; 8] = [
    "sinad", "thd", "dr", "noise", "imd", "images", "speed", "memory",
];

/// Name of a floor row.
const FLOOR: &str = "floor of the method";

/// What can be compared: class, DSD rate, and the rate class C writes.
type Group = (&'static str, u32, Option<u32>);

fn group(c: &Converter) -> Group {
    (c.klass().as_str(), c.dsd_rate(), c.target_rate())
}

/// The built-in converter that gets the same files.
fn floor_for(e: &Entry) -> Converter {
    let (rate, c) = (e.converter.dsd_rate(), &e.converter);
    let device = match c.klass() {
        DeviceClass::A => ReferenceDevice::new_class_a(rate, 352_800),
        DeviceClass::B => ReferenceDevice::new(rate),
        DeviceClass::C => ReferenceDevice::new_class_c(rate, c.target_rate().unwrap_or(rate)),
    };
    Converter::new(Program::BuiltIn(device)).with_format(c.format())
}

fn khz(rate: f64) -> String {
    format!("{} kHz", rate / 1000.0)
}

fn dsd(rate: u64) -> String {
    match rate % 44_100 {
        0 => format!("DSD{}", rate / 44_100),
        _ => format!("{rate} Hz"),
    }
}

/// The files the converter reads.
fn reads(c: &Converter, in_rate: u32) -> String {
    match c.klass() {
        DeviceClass::B => format!("{} {}", khz(in_rate as f64), c.format().name()),
        DeviceClass::A if c.reads_dff() => "DSDIFF".into(),
        _ => "DSF".into(),
    }
}

/// The files the converter wrote, for class A.
fn writes(metrics: &Value) -> Value {
    let f = &metrics["output_format"];
    match (f["rate"].as_f64(), f["bits"].as_u64(), f["kind"].as_str()) {
        (Some(rate), Some(bits), Some(kind)) => json!(format!("{} {bits}-bit {kind}", khz(rate))),
        _ => Value::Null,
    }
}

/// A figure with its half width, when it was measured over several realisations.
fn figure(metrics: &Value, c: &Column) -> Option<(f64, Option<f64>)> {
    c.paths.iter().find_map(|path| {
        let interval = &metrics["repeatability"]["figures"][path.join(".")];
        if let (Some(mid), Some(half)) = (db_of(&interval["mid_db"]), interval["half_db"].as_f64())
        {
            return Some((mid, Some(half)));
        }
        let v = db_of(path.iter().try_fold(metrics, |v, k| v.get(k))?)?;
        (v < f64::INFINITY).then_some((v, None))
    })
}

/// Measure one converter. A failure is in `problems` of the row; only a cancel is an error.
fn measure(
    name: &str,
    version: Option<&str>,
    c: &Converter,
    in_rate: u32,
    channels: u32,
    s: &Settings,
    ctl: &dyn Control,
) -> Result<Value> {
    let only = TESTS.map(String::from);
    let run = |channels| {
        stereo::measure(
            c,
            s.profile,
            in_rate,
            Some(&only),
            s.repeat,
            s.jobs,
            channels,
            ctl,
        )
    };
    let mut channels = channels;
    let mut result = run(channels);
    if matches!(result, Err(Error::StereoOnly(_))) {
        channels = 2;
        result = run(channels);
    }
    let mut problems: Vec<String> = vec![];
    let result = match result {
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(e) => {
            problems.push(e.to_string());
            Value::Null
        }
        Ok(r) => r,
    };
    // one cause, such as a program that does not start, fails every test in the same words
    let failed = result["errors"].as_array().into_iter().flatten();
    for test in failed.filter_map(Value::as_str) {
        let why = result["not_run"][test].as_str().unwrap_or("a test failed");
        let why = why.strip_prefix("failed: ").unwrap_or(why);
        if !problems.iter().any(|p| p == why) {
            problems.push(why.into());
        }
    }
    let metrics = &result["metrics"];
    let (mut figures, mut halves) = (Map::new(), Map::new());
    for col in &FIGURES {
        let found = figure(metrics, col);
        if found.is_none() && col.needed && problems.is_empty() {
            problems.push(format!("no figure for {}", col.title));
        }
        figures.insert(col.key.into(), json!(found.map(|f| db_value(f.0))));
        halves.insert(col.key.into(), json!(found.and_then(|f| f.1)));
    }
    let mut speed = Value::Null;
    if problems.is_empty() {
        // by itself, when no test runs
        match c.speed(channels, in_rate, &CancelOnly(ctl)) {
            Ok(v) => speed = json!(v),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => problems.push(format!("time and memory: {e}")),
        }
    }
    let container = c
        .container()
        .map(|c| json!({"image": c.image(), "id": c.id()}));
    let (class, dsd_rate, target_rate) = group(c);
    Ok(json!({
        "name": name,
        "version": version,
        "class": class,
        "dsd_rate": dsd_rate,
        "target_rate": target_rate,
        "in_rate": in_rate,
        "input_format": (c.klass() == DeviceClass::B).then(|| c.format().name()),
        "reads": reads(c, in_rate),
        "writes": writes(metrics),
        "channels": channels,
        "container": container,
        "level_db": metrics["level"]["measured_db"],
        "figures": figures,
        "half_db": halves,
        "speed": speed,
        "problems": problems,
    }))
}

/// The figure a row is ranked by. Silence is no noise level: a converter that mutes its output has none.
fn sort_value(row: &Value, key: &str) -> Option<f64> {
    match key {
        "speed" => row["speed"]["times_real_time"].as_f64(),
        "memory" => row["speed"]["peak_memory_mib"].as_f64(),
        "noise" => noise_of(&row["figures"][key]).filter(|v| *v > f64::NEG_INFINITY),
        _ => db_of(&row["figures"][key]),
    }
}

/// Best first; a row without the figure, or with a silent noise, comes last.
fn order(a: &Value, b: &Value, key: &str) -> Ordering {
    let higher = key == "speed" || FIGURES.iter().any(|c| c.key == key && c.higher);
    let by_figure = match (sort_value(a, key), sort_value(b, key)) {
        (Some(x), Some(y)) if higher => y.total_cmp(&x),
        (Some(x), Some(y)) => x.total_cmp(&y),
        (x, y) => y.is_some().cmp(&x.is_some()),
    };
    by_figure.then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
}

/// The figures of `row` within [`MARGIN_DB`] of the floor or beyond it: they say more about the method than about the converter.
fn at_floor(row: &Value, floor: &Value) -> Vec<&'static str> {
    let near = |c: &&Column| match (sort_value(row, c.key), sort_value(floor, c.key)) {
        (Some(v), Some(f)) if c.higher => v >= f - MARGIN_DB,
        (Some(v), Some(f)) => v <= f + MARGIN_DB,
        _ => false,
    };
    FIGURES.iter().filter(near).map(|c| c.key).collect()
}

/// Measure every converter and the floor for each kind of file they read. The answer has `rows`, grouped by class and DSD rate and
/// sorted within a group, with the floor (`floor` is true) at its end, and `complete`: every row has its figures.
pub fn run(entries: &[Entry], s: &Settings, ctl: &dyn Control) -> Result<Value> {
    if entries.is_empty() {
        return Err(Error::Invalid("there is no converter to compare".into()));
    }
    if Profile::named(s.profile).is_none() {
        return Err(Error::Invalid(format!("unknown profile {}", s.profile)));
    }
    if !SORT_KEYS.contains(&s.sort) {
        return Err(Error::Invalid(format!(
            "the table cannot be sorted by {:?}: use one of {}",
            s.sort,
            SORT_KEYS.join(", ")
        )));
    }
    for e in entries {
        check_dsd_rates(&e.converter)?;
        if e.converter.source_dsd_rate().is_some() {
            return Err(Error::Invalid(format!(
                "{}: a converter from DSD to DSD is compared as class C",
                e.name
            )));
        }
    }
    // one floor for each kind of file
    type Files = (Group, u32, Subtype);
    let files = |e: &Entry| -> Files { (group(&e.converter), e.in_rate, e.converter.format()) };
    let mut floors: Vec<(Files, Converter)> = vec![];
    for e in entries {
        if !floors.iter().any(|f| f.0 == files(e)) {
            floors.push((files(e), floor_for(e)));
        }
    }
    let runs = floors.len() + entries.len();
    let part = |run: usize| Part {
        inner: ctl,
        run,
        runs,
    };
    let mut floor_rows: Vec<(Files, Value)> = vec![];
    for (i, (f, c)) in floors.iter().enumerate() {
        let mut row = measure(FLOOR, None, c, f.1, 1, s, &part(i))?;
        row["floor"] = json!(true);
        row["at_floor"] = json!([]);
        floor_rows.push((*f, row));
    }
    let mut rows: Vec<(Group, Value)> = vec![];
    for (i, e) in entries.iter().enumerate() {
        let part = part(floors.len() + i);
        let version = e.version.as_deref();
        let c = &e.converter;
        let mut row = measure(&e.name, version, c, e.in_rate, e.channels, s, &part)?;
        let floor = floor_rows.iter().find(|f| f.0 == files(e));
        row["floor"] = json!(false);
        row["at_floor"] = json!(floor.map_or(vec![], |f| at_floor(&row, &f.1)));
        // each in its place: a sort of its own for so few would be 7 kB of program
        let group = group(c);
        let before = |r: &(Group, Value)| {
            let by_group = r.0.cmp(&group);
            by_group.then_with(|| order(&r.1, &row, s.sort)).is_le()
        };
        rows.insert(rows.partition_point(before), (group, row));
    }
    let mut groups: Vec<Group> = rows.iter().map(|r| r.0).collect();
    groups.dedup();
    let mut all: Vec<Value> = vec![];
    for g in groups {
        all.extend(rows.iter().filter(|r| r.0 == g).map(|r| r.1.clone()));
        let own = floor_rows.iter().filter(|f| f.0 .0 == g);
        all.extend(own.map(|f| f.1.clone()));
    }
    let complete = all
        .iter()
        .all(|r| r["problems"].as_array().is_some_and(Vec::is_empty));
    ctl.progress(1.0, "Finished");
    Ok(json!({
        "versions": versions(),
        "profile": s.profile,
        "repeat": s.repeat,
        "sorted_by": s.sort,
        "speed_test": {"seconds_of_sound": SPEED_SECONDS, "runs": SPEED_RUNS},
        "rows": all,
        "complete": complete,
    }))
}

fn rows_of(r: &Value) -> impl Iterator<Item = &Value> {
    r["rows"].as_array().into_iter().flatten()
}

fn texts(v: &Value) -> Vec<&str> {
    let list = v.as_array().into_iter().flatten();
    list.filter_map(Value::as_str).collect()
}

/// A text in a cell of a Markdown table.
fn in_cell(s: &str) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.replace('\\', "\\\\").replace('|', "\\|")
}

fn number(v: Option<f64>, digits: usize) -> String {
    match v {
        // a tiny negative number would print as -0.00
        Some(v) if v.abs() < 0.5 * 10f64.powi(-(digits as i32)) => format!("{:.digits$}", 0.0),
        Some(v) => format!("{v:.digits$}"),
        None => "-".into(),
    }
}

/// The answer of [`run`] as a Markdown table, with what it needs to be read below it.
pub fn markdown(r: &Value) -> String {
    let mut heads = vec!["Converter", "Class", "DSD", "Reads", "Writes", "Level (dB)"];
    heads.extend(FIGURES.iter().map(|c| c.title));
    heads.extend(["Speed (x real time)", "Memory (MiB)"]);
    let mut s = format!("| {} |\n|", heads.join(" | "));
    for i in 0..heads.len() {
        s += if i < 5 { "---|" } else { "---:|" };
    }
    s.push('\n');
    for row in rows_of(r) {
        let text = |k: &str| in_cell(row[k].as_str().unwrap_or("-"));
        let rate = |k: &str| row[k].as_u64().map(dsd);
        let near = texts(&row["at_floor"]);
        let mut reads = text("reads");
        if row["channels"] == 2 {
            reads += ", stereo";
        }
        let mut cells = vec![
            text("name"),
            text("class"),
            match (rate("dsd_rate"), rate("target_rate")) {
                (Some(from), Some(to)) => format!("{from} to {to}"),
                (from, _) => from.unwrap_or_default(),
            },
            reads,
            text("writes"),
            number(row["level_db"].as_f64(), 2),
        ];
        for c in &FIGURES {
            let mut cell = number(db_of(&row["figures"][c.key]), 1);
            if let Some(half) = row["half_db"][c.key].as_f64() {
                cell += &format!(" +- {}", number(Some(half), 1));
            }
            if near.contains(&c.key) {
                cell += " \\*";
            }
            cells.push(cell);
        }
        cells.push(number(row["speed"]["times_real_time"].as_f64(), 1));
        cells.push(number(row["speed"]["peak_memory_mib"].as_f64(), 0));
        s += &format!("| {} |\n", cells.join(" | "));
    }
    s += &format!(
        "\nSorted by {} within each class and DSD rate, best first. Every figure is referred to the level of the input; \
         Level is what the converter does to it.\n",
        r["sorted_by"].as_str().unwrap_or("")
    );
    if rows_of(r).any(|r| !texts(&r["at_floor"]).is_empty()) {
        s += &format!("\n\\* Within {MARGIN_DB} dB of the floor of the method or beyond it: the converter may be better than this.\n");
    }
    if rows_of(r).any(|r| noise_of(&r["figures"]["noise"]) == Some(f64::NEG_INFINITY)) {
        s += "\nA noise of -inf is exact silence: the converter gave no noise to read, so it is not ranked as the lowest.\n";
    }
    if rows_of(r).any(|r| !r["container"].is_null() && !r["speed"].is_null()) {
        s += "\nThe time of a converter in a container includes the start of the container.\n";
    }
    for row in rows_of(r) {
        for p in texts(&row["problems"]) {
            let name = in_cell(row["name"].as_str().unwrap_or(""));
            s += &format!("\nNOT COMPLETE: {name}: {}\n", in_cell(p));
        }
    }
    s
}

/// One field of a CSV file.
fn field(s: &str) -> String {
    match s.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", s.replace('"', "\"\"")),
        false => s.into(),
    }
}

/// The answer of [`run`] as CSV, with a head line. An empty field is a figure that is not there.
pub fn csv(r: &Value) -> String {
    let mut heads: Vec<String> = [
        "name",
        "floor",
        "class",
        "dsd_rate",
        "target_rate",
        "reads",
        "writes",
        "channels",
        "level_db",
    ]
    .map(String::from)
    .into();
    for c in &FIGURES {
        heads.extend([format!("{}_db", c.key), format!("{}_half_db", c.key)]);
    }
    heads.extend(
        [
            "times_real_time",
            "peak_memory_mib",
            "container",
            "at_floor",
            "problems",
        ]
        .map(String::from),
    );
    let mut s = heads.join(",") + "\n";
    let plain = |v: &Value| match v {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        v => v.to_string(),
    };
    for row in rows_of(r) {
        let mut cells: Vec<String> = [
            "name",
            "floor",
            "class",
            "dsd_rate",
            "target_rate",
            "reads",
            "writes",
            "channels",
            "level_db",
        ]
        .map(|k| plain(&row[k]))
        .into();
        for c in &FIGURES {
            cells.push(plain(&row["figures"][c.key]));
            cells.push(plain(&row["half_db"][c.key]));
        }
        cells.push(plain(&row["speed"]["times_real_time"]));
        cells.push(plain(&row["speed"]["peak_memory_mib"]));
        cells.push(plain(&row["container"]["image"]));
        cells.push(texts(&row["at_floor"]).join(" "));
        cells.push(texts(&row["problems"]).join("; "));
        let cells: Vec<String> = cells.iter().map(|c| field(c)).collect();
        s += &(cells.join(",") + "\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, sinad: Option<f64>, speed: Option<f64>) -> Value {
        json!({"name": name, "class": "A", "dsd_rate": 2_822_400, "target_rate": null, "reads": "DSF", "writes": null,
            "channels": 1, "level_db": -6.0206, "figures": {"sinad": sinad, "thd": -150.0}, "half_db": {},
            "speed": {"times_real_time": speed}, "container": null, "floor": false, "at_floor": [], "problems": []})
    }

    #[test]
    fn the_best_comes_first_and_a_missing_figure_last() {
        let mut rows = [
            row("none", None, None),
            row("b", Some(100.0), Some(2.0)),
            row("a", Some(100.0), Some(9.0)),
            row("best", Some(120.0), Some(1.0)),
        ];
        let names = |r: &[Value]| r.iter().map(|r| r["name"].clone()).collect::<Vec<_>>();
        rows.sort_by(|a, b| order(a, b, "sinad"));
        assert_eq!(names(&rows), ["best", "a", "b", "none"]);
        rows.sort_by(|a, b| order(a, b, "speed"));
        assert_eq!(names(&rows), ["a", "b", "best", "none"]);
        // for memory and distortion less is better
        let mut two = [row("x", None, None), row("y", None, None)];
        two[0]["figures"]["thd"] = json!(-100.0);
        two.sort_by(|a, b| order(a, b, "thd"));
        assert_eq!(names(&two), ["y", "x"]);
    }

    /// Silence is no noise level: a converter that mutes its output does not rank first for noise.
    #[test]
    fn a_muted_output_does_not_rank_first_for_noise() {
        let column = FIGURES.iter().find(|c| c.key == "noise").unwrap();
        let measured = |name: &str, x: &[f64]| {
            let bands = [(20.0, 20000.0)];
            let noise = crate::analyse::noise_floor(x, 176_400.0, 1 << 14, 4, &bands).0;
            let found = figure(&json!({"noise": noise}), column);
            let mut r = row(name, None, None);
            r["figures"]["noise"] = json!(found.map(|f| crate::levels::db_value(f.0)));
            r
        };
        let hiss: Vec<f64> = (0..1 << 17)
            .map(|k| 1e-8 * ((k as f64 * 12.9898).sin() * 43758.5453).fract())
            .collect();
        let mut rows = [
            measured("muted", &vec![0.0; 1 << 17]),
            measured("honest", &hiss),
        ];
        rows.sort_by(|a, b| order(a, b, "noise"));
        assert_eq!(rows[0]["name"], "honest", "{rows:?}");
    }

    #[test]
    fn a_figure_near_the_floor_is_marked() {
        let floor = row("floor", Some(140.0), None);
        assert_eq!(
            at_floor(&row("a", Some(134.5), None), &floor),
            ["sinad", "thd"]
        );
        let mut far = row("a", Some(133.0), None);
        far["figures"]["thd"] = json!(-143.0);
        assert!(at_floor(&far, &floor).is_empty());
        // silence is not a noise near the floor or beyond it
        let mut quiet = floor.clone();
        quiet["figures"]["noise"] = json!(-150.0);
        far["figures"]["noise"] = json!(-151.0);
        assert_eq!(at_floor(&far, &quiet), ["noise"]);
        far["figures"]["noise"] = json!("-inf");
        assert!(at_floor(&far, &quiet).is_empty());
        let table = |row: &Value| markdown(&json!({"rows": [row], "sorted_by": "noise"}));
        assert!(table(&far).contains("exact silence"));
        assert!(!table(&quiet).contains("exact silence"));
    }

    #[test]
    fn a_name_cannot_break_the_table() {
        let mut odd = row("a|b\n\"c\", d", Some(100.0), None);
        odd["problems"] = json!(["it, broke"]);
        odd["at_floor"] = json!(["sinad"]);
        let r = json!({"rows": [odd], "sorted_by": "sinad"});
        let md = markdown(&r);
        let lines: Vec<&str> = md.lines().take(3).collect();
        let columns = |l: &str| l.replace("\\|", "").matches('|').count();
        assert_eq!(columns(lines[0]), columns(lines[1]), "{md}");
        assert_eq!(columns(lines[0]), columns(lines[2]), "{md}");
        assert!(lines[2].contains("100.0 \\*") && lines[2].contains("-6.02"));
        assert!(md.contains("NOT COMPLETE"), "{md}");
        let csv = csv(&r);
        assert!(csv.contains("\"a|b\n\"\"c\"\", d\",false,A,"), "{csv}");
        assert!(csv.trim_end().ends_with(",sinad,\"it, broke\""), "{csv}");
    }
}

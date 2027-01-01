//! `listener`: how good a changed sound seems to a listener who knows the original, beside what is measured.
//!
//! The audio mode of ViSQOL, with the feature `visqol`, and the 2f model for separated voices, by the program `seabass`, which is
//! started like any other outside program, learned from listening tests with lossy codecs and separated sources. Bleedless and
//! Fullness say what was added to a separated voice and what is missing. None of them says anything at the level of a good
//! converter, and no verdict of this program uses them.

use crate::control::Control;
use crate::device::{run_words, split_command, Work};
use crate::error::{Error, Result};
use crate::fileanalysis::round2;
use crate::identical::load_with_rate;
use crate::memory::{peak_kib, Gate};
use crate::nulltest::{self, ArrayTrack};
use crate::split::split;
use crate::wav::{write_wav, Subtype};
use dsd_signal::resample::{default_filter, resample_poly};
use serde_json::{json, Value};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the scores are not, in one sentence. Every report has it.
pub const NOTE: &str = "The scores were made for lossy codecs and separated voices: they do not replace a measurement and say nothing about a good converter.";
/// Said under every report in which a sound has no score of the 2f model.
const NO_TWO_F: &str = "For a separated voice use the 2f model (--seabass): ViSQOL does not notice music that is left in, so it cannot be the only limit there.";
/// What Seabass needs: bytes of one of its two files, and KiB. Measured on 31 December 2026 with 10, 30 and 60 s of stereo: 584, 661
/// and 820 MB. Most of it is the compiler that it starts with.
const SEABASS_NEEDS: &[(u64, u64)] = &[
    (3_840_000, 600 << 10),
    (11_520_000, 680 << 10),
    (23_040_000, 840 << 10),
];
/// The rate both models work at.
const RATE: u32 = 48_000;
/// The rates a file may have. The conversion to 48 kHz takes memory by the rate that the file states, so a damaged header could
/// ask for hundreds of gigabytes.
pub const RATES: RangeInclusive<u32> = 8_000..=768_000;
/// Said beside a score of the 2f model for which no delay was measured.
const UNKNOWN_DELAY: &str =
    "the delay is not known and was not taken away, which can cost many points";
/// The largest change of speed ViSQOL gives a score for. Measured on 31 December 2026 with five pieces of music that were
/// stretched and not damaged: at 2 % the score is up to 0.24 too low, at 6 % up to 0.64, and when the pitch moves with the speed
/// up to 1.2.
pub const MAX_SPEED_CHANGE: f64 = 0.025;
/// The largest difference in length the 2f model, Bleedless and Fullness give a score for, in seconds. They compare frame by frame. For the 2f model 0.1 % of speed or a
/// delay of 5 ms cost an undamaged sound 30 to 47 of its 100 points.
pub const MAX_LENGTH_DIFFERENCE: f64 = 0.005;

/// Score `changed` against `reference` (WAV, AIFF or FLAC, with a rate in [`RATES`]). `seabass` is the command of the 2f model;
/// without it that score is left out. A score that cannot be given has a `reason` in its place.
pub fn compare(
    reference: &Path,
    changed: &Path,
    seabass: Option<&str>,
    ctl: &dyn Control,
) -> Result<Value> {
    score(reference, changed, seabass, &Mutex::new(()), None, ctl)
}

/// [`compare`], also beside others: they share `turn` and `memory`. What this program does itself is done for one sound at a time,
/// because ViSQOL takes much memory and little time. Seabass runs beside that, as far as `memory` allows.
fn score(
    reference: &Path,
    changed: &Path,
    seabass: Option<&str>,
    turn: &Mutex<()>,
    memory: Option<&Arc<Gate>>,
    ctl: &dyn Control,
) -> Result<Value> {
    let mine = turn.lock().unwrap();
    if ctl.cancelled() {
        return Err(Error::Cancelled);
    }
    let (mut r, mut c) = (track(reference, ctl)?, track(changed, ctl)?);
    if r.data.iter().flatten().all(|&v| v == 0.0) {
        return Err(Error::Invalid("the original is silent".into()));
    }
    let about =
        |t: &ArrayTrack| json!({"rate": t.rate, "channels": t.channels(), "seconds": seconds(t)});
    let mut out = json!({"reference": about(&r), "changed": about(&c)});
    if r.rate != c.rate {
        // the null test needs one rate
        (r, c) = (at_rate(r), at_rate(c));
    }
    out["measured"] = measured(&r, &c);
    if ctl.cancelled() {
        return Err(Error::Cancelled);
    }
    let delay_us = out["measured"]["delay_us"].as_f64();
    out["split"] = or_reason(added_and_missing(&r, &c, delay_us, ctl))?;
    let (r, c) = (at_rate(r), at_rate(c));
    out["visqol"] = or_reason(visqol(&r, &c, ctl))?;
    if let Some(command) = seabass {
        let pair = Pair::write(&r, c, delay_us);
        drop(r);
        drop(mine);
        out["two_f"] = or_reason(pair.and_then(|p| two_f(command, p, memory, ctl)))?;
    }
    Ok(out)
}

/// Hands on a cancel, and stops the other sounds when one has failed.
struct Stop<'a> {
    ctl: &'a dyn Control,
    failed: AtomicBool,
}

impl Control for Stop<'_> {
    fn cancelled(&self) -> bool {
        self.failed.load(Ordering::Relaxed) || self.ctl.cancelled()
    }
}

/// The result of [`compare`] for each of `changed`, in their order, with Seabass running for up to `jobs` of them at a time. The
/// second value is how many ran at a time when the memory allowed fewer.
fn score_all(
    reference: &Path,
    changed: &[&Path],
    seabass: Option<&str>,
    jobs: usize,
    ctl: &dyn Control,
) -> Result<(Vec<Value>, Option<usize>)> {
    let gate = Arc::new(Gate::expecting(SEABASS_NEEDS));
    let workers = gate.workers(jobs);
    let memory = (workers > 1).then_some(&gate);
    let (next, done, turn) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(()));
    let stop = Stop {
        ctl,
        failed: AtomicBool::new(false),
    };
    let results: Mutex<Vec<Option<Result<Value>>>> =
        Mutex::new(changed.iter().map(|_| None).collect());
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(path) = changed.get(i) else { break };
        let r = score(reference, path, seabass, &turn, memory, &stop);
        if r.is_err() {
            stop.failed.store(true, Ordering::Relaxed);
        }
        results.lock().unwrap()[i] = Some(r);
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        ctl.progress(n as f64 / changed.len() as f64, "scores");
    };
    ctl.progress(0.0, "scores");
    std::thread::scope(|s| {
        for _ in 1..workers {
            s.spawn(work);
        }
        work();
    });
    let (mut all, mut cancelled) = (vec![], false);
    for (path, r) in changed.iter().zip(results.into_inner().unwrap()) {
        match r {
            Some(Ok(v)) => all.push(v),
            // stopped because another one failed, which is the one to name
            Some(Err(Error::Cancelled)) | None => cancelled = true,
            Some(Err(e)) => return Err(Error::Invalid(format!("{}: {e}", path.display()))),
        }
    }
    if cancelled {
        return Err(Error::Cancelled);
    }
    let fewer = (workers < jobs).then_some(workers);
    Ok((all, gate.held_back(jobs).or(fewer)))
}

/// The least that a sound has to reach. `None`: not asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    /// ViSQOL, 1 to [`BEST_VISQOL`].
    pub visqol: Option<f64>,
    /// The 2f model, 0 to 100.
    pub two_f: Option<f64>,
}

/// What ViSQOL gives a sound against itself, rounded down. No sound reaches more.
pub const BEST_VISQOL: f64 = 4.73;

/// [`compare`] for one or more changed sounds of the same original, the best first: by the 2f model when `seabass` is given, else by
/// ViSQOL, and without that score at the end. With a limit each sound gets `exceeded`, the limits it missed in words, and `pass`,
/// and so does the whole in `pass`. A score that is not there misses its limit. Seabass runs for up to `jobs` sounds at a time, or
/// fewer when the memory does not allow it: `jobs` in the result then has both numbers. The scores do not depend on it.
pub fn rank(
    reference: &Path,
    changed: &[&Path],
    seabass: Option<&str>,
    limits: &Limits,
    jobs: usize,
    ctl: &dyn Control,
) -> Result<Value> {
    let asked = [
        ("visqol", "ViSQOL", limits.visqol, BEST_VISQOL),
        ("two_f", "the 2f model", limits.two_f, 100.0),
    ];
    for (_, name, limit, most) in asked {
        if limit.is_some_and(|l| !(0.0..=most).contains(&l)) {
            return Err(Error::Invalid(format!(
                "a limit for {name} is a number up to {most}"
            )));
        }
    }
    let judged = asked.iter().any(|a| a.2.is_some());
    // without Seabass there is nothing that runs beside another
    let most = if seabass.is_some() { changed.len() } else { 1 };
    let jobs = jobs.min(most).max(1);
    let (mut all, at_once) = score_all(reference, changed, seabass, jobs, ctl)?;
    for (one, path) in all.iter_mut().zip(changed) {
        one["file"] = json!(path.to_string_lossy());
        if judged {
            let missed: Vec<String> = asked
                .iter()
                .filter_map(|(key, name, limit, _)| {
                    let limit = (*limit)?;
                    match one[*key]["score"].as_f64() {
                        Some(s) if s >= limit => None,
                        Some(s) => Some(format!("{name} gives {s:.3}, at least {limit} is asked")),
                        None => Some(format!("{name} gives no score, at least {limit} is asked")),
                    }
                })
                .collect();
            one["pass"] = json!(missed.is_empty());
            one["exceeded"] = json!(missed);
        }
    }
    let by = if seabass.is_some() { "two_f" } else { "visqol" };
    let score = |v: &Value| v[by]["score"].as_f64().unwrap_or(f64::NEG_INFINITY);
    // each in its place: a sort of its own for so few would be 7 kB of program
    let mut ranked: Vec<Value> = vec![];
    for one in all {
        let at = ranked.partition_point(|r| score(r) >= score(&one));
        ranked.insert(at, one);
    }
    let all = ranked;
    let mut out = json!({"reference": reference.to_string_lossy(), "note": NOTE, "sorted_by": by});
    if judged {
        out["limits"] = json!({"visqol": limits.visqol, "two_f": limits.two_f});
        out["pass"] = json!(all.iter().all(|v| v["pass"] == true));
    }
    if let Some(n) = at_once {
        out["jobs"] = json!({"asked": jobs, "at_once": n});
    }
    out["sounds"] = json!(all);
    Ok(out)
}

/// Did a sound of a result of [`rank`] get a score?
pub fn scored(v: &Value) -> bool {
    let of = |s: &Value| {
        s["visqol"]["score"].is_number()
            || s["two_f"]["score"].is_number()
            || s["split"]["bleedless"].is_number()
    };
    v["sounds"].as_array().is_some_and(|a| a.iter().any(of))
}

fn track(path: &Path, ctl: &dyn Control) -> Result<ArrayTrack> {
    let (data, rate) = load_with_rate(path, RATES, ctl)?;
    Ok(ArrayTrack { data, rate })
}

fn seconds(t: &ArrayTrack) -> f64 {
    t.length() as f64 / t.rate as f64
}

fn or_reason(r: Result<Value>) -> Result<Value> {
    match r {
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(e) => Ok(json!({"reason": e.to_string()})),
        ok => ok,
    }
}

/// Delay, gain and null depth, as the null test gives them.
fn measured(r: &ArrayTrack, c: &ArrayTrack) -> Value {
    let result = nulltest::compare(r, c, &nulltest::NullOptions::default(), None);
    match result {
        Err(e) => json!({"reason": e.to_string()}),
        Ok(n) if n["trust"]["untrustworthy"] == true => json!({"reason": n["trust"]["reason"]}),
        Ok(n) => {
            let of = |ch: &&Value| ch["channel"] == n["verdict"]["channel"];
            let worst = n["channels"].as_array().and_then(|a| a.iter().find(of));
            let get = |k: &str| worst.map_or(Value::Null, |w| w[k].clone());
            json!({"null_depth_db": n["verdict"]["depth_db"], "gain_db": get("gain_db"), "delay_us": get("delay_us")})
        }
    }
}

fn at_rate(t: ArrayTrack) -> ArrayTrack {
    if t.rate == RATE {
        return t;
    }
    let (up, down, h) = default_filter(RATE as usize, t.rate as usize);
    let new = |x: &Vec<f64>| resample_poly(x, up, down, &h);
    ArrayTrack {
        data: t.data.iter().map(new).collect(),
        rate: RATE,
    }
}

#[cfg(feature = "visqol")]
fn visqol(r: &ArrayTrack, c: &ArrayTrack, ctl: &dyn Control) -> Result<Value> {
    let mono = |t: &ArrayTrack| -> Vec<f64> {
        let mix = |i| t.data.iter().map(|ch| ch[i]).sum::<f64>() / t.channels() as f64;
        (0..t.length()).map(mix).collect()
    };
    let speed = seconds(r) / seconds(c);
    match audioproof_visqol::score(&mono(r), &mono(c), &|| ctl.cancelled()) {
        Ok(s) if other_speed(s.speed, speed) && (speed - 1.0).abs() > MAX_SPEED_CHANGE => Err(Error::Invalid(format!(
            "the changed sound runs {:.1} % {} than the original, and the score would count that as damage; compare it with an original at the same speed",
            (speed - 1.0).abs() * 100.0,
            if speed > 1.0 { "faster" } else { "slower" }
        ))),
        Ok(s) => Ok(
            json!({"version": "3.3.3", "mode": "audio", "score": s.mos, "best": audioproof_visqol::BEST,
            "similarity": s.similarity, "patches": s.patches, "patches_left_out": s.left_out, "speed": s.speed}),
        ),
        Err(audioproof_visqol::Fault::Cancelled) => Err(Error::Cancelled),
        Err(e) => Err(Error::Invalid(e.to_string())),
    }
}

#[cfg(not(feature = "visqol"))]
fn visqol(_: &ArrayTrack, _: &ArrayTrack, _: &dyn Control) -> Result<Value> {
    Err(Error::Invalid(
        "this program was built without ViSQOL; build it with --features visqol".into(),
    ))
}

/// Is the other length a change of speed? Then the places where the pieces were found (`found`) say about the same as the length. A
/// file that was cut has another length at the same speed.
fn other_speed(found: Option<f64>, by_length: f64) -> bool {
    found.is_some_and(|s| (s - by_length).abs() < (s - 1.0).abs())
}

/// An error when `c` is longer or shorter than a comparison piece by piece allows.
fn same_length(r: &ArrayTrack, c: &ArrayTrack, who_needs: &str) -> Result<()> {
    let longer = seconds(c) - seconds(r);
    if longer.abs() > MAX_LENGTH_DIFFERENCE {
        return Err(Error::Invalid(format!(
            "{who_needs} files of the same length and the same speed, and the changed one is {:.3} s {}",
            longer.abs(),
            if longer > 0.0 { "longer" } else { "shorter" }
        )));
    }
    Ok(())
}

/// Shifts `c` by the delay that was measured, and gives it `length` samples.
fn take_delay_away(c: &mut ArrayTrack, length: usize, delay_us: Option<f64>) {
    let late = (delay_us.unwrap_or(0.0) * 1e-6 * f64::from(c.rate)).round() as isize;
    for x in &mut c.data {
        *x = (0..length as isize)
            .map(|i| x.get((i + late) as usize).copied().unwrap_or(0.0))
            .collect();
    }
}

/// Bleedless and Fullness, with the places where the most was added and the most is missing.
fn added_and_missing(
    r: &ArrayTrack,
    c: &ArrayTrack,
    delay_us: Option<f64>,
    ctl: &dyn Control,
) -> Result<Value> {
    if r.channels() != c.channels() {
        return Err(Error::Invalid(format!(
            "Bleedless and Fullness need as many channels in both files; these have {} and {}",
            r.channels(),
            c.channels()
        )));
    }
    same_length(r, c, "Bleedless and Fullness need")?;
    // only what both files have: silence in place of the rest would count as damage
    let late = (delay_us.unwrap_or(0.0) * 1e-6 * f64::from(r.rate)).round() as isize;
    let (skip_r, skip_c) = ((-late).max(0) as usize, late.max(0) as usize);
    let n = r.length().saturating_sub(skip_r);
    let n = n.min(c.length().saturating_sub(skip_c));
    if n == 0 {
        return Err(Error::Invalid(
            "the two sounds have no part in common".into(),
        ));
    }
    let part = |t: &ArrayTrack, skip: usize| -> Vec<Vec<f64>> {
        t.data.iter().map(|x| x[skip..skip + n].to_vec()).collect()
    };
    let s = split(&part(r, skip_r), &part(c, skip_c), r.rate, ctl)?;
    let skipped = skip_r as f64 / f64::from(r.rate);
    let place = |at: Option<f64>| at.map(|t| round2(t + skipped));
    Ok(
        json!({"bleedless": s.bleedless, "fullness": s.fullness, "best": 100.0, "most_added_at_s": place(s.added_at),
        "most_missing_at_s": place(s.missing_at), "delay_removed": delay_us.is_some()}),
    )
}

/// The two files Seabass gets, in a folder of their own.
struct Pair {
    work: Work,
    reference: PathBuf,
    changed: PathBuf,
    delay_removed: bool,
}

impl Pair {
    /// The 2f model compares frame by frame and looks for no delay, so the one that was measured is taken away first.
    fn write(r: &ArrayTrack, mut c: ArrayTrack, delay_us: Option<f64>) -> Result<Self> {
        if r.channels() != c.channels() || r.channels() > 2 {
            return Err(Error::Invalid(format!(
                "the 2f model needs one or two channels, as many in both files; these have {} and {}",
                r.channels(),
                c.channels()
            )));
        }
        same_length(r, &c, "the 2f model needs")?;
        take_delay_away(&mut c, r.length(), delay_us);
        let mut work = Work::new(None)?;
        let [reference, changed] = ["reference.wav", "changed.wav"].map(|n| work.path(n));
        write_wav(&reference, &r.data, RATE, Subtype::Float32)?;
        write_wav(&changed, &c.data, RATE, Subtype::Float32)?;
        Ok(Pair {
            work,
            reference,
            changed,
            delay_removed: delay_us.is_some(),
        })
    }
}

/// The score of the 2f model. With `memory`, Seabass waits until there is room for it beside the others.
fn two_f(
    command: &str,
    mut pair: Pair,
    memory: Option<&Arc<Gate>>,
    ctl: &dyn Control,
) -> Result<Value> {
    let mut words = split_command(command)?;
    if words.is_empty() {
        return Err(Error::Invalid("the command for Seabass is empty".into()));
    }
    let op = pair.work.path("score.json");
    let options = [
        ("--test-path", &pair.changed),
        ("--ref-path", &pair.reference),
        ("--output-path", &op),
    ];
    for (name, path) in options {
        words.extend([name.to_string(), path.to_string_lossy().into_owned()]);
    }
    pair.work.memory = memory.cloned();
    let place = pair.work.enter(&pair.reference, None, ctl)?;
    let mut watch = |pid| {
        if let Some(p) = &place {
            p.saw(peak_kib(pid));
        }
    };
    let poll = Duration::from_millis(20);
    run_words(&words, &mut pair.work, ctl, poll, &mut watch).map_err(|e| match e {
        Error::Io(e) => Error::Invalid(format!("{} cannot be started: {e}", words[0])),
        e => e,
    })?;
    let said: Value = serde_json::from_slice(&std::fs::read(&op)?)
        .map_err(|e| Error::Format(format!("{}: {e}", words[0])))?;
    match said["estimated_mean_mushra_score"].as_f64() {
        Some(s) => Ok(json!({"score": s, "best": 100.0, "delay_removed": pair.delay_removed})),
        None => Err(Error::Format(format!("{} gave no score", words[0]))),
    }
}

fn number(v: &Value, digits: usize) -> String {
    v.as_f64().map_or_else(
        || v.as_str().unwrap_or("-").to_string(),
        |x| format!("{x:.digits$}"),
    )
}

/// The report for the terminal: in words for one sound, a Markdown table for more.
pub fn table(v: &Value) -> String {
    let sounds = v["sounds"].as_array().map_or(&[][..], |a| a);
    let mut s = match sounds {
        [one] => in_words(one),
        all => rows(all),
    };
    for one in sounds {
        for why in one["exceeded"].as_array().into_iter().flatten() {
            s += &format!(
                "FAIL {}: {}\n",
                one["file"].as_str().unwrap_or(""),
                why.as_str().unwrap_or("")
            );
        }
    }
    if sounds.iter().any(|v| !v["two_f"]["score"].is_number()) {
        s += NO_TWO_F;
        s += "\n";
    }
    s + v["note"].as_str().unwrap_or("")
}

fn rows(all: &[Value]) -> String {
    let two_f = all.iter().any(|v| v["two_f"].is_object());
    let mut s = String::from("| Sound | ViSQOL (1 to 4.73) |");
    s += if two_f { " 2f model (0 to 100) |" } else { "" };
    s += " Bleedless, Fullness (0 to 100) | Null depth | Level | Delay |\n|---|---|";
    s += if two_f { "---|" } else { "" };
    s += "---|---|---|---|\n";
    let mut reasons = String::new();
    for v in all {
        let (file, m) = (v["file"].as_str().unwrap_or(""), &v["measured"]);
        s += &format!(
            "| {} | {} |",
            file.replace('|', "\\|"),
            number(&v["visqol"]["score"], 2)
        );
        if two_f {
            s += &format!(" {} |", number(&v["two_f"]["score"], 1));
        }
        s += &format!(
            " {}, {} | {} dB | {} dB | {} us |\n",
            number(&v["split"]["bleedless"], 1),
            number(&v["split"]["fullness"], 1),
            number(&m["null_depth_db"], 1),
            number(&m["gain_db"], 2),
            number(&m["delay_us"], 1)
        );
        for (key, name) in [
            ("visqol", "ViSQOL"),
            ("two_f", "2f model"),
            ("split", "Bleedless, Fullness"),
            ("measured", "Null depth"),
        ] {
            if let Some(why) = v[key]["reason"].as_str() {
                reasons += &format!("{file}: {name}: none: {why}\n");
            }
        }
        if let Some(note) = slower_or_faster(v) {
            reasons += &format!("{file}: ViSQOL: {note}\n");
        }
        if let Some(note) = unknown_delay(v) {
            reasons += &format!("{file}: 2f model: {note}\n");
        }
    }
    s + &reasons
}

/// What a small change of speed does to the score, in words.
fn slower_or_faster(v: &Value) -> Option<String> {
    let speed = v["reference"]["seconds"].as_f64()? / v["changed"]["seconds"].as_f64()?;
    other_speed(v["visqol"]["speed"].as_f64(), speed).then(|| {
        format!(
            "the changed sound runs {:.1} % {}, which costs up to 0.25",
            (speed - 1.0).abs() * 100.0,
            if speed > 1.0 { "faster" } else { "slower" }
        )
    })
}

/// What to know about a score of the 2f model, in words.
fn unknown_delay(v: &Value) -> Option<&'static str> {
    (v["two_f"]["delay_removed"] == false).then_some(UNKNOWN_DELAY)
}

fn in_words(v: &Value) -> String {
    let part = |name: &str, v: &Value, text: &dyn Fn(&Value) -> String| match v["reason"].as_str() {
        Some(why) => format!("{name}none: {why}\n"),
        None => format!("{name}{}\n", text(v)),
    };
    let f = number;
    let mut s = part("Measured:  ", &v["measured"], &|m| {
        format!(
            "difference {} dB below the original after alignment; level {} dB, delay {} microseconds",
            f(&m["null_depth_db"], 1),
            f(&m["gain_db"], 2),
            f(&m["delay_us"], 1)
        )
    });
    s += &part("ViSQOL:    ", &v["visqol"], &|q| {
        let note = slower_or_faster(v).map_or_else(String::new, |n| format!("; {n}"));
        format!(
            "{} of {} (1 is bad){note}",
            f(&q["score"], 2),
            f(&q["best"], 2)
        )
    });
    if v["two_f"].is_object() {
        s += &part("2f model:  ", &v["two_f"], &|q| {
            let note = unknown_delay(v).map_or_else(String::new, |n| format!("; {n}"));
            format!("{} of 100 (0 is bad){note}", f(&q["score"], 1))
        });
    }
    for (name, score, place, what) in [
        ("Bleedless: ", "bleedless", "most_added_at_s", "added"),
        ("Fullness:  ", "fullness", "most_missing_at_s", "missing"),
    ] {
        s += &part(name, &v["split"], &|q| {
            let at = q[place].as_f64().map_or_else(String::new, |t| {
                format!("; the most is {what} in the second from {t:.2} s on")
            });
            format!("{} of 100 (0 is bad){at}", f(&q[score], 1))
        });
    }
    s
}

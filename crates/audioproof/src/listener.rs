//! `listener`: how good a changed sound seems to a listener who knows the original, beside what is measured.
//!
//! Two scores: the audio mode of ViSQOL, with the feature `visqol`, and the 2f model for separated voices, by the program
//! `seabass`, which is started like any other outside program. Both learned from listening tests with lossy codecs and separated
//! sources. They say nothing at the level of a good converter, and no verdict of this program uses them.

use crate::control::Control;
use crate::device::{run_words, split_command, Work};
use crate::error::{Error, Result};
use crate::identical::load_with_rate;
use crate::nulltest::{self, ArrayTrack};
use crate::wav::{write_wav, Subtype};
use dsd_signal::resample::{default_filter, resample_poly};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

/// What the scores are not, in one sentence. Every report has it.
pub const NOTE: &str = "The scores were made for lossy codecs and separated voices: they do not replace a measurement and say nothing about a good converter.";
/// The rate both models work at.
const RATE: u32 = 48_000;
/// The largest change of speed ViSQOL gives a score for. Measured on 31 December 2026 with five pieces of music that were
/// stretched and not damaged: at 2 % the score is up to 0.24 too low, at 6 % up to 0.64, and when the pitch moves with the speed
/// up to 1.2.
pub const MAX_SPEED_CHANGE: f64 = 0.025;
/// The largest difference in length the 2f model gives a score for, in seconds. It compares frame by frame: 0.1 % of speed or a
/// delay of 5 ms cost an undamaged sound 30 to 47 of its 100 points.
pub const MAX_LENGTH_DIFFERENCE: f64 = 0.005;

/// Score `changed` against `reference` (WAV, AIFF or FLAC). `seabass` is the command of the 2f model; without it that score is
/// left out. A score that cannot be given has a `reason` in its place.
pub fn compare(
    reference: &Path,
    changed: &Path,
    seabass: Option<&str>,
    ctl: &dyn Control,
) -> Result<Value> {
    let (r, c) = (track(reference, ctl)?, track(changed, ctl)?);
    if r.data.iter().flatten().all(|&v| v == 0.0) {
        return Err(Error::Invalid("the original is silent".into()));
    }
    let about =
        |t: &ArrayTrack| json!({"rate": t.rate, "channels": t.channels(), "seconds": seconds(t)});
    let mut out = json!({"reference": about(&r), "changed": about(&c), "note": NOTE, "measured": measured(&r, &c)});
    if ctl.cancelled() {
        return Err(Error::Cancelled);
    }
    let delay_us = out["measured"]["delay_us"].as_f64();
    let (r, c) = (at_rate(r), at_rate(c));
    out["visqol"] = or_reason(visqol(&r, &c, ctl))?;
    if let Some(command) = seabass {
        out["two_f"] = or_reason(two_f(command, &r, c, delay_us, ctl))?;
    }
    Ok(out)
}

fn track(path: &Path, ctl: &dyn Control) -> Result<ArrayTrack> {
    let (data, rate) = load_with_rate(path, ctl)?;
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
    match audioproof_visqol::score(&mono(r), &mono(c), &|| ctl.cancelled()) {
        Ok(s) if other_speed(s.speed, seconds(r) / seconds(c)) => Err(Error::Invalid(format!(
            "the changed sound runs {:.1} % {} than the original, and the score would count that as damage; compare it with an original at the same speed",
            (seconds(r) / seconds(c) - 1.0).abs() * 100.0,
            if seconds(r) > seconds(c) { "faster" } else { "slower" }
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

/// Does the changed sound run at another speed? Only when its length says so as well as the places where its pieces were found: a
/// file that was cut has another length, and in a sound that repeats exactly the places mean nothing.
#[cfg(feature = "visqol")]
fn other_speed(found: Option<f64>, by_length: f64) -> bool {
    let far = |s: f64| (s - 1.0).abs() > MAX_SPEED_CHANGE;
    far(by_length) && found.is_none_or(far)
}

/// The 2f model compares frame by frame and looks for no delay, so the one that was measured is taken away first.
fn two_f(
    command: &str,
    r: &ArrayTrack,
    mut c: ArrayTrack,
    delay_us: Option<f64>,
    ctl: &dyn Control,
) -> Result<Value> {
    if r.channels() != c.channels() || r.channels() > 2 {
        return Err(Error::Invalid(format!(
            "the 2f model needs one or two channels, as many in both files; these have {} and {}",
            r.channels(),
            c.channels()
        )));
    }
    let longer = seconds(&c) - seconds(r);
    if longer.abs() > MAX_LENGTH_DIFFERENCE {
        return Err(Error::Invalid(format!(
            "the 2f model needs files of the same length and the same speed, and the changed one is {:.3} s {}",
            longer.abs(),
            if longer > 0.0 { "longer" } else { "shorter" }
        )));
    }
    let late = (delay_us.unwrap_or(0.0) * 1e-6 * RATE as f64).round() as isize;
    for x in &mut c.data {
        *x = (0..r.length() as isize)
            .map(|i| x.get((i + late) as usize).copied().unwrap_or(0.0))
            .collect();
    }
    let mut work = Work::new(None)?;
    let [rp, cp, op] = ["reference.wav", "changed.wav", "score.json"].map(|n| work.path(n));
    write_wav(&rp, &r.data, RATE, Subtype::Float32)?;
    write_wav(&cp, &c.data, RATE, Subtype::Float32)?;
    let mut words = split_command(command)?;
    let options = [
        ("--test-path", &cp),
        ("--ref-path", &rp),
        ("--output-path", &op),
    ];
    for (name, path) in options {
        words.extend([name.to_string(), path.to_string_lossy().into_owned()]);
    }
    run_words(
        &words,
        &mut work,
        ctl,
        Duration::from_millis(20),
        &mut |_| {},
    )
    .map_err(|e| match e {
        Error::Io(e) => Error::Invalid(format!("{} cannot be started: {e}", words[0])),
        e => e,
    })?;
    let said: Value = serde_json::from_slice(&std::fs::read(&op)?)
        .map_err(|e| Error::Format(format!("{}: {e}", words[0])))?;
    match said["estimated_mean_mushra_score"].as_f64() {
        Some(s) => Ok(json!({"score": s, "best": 100.0, "delay_removed": delay_us.is_some()})),
        None => Err(Error::Format(format!("{} gave no score", words[0]))),
    }
}

/// The report for the terminal.
pub fn table(v: &Value) -> String {
    let part = |name: &str, v: &Value, text: &dyn Fn(&Value) -> String| match v["reason"].as_str() {
        Some(why) => format!("{name}none: {why}\n"),
        None => format!("{name}{}\n", text(v)),
    };
    let f = |v: &Value, digits: usize| {
        v.as_f64().map_or_else(
            || v.as_str().unwrap_or("-").to_string(),
            |x| format!("{x:.digits$}"),
        )
    };
    let mut s = part("Measured:  ", &v["measured"], &|m| {
        format!(
            "difference {} dB below the original after alignment; level {} dB, delay {} microseconds",
            f(&m["null_depth_db"], 1),
            f(&m["gain_db"], 2),
            f(&m["delay_us"], 1)
        )
    });
    s += &part("ViSQOL:    ", &v["visqol"], &|q| {
        let speed = v["reference"]["seconds"].as_f64().unwrap_or(1.0)
            / v["changed"]["seconds"].as_f64().unwrap_or(1.0);
        // a file that was cut has another length at the same speed
        let runs = q["speed"]
            .as_f64()
            .is_some_and(|s| (s - speed).abs() < 0.012);
        let note = if runs && (speed - 1.0).abs() > 0.002 {
            format!(
                "; the changed sound runs {:.1} % {}, which costs up to 0.25",
                (speed - 1.0).abs() * 100.0,
                if speed > 1.0 { "faster" } else { "slower" }
            )
        } else {
            String::new()
        };
        format!(
            "{} of {} (1 is bad){note}",
            f(&q["score"], 2),
            f(&q["best"], 2)
        )
    });
    if v["two_f"].is_object() {
        s += &part("2f model:  ", &v["two_f"], &|q| {
            format!("{} of 100 (0 is bad)", f(&q["score"], 1))
        });
    }
    s + v["note"].as_str().unwrap_or("")
}

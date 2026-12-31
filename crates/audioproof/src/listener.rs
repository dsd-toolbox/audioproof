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
    let (r, c) = (at_rate(r), at_rate(c));
    out["visqol"] = or_reason(visqol(&r, &c, ctl))?;
    if let Some(command) = seabass {
        out["two_f"] = or_reason(two_f(command, &r, &c, ctl))?;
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
        Ok(s) => Ok(
            json!({"version": "3.3.3", "mode": "audio", "score": s.mos, "best": audioproof_visqol::BEST,
            "similarity": s.similarity, "patches": s.patches, "patches_left_out": s.left_out}),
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

/// The 2f model compares frame by frame and looks for no delay.
fn two_f(command: &str, r: &ArrayTrack, c: &ArrayTrack, ctl: &dyn Control) -> Result<Value> {
    if r.channels() != c.channels() || r.channels() > 2 {
        return Err(Error::Invalid(format!(
            "the 2f model needs one or two channels, as many in both files; these have {} and {}",
            r.channels(),
            c.channels()
        )));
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
        Some(s) => Ok(json!({"score": s, "best": 100.0})),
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
        format!("{} of {} (1 is bad)", f(&q["score"], 2), f(&q["best"], 2))
    });
    if v["two_f"].is_object() {
        s += &part("2f model:  ", &v["two_f"], &|q| {
            format!("{} of 100 (0 is bad)", f(&q["score"], 1))
        });
    }
    s + v["note"].as_str().unwrap_or("")
}

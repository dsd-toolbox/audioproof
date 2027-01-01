//! `voice`: what is wrong with a separated or borrowed voice, and where, without the original at hand.
//!
//! It looks for sound that was cut at either end, a left-over after the last word, sharp "s" sounds, and places where the voice is
//! too quiet or goes under in the music below it. Beside the findings it names the places where the music stops and the voice goes
//! on. The limits are first guesses: they were set on made voices with known faults. They say nothing about a converter.

use crate::content::k_filters;
use crate::control::Control;
use crate::error::{Error, Result};
use crate::fileanalysis::round2;
use crate::identical::load_with_rate;
use crate::listener::RATES;
use dsd_signal::iir::{butter_sos, sosfilt, Btype};
use serde_json::{json, Value};
use std::path::Path;

/// Said under every report.
pub const NOTE: &str =
    "The limits are first guesses, set on made voices with known faults: listen to what is named.";
/// Below this, against the level of the voice, counts as a gap, in dB.
pub const GAP_DB: f64 = -40.0;
/// Where sound begins and ends, for the look at a cut, in dB against the level of the voice.
const BEGINS_DB: f64 = -60.0;
/// The first and the last piece of sound that is looked at for a cut, in seconds. Made short: a fade of 10 ms does not hide a cut,
/// and a word that begins by itself is still soft.
const EDGE_S: f64 = 0.002;
/// Pieces in a second.
const PIECES: usize = 100;
/// A level is the mean of this many pieces: 0.3 s.
const WINDOW: usize = 30;
/// Shorter gaps are part of a word.
const SAME_WORD: usize = 5;
/// A left-over is shorter than this, and comes after a gap at least [`LEFT_OVER_GAP`] long.
const LEFT_OVER: usize = 30;
const LEFT_OVER_GAP: usize = 20;
/// "Sharp": the part above this frequency is within 3 dB of the whole.
pub const SHARP_HZ: f64 = 5000.0;
const SHARP_DB: f64 = -3.0;
/// Pieces below this, against the level of the voice, do not count in the share of sharp sound.
const SOUNDING_DB: f64 = -30.0;
/// The shortest sharp sound that is looked at.
const SHARP_LEAST: usize = 3;
/// How loud a sharp sound may be: against the level of the voice, and above the loudest one in its own song.
const SHARP_MOST_DB: f64 = 4.0;
const SHARPER_DB: f64 = 3.0;
/// How far below its level a voice is too quiet.
const QUIET_DB: f64 = -15.0;
/// For how long, with and without the voice of its own song beside it: the end of a long note is quiet too.
const QUIET_LEAST: usize = 100;
const QUIET_LEAST_ALONE: usize = 150;
/// How much longer than in its own song.
const LONGER: usize = 30;
/// The voice against its bed: too low without, and how much lower than is usual in its own song.
const UNDER_DB: f64 = -12.0;
const UNDER_LEAST: usize = 60;
/// Only where the voice is at least this loud, against its level.
const SINGS_DB: f64 = -20.0;
/// A break: the bed is this far below its level while the voice goes on.
pub const BREAK_DB: f64 = -20.0;
const BREAK_LEAST: usize = 50;
/// Instead of minus infinity.
const LEAST_POWER: f64 = 1e-12;

/// The files of [`check`]: WAV, AIFF or FLAC, with a rate in [`RATES`].
#[derive(Clone, Copy, Debug)]
pub struct Files<'a> {
    /// The voice to look at.
    pub voice: &'a Path,
    /// What plays below it, from the same moment on.
    pub bed: Option<&'a Path>,
    /// The same voice as it is in its own song: all of it, or the passage.
    pub own_voice: Option<&'a Path>,
    /// What plays below it there. Needs `own_voice`.
    pub own_bed: Option<&'a Path>,
}

/// The power of a sound in pieces of 10 ms, the mean of its channels.
struct Sound {
    seconds: f64,
    rate: u32,
    channels: usize,
    plain: Vec<f64>,
    /// Above [`SHARP_HZ`]. Empty when the rate is too low for it.
    high: Vec<f64>,
    /// With the filter of BS.1770, near to what an ear hears.
    heard: Vec<f64>,
    /// The level of `plain` and `heard`, in dB.
    level: f64,
    loudness: f64,
    /// The first and the last sound: where, in seconds, and how loud, in dB against `level`.
    edges: [(f64, f64); 2],
}

fn db(power: f64) -> f64 {
    10.0 * power.max(LEAST_POWER).log10()
}

/// Adds the power of `x` in each piece to `out`.
fn add_power(out: &mut [f64], x: &[f64], rate: u32, channels: usize) {
    for (i, o) in out.iter_mut().enumerate() {
        // no piece drifts when the rate is not a multiple of 100
        let at = |i: usize| (i as u64 * u64::from(rate) / PIECES as u64) as usize;
        let piece = &x[at(i)..at(i + 1)];
        *o += piece.iter().map(|v| v * v).sum::<f64>() / (piece.len() * channels) as f64;
    }
}

/// The mean power over 0.3 s from each piece on.
fn windows(p: &[f64]) -> Vec<f64> {
    p.windows(WINDOW)
        .map(|w| w.iter().sum::<f64>() / WINDOW as f64)
        .collect()
}

/// The level of what sounds: the mean over the windows that are not more than 10 dB below the mean of all. `None`: silence.
fn level(p: &[f64]) -> Option<f64> {
    let mean = |w: &[f64]| w.iter().sum::<f64>() / w.len() as f64;
    let mut w: Vec<f64> = windows(p).into_iter().step_by(WINDOW / 3).collect();
    w.retain(|&p| p > 1e-7);
    if w.is_empty() {
        return None;
    }
    let least = mean(&w) / 10.0;
    w.retain(|&p| p > least);
    Some(db(mean(&w)))
}

/// Where `test` holds without a break: first piece, and the one after the last.
fn runs(n: usize, test: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for i in (0..n).filter(|&i| test(i)) {
        match out.last_mut() {
            Some(last) if last.1 == i => last.1 += 1,
            _ => out.push((i, i + 1)),
        }
    }
    out
}

fn lowest(x: &[f64]) -> (usize, f64) {
    let start = (0, f64::INFINITY);
    let less = |a: (usize, f64), b: (usize, f64)| if b.1 < a.1 { b } else { a };
    x.iter().copied().enumerate().fold(start, less)
}

fn seconds(pieces: usize) -> f64 {
    pieces as f64 / PIECES as f64
}

/// The middle of the window that starts at piece `i`.
fn middle(i: usize) -> f64 {
    seconds(i) + seconds(WINDOW) / 2.0
}

impl Sound {
    /// `None` when it is silent, which is below -70 dB everywhere.
    fn read(path: &Path, ctl: &dyn Control) -> Result<Option<Self>> {
        let (data, rate) = load_with_rate(path, RATES, ctl)?;
        let (channels, length) = (data.len(), data[0].len());
        let n = (length as u64 * PIECES as u64 / u64::from(rate)) as usize;
        if n < WINDOW {
            return Err(Error::Invalid(format!(
                "{}: too short, it needs 0.3 s at least",
                path.display()
            )));
        }
        let hz = f64::from(rate);
        // the filter needs some room below half the rate
        let high =
            (hz >= 3.0 * SHARP_HZ).then(|| butter_sos(8, SHARP_HZ / (hz / 2.0), Btype::High));
        let weighting = k_filters(hz);
        let mut s = Sound {
            seconds: length as f64 / hz,
            rate,
            channels,
            plain: vec![0.0; n],
            high: vec![0.0; if high.is_some() { n } else { 0 }],
            heard: vec![0.0; n],
            level: 0.0,
            loudness: 0.0,
            edges: [(0.0, f64::NEG_INFINITY); 2],
        };
        for x in &data {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            add_power(&mut s.plain, x, rate, channels);
            add_power(&mut s.heard, &sosfilt(&weighting, x), rate, channels);
            if let Some(f) = &high {
                add_power(&mut s.high, &sosfilt(f, x), rate, channels);
            }
        }
        let (Some(l), Some(k)) = (level(&s.plain), level(&s.heard)) else {
            return Ok(None);
        };
        (s.level, s.loudness) = (l, k);
        let least = 10f64.powf((l + BEGINS_DB) / 20.0);
        let sounds = |i: &usize| data.iter().any(|x| x[*i].abs() > least);
        let first = (0..length).find(sounds).unwrap_or(0);
        let last = (0..length).rev().find(sounds).unwrap_or(0);
        let piece = ((EDGE_S * hz) as usize).max(1);
        let loud = |from: usize, to: usize| {
            let power = |x: &Vec<f64>| x[from..to].iter().map(|v| v * v).sum::<f64>();
            let sum: f64 = data.iter().map(power).sum();
            db(sum / ((to - from) * channels) as f64) - l
        };
        s.edges = [
            (first as f64 / hz, loud(first, (first + piece).min(length))),
            (
                (last + 1) as f64 / hz,
                loud((last + 1).saturating_sub(piece), last + 1),
            ),
        ];
        Ok(Some(s))
    }

    /// Words, or several that no gap parts.
    fn words(&self) -> Vec<(usize, usize)> {
        let sounds = |i: usize| db(self.plain[i]) - self.level > GAP_DB;
        let mut out: Vec<(usize, usize)> = vec![];
        for r in runs(self.plain.len(), sounds) {
            match out.last_mut() {
                Some(last) if r.0 - last.1 < SAME_WORD => last.1 = r.1,
                _ => out.push(r),
            }
        }
        out
    }

    /// The sharp sounds: from, to, and how loud the part above 5 kHz is, in dB against the level of the voice. And their share of
    /// the time in which the voice sounds.
    fn sharp(&self) -> (Vec<(usize, usize, f64)>, f64) {
        let sounds = |i: usize| db(self.plain[i]) - self.level > SOUNDING_DB;
        let is = |i: usize| sounds(i) && db(self.high[i]) - db(self.plain[i]) > SHARP_DB;
        let n = self.high.len();
        let all = (0..n).filter(|&i| sounds(i)).count();
        let sharp = (0..n).filter(|&i| is(i)).count();
        let loudest = |(a, b): (usize, usize)| {
            let of = |w: &[f64]| db(w.iter().sum::<f64>() / w.len() as f64);
            let top = self.high[a..b].windows(SHARP_LEAST).map(of);
            (a, b, top.fold(f64::NEG_INFINITY, f64::max) - self.level)
        };
        let long = |r: &(usize, usize)| r.1 - r.0 >= SHARP_LEAST;
        let found = runs(n, is).into_iter().filter(long).map(loudest).collect();
        (found, sharp as f64 / all.max(1) as f64)
    }

    /// The second of singing without a gap that is the softest: where it starts, and its loudest window in dB. So the end of a note,
    /// which is always soft, does not count. `None` when the voice never sings for a second.
    fn softest(&self) -> Option<(usize, f64)> {
        let k: Vec<f64> = windows(&self.heard).into_iter().map(db).collect();
        let n = PIECES - WINDOW + 1;
        k.windows(n)
            .enumerate()
            .filter(|(_, w)| w.iter().all(|k| k - self.loudness > GAP_DB))
            .map(|(i, w)| (i, w.iter().copied().fold(f64::NEG_INFINITY, f64::max)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Windows in which the voice is heard, but at least 15 dB below `usual`. A gap is no quiet voice.
    fn quiet(&self, usual: f64) -> Vec<(usize, usize, f64)> {
        let k: Vec<f64> = windows(&self.heard).into_iter().map(db).collect();
        let is = |i: usize| k[i] - usual < QUIET_DB && k[i] - self.loudness > GAP_DB;
        let with = |(a, b)| (a, b, lowest(&k[a..b]).1 - usual);
        runs(k.len(), is).into_iter().map(with).collect()
    }
}

/// A voice over what plays below it.
struct Over {
    /// For each window in which the voice sings: how far it is above the bed, in dB.
    above: Vec<Option<f64>>,
    lowest: (usize, f64),
    median: f64,
    breaks: Vec<(usize, usize)>,
}

impl Over {
    fn new(voice: &Sound, bed: &Sound) -> Option<Self> {
        let v = windows(&voice.heard);
        let mut b = windows(&bed.heard);
        // after its end the bed is silent
        b.resize(v.len().max(b.len()), 0.0);
        let above: Vec<Option<f64>> = v
            .iter()
            .zip(&b)
            .map(|(&v, &b)| (db(v) - voice.loudness > SINGS_DB).then(|| db(v) - db(b)))
            .collect();
        let sings: Vec<f64> = above.iter().map(|a| a.unwrap_or(f64::INFINITY)).collect();
        let mut sorted: Vec<f64> = above.iter().flatten().copied().collect();
        if sorted.is_empty() {
            return None;
        }
        sorted.sort_by(f64::total_cmp);
        let stops = |i: usize| above[i].is_some() && db(b[i]) - bed.loudness < BREAK_DB;
        let breaks = runs(v.len(), stops)
            .into_iter()
            .map(|(a, b)| (a, b + WINDOW - 1))
            .filter(|(a, b)| b - a >= BREAK_LEAST)
            .collect();
        Some(Over {
            lowest: lowest(&sings),
            median: sorted[sorted.len() / 2],
            above,
            breaks,
        })
    }

    fn below(&self, limit: f64) -> Vec<(usize, usize, f64)> {
        let at = |i: usize| self.above[i].unwrap_or(f64::INFINITY);
        runs(self.above.len(), |i| at(i) < limit)
            .into_iter()
            .map(|(a, b)| (a, b, (a..b).map(at).fold(f64::INFINITY, f64::min)))
            .collect()
    }

    fn report(&self) -> Value {
        json!({"lowest_db": round2(self.lowest.1), "lowest_at_s": round2(middle(self.lowest.0)), "median_db": round2(self.median)})
    }
}

fn longest(runs: &[(usize, usize, f64)]) -> usize {
    runs.iter().map(|r| r.1 - r.0).max().unwrap_or(0)
}

/// The faults of a voice, each with its place. `findings` is empty when there are none.
///
/// Each finding has `kind` (`cut_start`, `cut_end`, `left_over`, `sharp`, `sharper`, `quiet` or `under_bed`), `from_s`, `to_s`,
/// `value_db` where there is a level, and `text`.
pub fn check(files: &Files, ctl: &dyn Control) -> Result<Value> {
    if files.own_bed.is_some() && files.own_voice.is_none() {
        return Err(Error::Invalid(
            "the bed of the own song needs the voice of the own song".into(),
        ));
    }
    let given = [Some(files.voice), files.own_voice, files.bed, files.own_bed];
    let count = given.iter().flatten().count() as f64;
    let mut sounds = vec![];
    for p in given {
        ctl.progress(sounds.iter().flatten().count() as f64 / count, "files");
        sounds.push(p.map(|p| Sound::read(p, ctl)).transpose()?);
    }
    let mut next = || sounds.remove(0);
    let (voice, own, bed, own_bed) = (next(), next(), next().flatten(), next().flatten());
    let silent = |what: &str| Error::Invalid(format!("{what} is silent"));
    let voice = voice.flatten().ok_or_else(|| silent("the voice"))?;
    // not given is no fault, and given but silent is one
    let own = own
        .map(|o| o.ok_or_else(|| silent("the voice of the own song")))
        .transpose()?;

    let mut found: Vec<Value> = vec![];
    let mut add = |kind: &str, from: f64, to: f64, value: Option<f64>, text: String| {
        // in the order of their places
        let at = found.partition_point(|f| f["from_s"].as_f64() <= Some(round2(from)));
        found.insert(at, json!({"kind": kind, "from_s": round2(from), "to_s": round2(to), "value_db": value.map(round2), "text": text}));
    };

    let [(first, starts), (last, ends)] = voice.edges;
    if starts > GAP_DB {
        add("cut_start", first, first, Some(starts), format!("the voice begins in the middle of a sound, {:.0} dB from its level; the first consonant may be missing", starts));
    }
    if ends > GAP_DB {
        add(
            "cut_end",
            last,
            last,
            Some(ends),
            format!(
                "the voice ends in the middle of a sound, {:.0} dB from its level",
                ends
            ),
        );
    }
    if let [.., before, end] = voice.words()[..] {
        if end.1 - end.0 < LEFT_OVER && end.0 - before.1 >= LEFT_OVER_GAP {
            add(
                "left_over",
                seconds(end.0),
                seconds(end.1),
                None,
                format!(
                    "a sound of {:.2} s comes {:.2} s after the last word",
                    seconds(end.1 - end.0),
                    seconds(end.0 - before.1)
                ),
            );
        }
    }

    let (sharp, share) = voice.sharp();
    let own_sharp = own
        .as_ref()
        .filter(|o| !o.high.is_empty())
        .map(Sound::sharp);
    let loudest = |s: &[(usize, usize, f64)]| s.iter().map(|r| r.2).reduce(f64::max);
    let own_most = own_sharp.as_ref().and_then(|s| loudest(&s.0));
    let most = own_most.map_or(SHARP_MOST_DB, |m| m + SHARPER_DB);
    for &(a, b, high) in sharp.iter().filter(|r| r.2 > most) {
        let beside = own_most.map_or_else(String::new, |m| {
            format!(", and at most {m:+.1} dB in its own song")
        });
        add("sharp", seconds(a), seconds(b), Some(high), format!("a sharp sound: the part above 5 kHz is at {high:+.1} dB against the level of the voice{beside}"));
    }
    if let Some((_, own_share)) = &own_sharp {
        if let (true, Some(&(a, b, _))) = (
            share > 1.5 * own_share + 0.02,
            sharp.iter().max_by_key(|r| r.1 - r.0),
        ) {
            add("sharper", seconds(a), seconds(b), None, format!("{:.1} % of the voice is sharp, and {:.1} % in its own song; here is the longest place", share * 100.0, own_share * 100.0));
        }
    }

    let usual = own.as_ref().map_or(voice.loudness, |o| o.loudness);
    let least = own.as_ref().map_or(QUIET_LEAST_ALONE, |o| {
        QUIET_LEAST.max(longest(&o.quiet(usual)) + LONGER)
    });
    for (a, b, low) in voice.quiet(usual) {
        if b - a >= least {
            let whose = if own.is_some() {
                "in its own song"
            } else {
                "in this file"
            };
            add(
                "quiet",
                middle(a),
                middle(b),
                Some(low),
                format!("the voice is too quiet: down to {low:.0} dB against its level {whose}"),
            );
        }
    }

    let over = bed.as_ref().and_then(|b| Over::new(&voice, b));
    let own_over = own
        .as_ref()
        .zip(own_bed.as_ref())
        .and_then(|(v, b)| Over::new(v, b));
    if let Some(o) = &over {
        let usual = own_over.as_ref().map(|o| o.median);
        let limit = usual.unwrap_or(0.0) + UNDER_DB;
        let least = own_over
            .as_ref()
            .map_or(0, |o| longest(&o.below(limit)) + LONGER);
        for (a, b, low) in o.below(limit) {
            if b - a >= least.max(UNDER_LEAST) {
                let beside = usual.map_or_else(String::new, |u| {
                    format!("; {u:+.0} dB is usual in its own song")
                });
                add(
                    "under_bed",
                    middle(a),
                    middle(b),
                    Some(low),
                    format!(
                        "the voice goes under: {low:+.0} dB against what plays below it{beside}"
                    ),
                );
            }
        }
    }

    let softest = voice.softest();
    let sharpness = |s: &(Vec<(usize, usize, f64)>, f64)| json!({"share": s.1, "loudest_db": loudest(&s.0).map(round2)});
    let mut out = json!({
        "file": files.voice.to_string_lossy(), "note": NOTE, "seconds": round2(voice.seconds), "rate": voice.rate,
        "channels": voice.channels, "level_db": round2(voice.level), "loudness_db": round2(voice.loudness),
        "starts": {"at_s": round2(first), "db": round2(starts)}, "ends": {"at_s": round2(last), "db": round2(ends)},
        "softest": {"db": softest.map(|s| round2(s.1 - usual)), "from_s": softest.map(|s| round2(seconds(s.0))), "against": if own.is_some() { "own_voice" } else { "voice" }},
    });
    if voice.high.is_empty() {
        out["sharpness"] = json!({"reason": "the sample rate is below 15000 Hz"});
    } else {
        out["sharpness"] = sharpness(&(sharp, share));
        out["sharpness"]["own"] = own_sharp.as_ref().map_or(Value::Null, sharpness);
    }
    if files.bed.is_some() {
        out["over_bed"] = match &over {
            Some(o) => o.report(),
            None => json!({"reason": "the bed is silent"}),
        };
        out["over_bed"]["own"] = own_over.as_ref().map_or(Value::Null, Over::report);
        let place = |&(a, b): &(usize, usize)| json!({"from_s": round2(seconds(a)), "to_s": round2(seconds(b))});
        out["breaks"] = over.iter().flat_map(|o| &o.breaks).map(place).collect();
    }
    out["findings"] = json!(found);
    ctl.progress(1.0, "files");
    Ok(out)
}

/// The report for the terminal.
pub fn table(v: &Value) -> String {
    let n = |v: &Value, digits: usize| match v.as_f64() {
        Some(x) => format!("{x:.digits$}"),
        None => "-".into(),
    };
    let mut s = format!(
        "Voice:      {} s, loudness {} dB; softest second {} dB against its level{}, from {} s\nEnds:       begins at {} dB, ends at {} dB against its level; {GAP_DB:.0} dB is a gap\n",
        n(&v["seconds"], 2), n(&v["loudness_db"], 1), n(&v["softest"]["db"], 1),
        if v["softest"]["against"] == "own_voice" { " in its own song" } else { "" },
        n(&v["softest"]["from_s"], 2), n(&v["starts"]["db"], 0), n(&v["ends"]["db"], 0),
    );
    let sharp = |v: &Value| match v["share"].as_f64() {
        Some(x) => format!(
            "{:.1} % of the time, the loudest at {} dB",
            x * 100.0,
            n(&v["loudest_db"], 1)
        ),
        None => format!("none: {}", v["reason"].as_str().unwrap_or("")),
    };
    let own = |v: &Value, text: String| match v["own"].is_object() {
        true => format!("; in its own song {text}"),
        false => String::new(),
    };
    let q = &v["sharpness"];
    s += &format!("Sharpness:  {}{}\n", sharp(q), own(q, sharp(&q["own"])));
    let b = &v["over_bed"];
    if let Some(why) = b["reason"].as_str() {
        s += &format!("Over bed:   none: {why}\n");
    } else if b.is_object() {
        let over = |v: &Value| {
            format!(
                "{} dB, lowest {} dB at {} s",
                n(&v["median_db"], 1),
                n(&v["lowest_db"], 1),
                n(&v["lowest_at_s"], 2)
            )
        };
        s += &format!("Over bed:   {}{}\n", over(b), own(b, over(&b["own"])));
    }
    for p in v["breaks"].as_array().into_iter().flatten() {
        s += &format!(
            "Break:      {} to {} s: the music stops and the voice goes on\n",
            n(&p["from_s"], 2),
            n(&p["to_s"], 2)
        );
    }
    let found = v["findings"].as_array().map_or(&[][..], |a| a);
    for f in found {
        let (from, to) = (n(&f["from_s"], 2), n(&f["to_s"], 2));
        let place = if from == to {
            from
        } else {
            format!("{from} to {to}")
        };
        s += &format!("FOUND at {place} s: {}\n", f["text"].as_str().unwrap_or(""));
    }
    if found.is_empty() {
        s += "Nothing found.\n";
    }
    s + v["note"].as_str().unwrap_or("")
}

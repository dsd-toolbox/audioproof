//! THD+N, dynamic range and idle noise of a PCM converter (class D and E), read through the filters of [`crate::aes17`] as an
//! analyser does it: a low-pass for the band up to 20 kHz, a notch that takes the tone out, and CCIR-RMS weighting for noise.
//!
//! These figures stand beside the ones of [`crate::resampler`] and [`crate::pcm_stage`], which are read from lines of a spectrum,
//! and have names of their own. They carry no clause of AES17-2020: `docs/aes17.md` lists the conditions they were made with.
//!
//! **Signal.** One file with triangular dither of one step at 32 bits, the word length of the file: first the dither alone, then
//! 997 Hz at -60 dBFS, then 997 Hz from -80 dBFS up to full scale in steps of 10 dB, then tones from 20 Hz to 20 kHz in steps of
//! an octave at most, at -20 and at -1 dBFS. The converter settles before each part is read.
//!
//! **Notch.** The sine that fits the tone best is taken out before the notch. A notch leaves nothing of a steady tone, so the
//! reading is the same, but the filter need not settle on a tone that is 180 dB louder than the rest, nor calculate with it.
//!
//! **Floor.** The test signal is read in the same way before it is converted. No converter can read better than that.

use crate::aes17::{ccir_weighted, dithered, low_pass, notch, undithered, TONE_HZ};
use crate::control::Control;
use crate::error::{Error, Result};
use crate::levels::{db_of, db_value, SILENT};
use crate::resampler::{convert_channels, octaves, Convert};
use serde_json::{json, Value};
use std::f64::consts::PI;

/// Below this rate there is no band up to 20 kHz.
const MIN_RATE: u32 = 44_100;
/// Word length of the test file.
const BITS: u32 = 32;
/// The tone beside which the noise for the dynamic range is read.
const RANGE_DBFS: f64 = -60.0;
/// THD+N against the level: from here to full scale in steps of `STEP_DB`.
const LOWEST_DBFS: f64 = -80.0;
const STEP_DB: f64 = 10.0;
/// THD+N against the frequency.
const TONES_DBFS: [f64; 2] = [-20.0, -1.0];
/// The level that the gain is read at.
const GAIN_DBFS: f64 = -20.0;
/// Full scale does not come through when THD+N is above the first or the output is short by more than the second.
const LIMIT_THDN_DB: f64 = -40.0;
const LIMIT_SHORT_DB: f64 = 0.3;
/// A reading less than this above that of the test signal is an upper limit: twice its power.
const FLOOR_MARGIN_DB: f64 = 3.0;

/// Seconds before a part is read, after it, and after the last part.
const LEAD_S: f64 = 0.3;
const TAIL_S: f64 = 0.1;
const END_S: f64 = 0.5;
/// What is read of a noise part, and of a tone part once the notch has settled.
const NOISE_S: f64 = 4.2;
const TONE_S: f64 = 0.5;
/// The notch settles in this many periods of its tone.
const SETTLE_PERIODS: f64 = 15.0;

/// THD+N of a tone, read through low-pass and notch. Levels are in dBFS, 0 dB is the RMS of a full-scale sine.
pub struct Thdn {
    /// Everything up to the band edge, the tone with it.
    pub total_dbfs: f64,
    /// What the notch leaves.
    pub rest_dbfs: f64,
}

impl Thdn {
    /// The rest against the total level; not a number for silence.
    pub fn ratio_db(&self) -> f64 {
        self.rest_dbfs - self.total_dbfs
    }
}

/// Noise up to the band edge, in dBFS.
pub struct Noise {
    pub unweighted_dbfs: f64,
    pub ccir_rms_dbfs: f64,
}

fn mean_square(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64
}

/// A full-scale sine has the mean square 1/2.
fn dbfs(mean_square: f64) -> f64 {
    10.0 * (2.0 * mean_square).log10()
}

/// Takes a constant out of `x`, and the sine at `hz` that fits best together with it. Returns the mean square of that sine.
fn take_out(x: &mut [f64], fs: f64, hz: Option<f64>) -> f64 {
    let parts = if hz.is_some() { 3 } else { 1 };
    let turn = hz.unwrap_or(0.0) / fs;
    let basis = |k: usize| {
        let (s, c) = (2.0 * PI * (turn * k as f64).fract()).sin_cos();
        [1.0, s, c]
    };
    // the normal equations, with the right side in the last column
    let mut m = [[0.0f64; 4]; 3];
    for (k, v) in x.iter().enumerate() {
        let b = basis(k);
        for i in 0..parts {
            for j in 0..parts {
                m[i][j] += b[i] * b[j];
            }
            m[i][3] += b[i] * v;
        }
    }
    for i in 0..parts {
        let row = m[i];
        for (j, other) in m.iter_mut().enumerate().take(parts) {
            if j != i {
                let f = other[i] / row[i];
                other.iter_mut().zip(row).for_each(|(o, r)| *o -= f * r);
            }
        }
    }
    let mut w = [0.0; 3];
    for i in 0..parts {
        w[i] = m[i][3] / m[i][i];
    }
    for (k, v) in x.iter_mut().enumerate() {
        let b = basis(k);
        *v -= w[0] * b[0] + w[1] * b[1] + w[2] * b[2];
    }
    (w[1] * w[1] + w[2] * w[2]) / 2.0
}

/// `x` without what the notch at `hz` needs to settle, and as many whole periods of the tone as are left: harmonics have their
/// right level, and do not count together, only over whole periods.
fn notched(x: &[f64], fs: f64, hz: f64) -> Result<Vec<f64>> {
    let mut y = notch(x, fs, hz)?;
    let period = fs / hz;
    let whole = ((y.len() as f64 / period).floor() * period).round() as usize;
    if whole > 0 {
        y.drain(..y.len().saturating_sub(whole));
    }
    Ok(y)
}

/// THD+N of the tone `hz` in `x`: what low-pass and notch leave, unweighted, against the whole level behind the low-pass. A
/// constant offset is not counted.
pub fn thdn(x: &[f64], fs: f64, hz: f64) -> Result<Thdn> {
    let mut rest = low_pass(x, fs)?;
    let tone = take_out(&mut rest, fs, Some(hz));
    let total_dbfs = dbfs(tone + mean_square(&rest));
    let rest_dbfs = dbfs(mean_square(&notched(&rest, fs, hz)?));
    Ok(Thdn {
        total_dbfs,
        rest_dbfs,
    })
}

/// The noise in `x` behind the low-pass, and CCIR-RMS weighted. With `hz` a tone at that frequency is taken out by the notch. A
/// constant offset is not counted.
pub fn noise(x: &[f64], fs: f64, hz: Option<f64>) -> Result<Noise> {
    let mut rest = low_pass(x, fs)?;
    take_out(&mut rest, fs, hz);
    if let Some(hz) = hz {
        rest = notched(&rest, fs, hz)?;
    }
    Ok(Noise {
        unweighted_dbfs: dbfs(mean_square(&rest)),
        ccir_rms_dbfs: dbfs(mean_square(&ccir_weighted(&rest, fs)?)),
    })
}

/// One part of the test signal; no tone is dither alone. Times are in seconds.
struct Part {
    tone: Option<(f64, f64)>,
    start: f64,
    read: f64,
}

impl Part {
    fn end(&self) -> f64 {
        self.start + self.read + TAIL_S
    }
}

/// Dither alone, the tone for the dynamic range, then the levels from the lowest up, then the tones of each of `TONES_DBFS`.
fn parts() -> Vec<Part> {
    let mut tones = vec![None, Some((TONE_HZ, RANGE_DBFS))];
    tones.extend(levels().map(|l| Some((TONE_HZ, l))));
    for l in TONES_DBFS {
        tones.extend(octaves(20_000.0).into_iter().map(|hz| Some((hz, l))));
    }
    let mut at = 0.0;
    tones
        .into_iter()
        .enumerate()
        .map(|(i, tone)| {
            let read = match tone {
                Some((hz, _)) if i > 1 => TONE_S + SETTLE_PERIODS / hz,
                _ => NOISE_S,
            };
            let start = at + LEAD_S;
            let part = Part { tone, start, read };
            at = part.end();
            part
        })
        .collect()
}

fn levels() -> impl Iterator<Item = f64> {
    let steps = (-LOWEST_DBFS / STEP_DB) as usize;
    (0..=steps).map(|i| LOWEST_DBFS + STEP_DB * i as f64)
}

/// The test signal at `rate`. Another `seed` gives other dither. Made in pieces, so that the memory for it is its own size.
fn signal(parts: &[Part], rate: u32, seed: u64) -> Result<Vec<f64>> {
    let fs = f64::from(rate);
    let mut x = vec![];
    let ends = parts.iter().map(Part::end);
    let last = parts.last().map_or(0.0, Part::end) + END_S;
    let tones = parts.iter().map(|p| p.tone).chain([None]);
    for (i, (tone, end)) in tones.zip(ends.chain([last])).enumerate() {
        let n = (end * fs).round() as usize - x.len();
        let clean = match tone {
            Some((hz, level)) => undithered(hz, level, BITS, fs, n)?,
            None => vec![0.0; n],
        };
        x.extend(dithered(&clean, BITS, seed + i as u64)?);
    }
    Ok(x)
}

/// All readings of one channel.
struct Readings {
    idle: Noise,
    beside_tone: Noise,
    /// One for each part from the third on.
    tones: Vec<Thdn>,
}

/// Reads the parts from `y`, which comes `delay` seconds late.
fn read(parts: &[Part], y: &[f64], rate: u32, delay: f64, ctl: &dyn Control) -> Result<Readings> {
    let fs = f64::from(rate);
    let piece = |p: &Part| {
        let at = ((p.start + delay) * fs).round();
        let n = (p.read * fs) as usize;
        let from = (at >= 0.0).then_some(at as usize);
        from.and_then(|a| y.get(a..a + n))
            .ok_or_else(|| Error::Format("the output ends before the last tone".into()))
    };
    let tones = parts[2..]
        .iter()
        .map(|p| {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            thdn(piece(p)?, fs, p.tone.map_or(TONE_HZ, |t| t.0))
        })
        .collect::<Result<_>>()?;
    Ok(Readings {
        idle: noise(piece(&parts[0])?, fs, None)?,
        beside_tone: noise(piece(&parts[1])?, fs, Some(TONE_HZ))?,
        tones,
    })
}

/// `got` of the output beside `floor` of the test signal.
fn above_floor(got: f64, floor: f64) -> bool {
    got > floor + FLOOR_MARGIN_DB
}

fn figures(parts: &[Part], got: &Readings, test: &Readings) -> Value {
    let rows: Vec<Value> = parts[2..]
        .iter()
        .zip(got.tones.iter().zip(&test.tones))
        .map(|(p, (g, t))| {
            let (hz, input) = p.tone.unwrap_or_default();
            let (ratio, floor) = (g.ratio_db(), t.ratio_db());
            json!({
                "hz": hz,
                "input_dbfs": input,
                "output_dbfs": db_value(g.total_dbfs),
                "thdn_db": db_value(ratio),
                "floor_db": db_value(floor),
                "at_floor": !ratio.is_nan() && !above_floor(ratio, floor),
            })
        })
        .collect();
    let steps = levels().count();
    let (by_level, by_frequency) = rows.split_at(steps);
    let output = |dbfs: f64| levels().position(|l| l == dbfs).map(|i| &got.tones[i]);
    let (full, reference) = (output(0.0), output(GAIN_DBFS));
    let total = |t: Option<&Thdn>| t.map_or(f64::NAN, |t| t.total_dbfs);
    let gain = total(reference) - GAIN_DBFS;
    let short = gain - total(full);
    let distortion = full.map_or(f64::NAN, Thdn::ratio_db);

    let range = |full: f64, noise: f64| full - noise;
    let (dr, dr_test) = (
        range(total(full), got.beside_tone.ccir_rms_dbfs),
        range(0.0, test.beside_tone.ccir_rms_dbfs),
    );
    let idle_floor = test.idle.ccir_rms_dbfs + gain;
    json!({
        "tested": true,
        "band_hz": [20, crate::aes17::BAND_EDGE_HZ],
        "notch_q": crate::aes17::NOTCH_Q,
        "input_bits": BITS,
        "full_scale": {
            "output_dbfs": db_value(total(full)),
            "short_by_db": db_value(short),
            "thdn_db": db_value(distortion),
            "comes_through": distortion <= LIMIT_THDN_DB && short <= LIMIT_SHORT_DB,
        },
        "thdn_against_level": by_level,
        "thdn_against_frequency": by_frequency,
        "dynamic_range": {
            "input_dbfs": RANGE_DBFS,
            "ccir_rms_db": db_value(dr),
            "unweighted_db": db_value(range(total(full), got.beside_tone.unweighted_dbfs)),
            "highest_that_can_be_read_db": db_value(dr_test),
            "at_floor": dr >= dr_test - FLOOR_MARGIN_DB,
        },
        "idle_noise": {
            "ccir_rms_dbfs": db_value(got.idle.ccir_rms_dbfs),
            "unweighted_dbfs": db_value(got.idle.unweighted_dbfs),
            "floor_db": db_value(idle_floor),
            "at_floor": !above_floor(got.idle.ccir_rms_dbfs, idle_floor),
        },
    })
}

/// The figures of a converter, one result for each channel. `delays` holds how late each channel comes, in seconds. All channels
/// play the same tones, each with its own dither. What cannot be measured has `tested` false and the reason in `why`.
pub(crate) fn measure(
    with: &Convert,
    (from, to): (u32, u32),
    delays: &[f64],
    ctl: &dyn Control,
) -> Result<Vec<Value>> {
    let not = |why: String| json!({"tested": false, "why": why});
    if from.min(to) < MIN_RATE {
        let why = format!("the band up to 20 kHz needs rates of {MIN_RATE} Hz or more");
        return Ok(vec![not(why); delays.len()]);
    }
    let parts = parts();
    let x = (0..delays.len() as u64)
        .map(|c| signal(&parts, from, 1000 * (c + 1)))
        .collect::<Result<Vec<_>>>()?;
    let test = read(&parts, &x[0], from, 0.0, ctl)?;
    let mut work = crate::device::Work::new(None)?;
    let converted = convert_channels(&x, from, to, with, &mut work);
    drop(x);
    let y = match converted {
        Ok((y, _)) => y,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(e) => return Ok(vec![not(e.to_string()); delays.len()]),
    };
    y.iter()
        .zip(delays)
        .map(|(y, &delay)| match read(&parts, y, to, delay, ctl) {
            Ok(r) => Ok(figures(&parts, &r, &test)),
            Err(Error::Cancelled) => Err(Error::Cancelled),
            Err(e) => Ok(not(e.to_string())),
        })
        .collect()
}

/// The figures as lines of a table: name and text.
pub(crate) fn lines(r: &Value) -> Vec<(&'static str, String)> {
    if let Some(why) = r["why"].as_str() {
        return vec![("notch figures", format!("not tested: {why}"))];
    }
    let Some(by_level) = r["thdn_against_level"].as_array() else {
        return vec![];
    };
    let num = |v: &Value| db_of(v).map_or("none".into(), |x| format!("{x:.1}"));
    // an upper limit has a less-than sign, the lower limit of a range the other one
    let limit = |v: &Value, key: &str, sign: &str| {
        let sign = if v["at_floor"] == true && v[key] != SILENT {
            sign
        } else {
            ""
        };
        format!("{sign}{}", num(&v[key]))
    };
    let thdn = |v: &Value| limit(v, "thdn_db", "<");
    let highest = |dbfs: f64| {
        r["thdn_against_frequency"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["input_dbfs"] == dbfs && db_of(&v["thdn_db"]).is_some())
            .max_by(|a, b| {
                let of = |v: &Value| db_of(&v["thdn_db"]).unwrap_or(f64::NEG_INFINITY);
                of(a).total_cmp(&of(b))
            })
            .map_or("none".into(), |v| {
                let hz = v["hz"].as_f64().unwrap_or(f64::NAN);
                format!("{} dB at {hz:.0} Hz", thdn(v))
            })
    };
    let mut out = vec![(
        "THD+N, notch",
        format!(
            "{} dB at 997 Hz and 0 dBFS; highest from 20 Hz to 20 kHz: {} (-1 dBFS), {} (-20 dBFS)",
            by_level.last().map_or("none".into(), thdn),
            highest(-1.0),
            highest(-20.0)
        ),
    )];
    if r["full_scale"]["comes_through"] == false {
        out.push((
            "",
            format!(
                "0 dBFS does not come through: {} dB short, THD+N {} dB",
                num(&r["full_scale"]["short_by_db"]),
                num(&r["full_scale"]["thdn_db"])
            ),
        ));
    }
    let d = &r["dynamic_range"];
    out.push((
        "dynamic range",
        format!(
            "{} dB CCIR-RMS, {} dB unweighted, beside 997 Hz at -60 dBFS",
            limit(d, "ccir_rms_db", ">"),
            num(&d["unweighted_db"])
        ),
    ));
    let i = &r["idle_noise"];
    out.push((
        "idle noise",
        format!(
            "{} dBFS CCIR-RMS, {} dBFS unweighted, with dither alone at the input",
            limit(i, "ccir_rms_dbfs", "<"),
            num(&i["unweighted_dbfs"])
        ),
    ));
    out
}

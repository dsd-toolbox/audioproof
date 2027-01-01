//! THD+N, dynamic range, idle noise, maximum level and intermodulation of a PCM converter (class D and E), read through the
//! filters of [`crate::aes17`] as an analyser does it: a low-pass for the band up to 20 kHz, a notch that takes the tone out, and
//! CCIR-RMS weighting for noise.
//!
//! These figures stand beside the ones of [`crate::resampler`] and [`crate::pcm_stage`], which are read from lines of a spectrum,
//! and have names of their own. They carry no clause of AES17-2020: `docs/aes17.md` lists the conditions they were made with.
//!
//! **Signal.** One file with triangular dither of one step at 32 bits, the word length of the file: first the dither alone, then
//! 997 Hz at -60 dBFS, then 997 Hz from -80 dBFS up to full scale in steps of 10 dB, then tones from 20 Hz to 20 kHz in steps of
//! an octave at most, at -20 and at -1 dBFS, then two pairs of tones whose peak is full scale. The converter settles before each
//! part is read.
//!
//! **Maximum level.** When full scale does not come through, two more files of 997 Hz look for the highest level that does, in steps
//! of 1 and then of 0.1 dB, and a third one goes down from there in steps of 10 dB. The highest level that passes counts, also when
//! a lower one between did not.
//!
//! **Intermodulation** is read from single lines of a spectrum over whole seconds. All tones are whole numbers of Hz, so they fall
//! on lines, and no window is needed. The floor of a line is the noise in the lines beside it.
//!
//! **Notch.** The sine that fits the tone best is taken out before the notch. A notch leaves nothing of a steady tone, so the
//! reading is the same, but the filter need not settle on a tone that is 180 dB louder than the rest, nor calculate with it.
//!
//! **Floor.** The test signal is read in the same way before it is converted. No converter can read better than that.

use crate::aes17::{ccir_weighted, dithered, highest_peak, low_pass, notch, undithered, TONE_HZ};
use crate::control::Control;
use crate::error::{Error, Result};
use crate::levels::{db_of, db_value, SILENT};
use crate::resampler::{convert_channels, octaves, Convert};
use dsd_signal::fft::rfft;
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
/// The search for the highest level that comes through: nine levels in each of these steps.
const SEARCH_STEPS_DB: [f64; 2] = [1.0, 0.1];

/// Seconds before a part is read, after it, and after the last part.
const LEAD_S: f64 = 0.3;
const TAIL_S: f64 = 0.1;
const END_S: f64 = 0.5;
/// What is read of a noise part, and of a tone part once the notch has settled.
const NOISE_S: f64 = 4.2;
const TONE_S: f64 = 0.5;
/// What is read of two tones: a whole second and what the low-pass needs.
const PAIR_S: f64 = 1.1;
/// The notch settles in this many periods of its tone.
const SETTLE_PERIODS: f64 = 15.0;

/// Two tones and what is read beside them, in Hz. Each tone has its part of full scale; together they peak there.
struct Pair {
    tones: [(u32, f64); 2],
    /// The tone that the products are read against.
    against: u32,
    products: [u32; 2],
}

/// The difference and the lower third-order product. The upper one, 22 kHz, is outside the band.
const DIFFERENCE: Pair = Pair {
    tones: [(18_000, 0.5), (20_000, 0.5)],
    against: 18_000,
    products: [2_000, 16_000],
};
/// The first sideband on each side of the upper tone.
const MODULATION: Pair = Pair {
    tones: [(41, 0.8), (7_993, 0.2)],
    against: 7_993,
    products: [7_952, 8_034],
};
/// The floor of a line is the mean power of the lines this far from it on both sides, in Hz.
const BESIDE_HZ: std::ops::RangeInclusive<usize> = 5..=20;
/// A product less than this above its floor is an upper limit.
const LINE_MARGIN_DB: f64 = 12.0;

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

/// One product of two tones.
pub struct Product {
    pub hz: f64,
    /// Against the reference tone.
    pub db: f64,
    /// The noise beside it, in the same unit.
    pub floor_db: f64,
}

/// The products of two tones.
pub struct Imd {
    /// The level of the reference tone.
    pub reference_dbfs: f64,
    pub products: Vec<Product>,
}

impl Imd {
    /// All products together, as the root of the sum of squares; not a number for silence.
    pub fn sum_db(&self) -> f64 {
        power_sum(self.products.iter().map(|p| p.db))
    }

    /// Their floors together.
    pub fn floor_db(&self) -> f64 {
        power_sum(self.products.iter().map(|p| p.floor_db))
    }
}

fn power_sum(db: impl Iterator<Item = f64>) -> f64 {
    10.0 * db.map(|v| 10f64.powf(v / 10.0)).sum::<f64>().log10()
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

/// Difference-frequency distortion: 2 and 16 kHz against 18 kHz, for equal tones at 18 and 20 kHz. `x` holds a second or more.
pub fn difference_frequency(x: &[f64], fs: f64) -> Result<Imd> {
    intermodulation(x, fs, &DIFFERENCE)
}

/// Modulation distortion: 7952 and 8034 Hz against 7993 Hz, for 41 and 7993 Hz at 4:1. `x` holds a second or more.
pub fn modulation(x: &[f64], fs: f64) -> Result<Imd> {
    intermodulation(x, fs, &MODULATION)
}

fn intermodulation(x: &[f64], fs: f64, pair: &Pair) -> Result<Imd> {
    let y = low_pass(x, fs)?;
    let rate = fs as usize;
    let seconds = y.len() / rate;
    if seconds == 0 || rate as f64 != fs {
        return Err(Error::Invalid(
            "the products of two tones need a whole second at a rate of whole Hz".into(),
        ));
    }
    let n = seconds * rate;
    let spectrum = rfft(&y[y.len() - n..], n);
    let power = |hz: usize| spectrum[hz * seconds].norm_sqr();
    let reference = power(pair.against as usize);
    let against = |p: f64| 10.0 * (p / reference).log10();
    let products = pair
        .products
        .iter()
        .map(|&hz| {
            let line = hz as usize;
            let beside: f64 = BESIDE_HZ
                .map(|d| (power(line - d) + power(line + d)) / 2.0)
                .sum();
            Product {
                hz: f64::from(hz),
                db: against(power(line)),
                floor_db: against(beside / BESIDE_HZ.count() as f64),
            }
        })
        .collect();
    // a sine has the amplitude 2 |X| / n
    Ok(Imd {
        reference_dbfs: 10.0 * (4.0 * reference).log10() - 20.0 * (n as f64).log10(),
        products,
    })
}

/// What a part of the test signal holds under its dither.
#[derive(Clone, Copy)]
enum Played {
    Nothing,
    /// Hz and dBFS.
    Tone(f64, f64),
    Two(&'static Pair),
}

/// One part of the test signal. Times are in seconds.
struct Part {
    played: Played,
    start: f64,
    read: f64,
}

impl Part {
    fn end(&self) -> f64 {
        self.start + self.read + TAIL_S
    }
}

/// These many seconds are read of each, one after the other.
fn schedule(all: impl IntoIterator<Item = (Played, f64)>) -> Vec<Part> {
    let mut at = 0.0;
    all.into_iter()
        .map(|(played, read)| {
            let start = at + LEAD_S;
            let part = Part {
                played,
                start,
                read,
            };
            at = part.end();
            part
        })
        .collect()
}

fn tone(hz: f64, dbfs: f64) -> (Played, f64) {
    (Played::Tone(hz, dbfs), TONE_S + SETTLE_PERIODS / hz)
}

/// Dither alone, the tone for the dynamic range, then the levels from the lowest up, then the tones of each of `TONES_DBFS`, then
/// the two pairs.
fn parts() -> Vec<Part> {
    let mut all = vec![
        (Played::Nothing, NOISE_S),
        (Played::Tone(TONE_HZ, RANGE_DBFS), NOISE_S),
    ];
    all.extend(levels().map(|l| tone(TONE_HZ, l)));
    for l in TONES_DBFS {
        all.extend(octaves(20_000.0).into_iter().map(|hz| tone(hz, l)));
    }
    all.extend([&DIFFERENCE, &MODULATION].map(|p| (Played::Two(p), PAIR_S)));
    schedule(all)
}

fn levels() -> impl Iterator<Item = f64> {
    let steps = (-LOWEST_DBFS / STEP_DB) as usize;
    (0..=steps).map(|i| LOWEST_DBFS + STEP_DB * i as f64)
}

/// Two tones that leave just the room for the dither at their peak.
fn two(pair: &Pair, rate: u32, n: usize) -> Result<Vec<f64>> {
    let most = highest_peak(BITS)?;
    let turn =
        |hz: u32, k: usize| (u64::from(hz) * k as u64 % u64::from(rate)) as f64 / f64::from(rate);
    Ok((0..n)
        .map(|k| {
            let sum: f64 = pair
                .tones
                .iter()
                .map(|&(hz, share)| share * (2.0 * PI * turn(hz, k)).sin())
                .sum();
            (most * sum).clamp(-most, most)
        })
        .collect())
}

/// The test signal at `rate`. Another `seed` gives other dither. Made in pieces, so that the memory for it is its own size.
fn signal(parts: &[Part], rate: u32, seed: u64) -> Result<Vec<f64>> {
    let fs = f64::from(rate);
    let mut x = vec![];
    let ends = parts.iter().map(Part::end);
    let last = parts.last().map_or(0.0, Part::end) + END_S;
    let played = parts.iter().map(|p| p.played).chain([Played::Nothing]);
    for (i, (played, end)) in played.zip(ends.chain([last])).enumerate() {
        let n = (end * fs).round() as usize - x.len();
        let clean = match played {
            Played::Tone(hz, level) => undithered(hz, level, BITS, fs, n)?,
            Played::Two(pair) => two(pair, rate, n)?,
            Played::Nothing => vec![0.0; n],
        };
        x.extend(dithered(&clean, BITS, seed + i as u64)?);
    }
    Ok(x)
}

/// All readings of one channel.
struct Readings {
    idle: Noise,
    beside_tone: Noise,
    /// One for each part with one tone, from the third part on.
    tones: Vec<Thdn>,
    difference: Imd,
    modulation: Imd,
}

/// What is read of the part `p` in `y`, which comes `delay` seconds late.
fn piece<'a>(y: &'a [f64], p: &Part, rate: u32, delay: f64) -> Result<&'a [f64]> {
    let fs = f64::from(rate);
    let at = ((p.start + delay) * fs).round();
    let n = (p.read * fs) as usize;
    let from = (at >= 0.0).then_some(at as usize);
    from.and_then(|a| y.get(a..a + n))
        .ok_or_else(|| Error::Format("the output ends before the last tone".into()))
}

/// THD+N of every part that holds one tone.
fn read_tones(
    parts: &[Part],
    y: &[f64],
    rate: u32,
    delay: f64,
    ctl: &dyn Control,
) -> Result<Vec<Thdn>> {
    let mut out = vec![];
    for p in parts {
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        if let Played::Tone(hz, _) = p.played {
            out.push(thdn(piece(y, p, rate, delay)?, f64::from(rate), hz)?);
        }
    }
    Ok(out)
}

/// Reads the parts from `y`, which comes `delay` seconds late.
fn read(parts: &[Part], y: &[f64], rate: u32, delay: f64, ctl: &dyn Control) -> Result<Readings> {
    let fs = f64::from(rate);
    let part = |i: usize| piece(y, &parts[i], rate, delay);
    let pairs = parts.len() - 2;
    Ok(Readings {
        idle: noise(part(0)?, fs, None)?,
        beside_tone: noise(part(1)?, fs, Some(TONE_HZ))?,
        tones: read_tones(&parts[2..], y, rate, delay, ctl)?,
        difference: difference_frequency(part(pairs)?, fs)?,
        modulation: modulation(part(pairs + 1)?, fs)?,
    })
}

/// `got` of the output beside `floor` of the test signal.
fn above_floor(got: f64, floor: f64) -> bool {
    got > floor + FLOOR_MARGIN_DB
}

/// One row of THD+N: `got` of the output and `test` of the test signal.
fn thdn_row(hz: f64, input: f64, got: &Thdn, test: &Thdn) -> Value {
    let (ratio, floor) = (got.ratio_db(), test.ratio_db());
    json!({
        "hz": hz,
        "input_dbfs": input,
        "output_dbfs": db_value(got.total_dbfs),
        "thdn_db": db_value(ratio),
        "floor_db": db_value(floor),
        "at_floor": !ratio.is_nan() && !above_floor(ratio, floor),
    })
}

fn imd_figures(pair: &Pair, got: &Imd) -> Value {
    let (sum, floor) = (got.sum_db(), got.floor_db());
    let products: Vec<Value> = got
        .products
        .iter()
        .map(|p| json!({"hz": p.hz, "db": db_value(p.db), "floor_db": db_value(p.floor_db)}))
        .collect();
    json!({
        "tones_hz": pair.tones.map(|t| t.0),
        "reference_hz": pair.against,
        "reference_dbfs": db_value(got.reference_dbfs),
        "imd_db": db_value(sum),
        "floor_db": db_value(floor),
        "at_floor": sum <= floor + LINE_MARGIN_DB,
        "products": products,
    })
}

/// The level of the output against that of the input, read at `GAIN_DBFS`.
fn gain_db(got: &Readings) -> f64 {
    let at = levels().position(|l| l == GAIN_DBFS);
    at.map_or(f64::NAN, |i| got.tones[i].total_dbfs - GAIN_DBFS)
}

/// Does 997 Hz at `input` come through: is THD+N low enough, and the output not short of what the gain makes of it?
fn comes_through(input: f64, got: &Thdn, gain: f64) -> bool {
    got.ratio_db() <= LIMIT_THDN_DB && input + gain - got.total_dbfs <= LIMIT_SHORT_DB
}

/// The highest level at which 997 Hz comes through, and THD+N from there down in steps of `STEP_DB`, against the output level.
/// `play` converts 997 Hz at some levels and reads the output and the test signal.
fn maximum_level(
    got: &Readings,
    by_level: &Value,
    play: impl Fn(&[f64]) -> Result<Vec<(Thdn, Thdn)>>,
) -> Result<(Value, Value)> {
    let gain = gain_db(got);
    let first: Vec<(f64, f64)> = levels()
        .zip(&got.tones)
        .filter(|(l, t)| comes_through(*l, t, gain))
        .map(|(l, t)| (l, t.total_dbfs))
        .collect();
    let Some(&(mut input, mut output)) = first.last() else {
        let why = format!("997 Hz comes through at no level from {LOWEST_DBFS} to 0 dBFS");
        return Ok((json!({"found": false, "why": why}), json!([])));
    };
    let at_full_scale = input == 0.0;
    let mut rows = by_level.clone();
    if !at_full_scale {
        for step in SEARCH_STEPS_DB {
            let tried: Vec<f64> = (1..10)
                .map(|k| ((input + step * f64::from(k)) * 10.0).round() / 10.0)
                .collect();
            for (&l, (t, _)) in tried.iter().zip(&play(&tried)?) {
                if comes_through(l, t, gain) {
                    (input, output) = (l, t.total_dbfs);
                }
            }
        }
        let mut down: Vec<f64> = (0..)
            .map(|k| input - STEP_DB * f64::from(k))
            .take_while(|&l| l >= LOWEST_DBFS)
            .collect();
        down.reverse();
        rows = down
            .iter()
            .zip(play(&down)?)
            .map(|(&l, (g, t))| thdn_row(TONE_HZ, l, &g, &t))
            .collect();
    }
    let level = json!({
        "found": true,
        "input_dbfs": input,
        "output_dbfs": db_value(output),
        "at_full_scale": at_full_scale,
        "step_db": SEARCH_STEPS_DB[1],
        "limit_thdn_db": LIMIT_THDN_DB,
        "limit_short_db": LIMIT_SHORT_DB,
    });
    Ok((level, rows))
}

fn figures(parts: &[Part], got: &Readings, test: &Readings) -> Value {
    let rows: Vec<Value> = parts[2..]
        .iter()
        .filter_map(|p| match p.played {
            Played::Tone(hz, input) => Some((hz, input)),
            _ => None,
        })
        .zip(got.tones.iter().zip(&test.tones))
        .map(|((hz, input), (g, t))| thdn_row(hz, input, g, t))
        .collect();
    let steps = levels().count();
    let (by_level, by_frequency) = rows.split_at(steps);
    let full = &got.tones[steps - 1];
    let gain = gain_db(got);

    let range = |full: f64, noise: f64| full - noise;
    let (dr, dr_test) = (
        range(full.total_dbfs, got.beside_tone.ccir_rms_dbfs),
        range(0.0, test.beside_tone.ccir_rms_dbfs),
    );
    let idle_floor = test.idle.ccir_rms_dbfs + gain;
    json!({
        "tested": true,
        "band_hz": [20, crate::aes17::BAND_EDGE_HZ],
        "notch_q": crate::aes17::NOTCH_Q,
        "input_bits": BITS,
        "full_scale": {
            "output_dbfs": db_value(full.total_dbfs),
            "short_by_db": db_value(gain - full.total_dbfs),
            "thdn_db": db_value(full.ratio_db()),
            "comes_through": comes_through(0.0, full, gain),
        },
        "thdn_against_level": by_level,
        "thdn_against_frequency": by_frequency,
        "dynamic_range": {
            "input_dbfs": RANGE_DBFS,
            "ccir_rms_db": db_value(dr),
            "unweighted_db": db_value(range(full.total_dbfs, got.beside_tone.unweighted_dbfs)),
            "highest_that_can_be_read_db": db_value(dr_test),
            "at_floor": dr >= dr_test - FLOOR_MARGIN_DB,
        },
        "idle_noise": {
            "ccir_rms_dbfs": db_value(got.idle.ccir_rms_dbfs),
            "unweighted_dbfs": db_value(got.idle.unweighted_dbfs),
            "floor_db": db_value(idle_floor),
            "at_floor": !above_floor(got.idle.ccir_rms_dbfs, idle_floor),
        },
        "difference_frequency": imd_figures(&DIFFERENCE, &got.difference),
        "modulation": imd_figures(&MODULATION, &got.modulation),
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
    let (x, y) = match play(with, (from, to), &parts, delays.len(), 0) {
        Ok(v) => v,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(e) => return Ok(vec![not(e.to_string()); delays.len()]),
    };
    let test = read(&parts, &x[0], from, 0.0, ctl)?;
    drop(x);
    let readings: Vec<Result<Readings>> = y
        .iter()
        .zip(delays)
        .map(|(y, &delay)| read(&parts, y, to, delay, ctl))
        .collect();
    drop(y);
    // all channels play the levels of the one that is read, as a limiter may act on all of them together
    let at_levels = |channel: usize, inputs: &[f64]| -> Result<Vec<(Thdn, Thdn)>> {
        let parts = schedule(inputs.iter().map(|&l| tone(TONE_HZ, l)));
        let (x, y) = play(with, (from, to), &parts, delays.len(), 500)?;
        let got = read_tones(&parts, &y[channel], to, delays[channel], ctl)?;
        let test = read_tones(&parts, &x[channel], from, 0.0, ctl)?;
        Ok(got.into_iter().zip(test).collect())
    };
    readings
        .into_iter()
        .enumerate()
        .map(|(channel, r)| {
            let r = match r {
                Ok(r) => r,
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => return Ok(not(e.to_string())),
            };
            let mut f = figures(&parts, &r, &test);
            let found = maximum_level(&r, &f["thdn_against_level"], |l| at_levels(channel, l));
            let (level, rows) = match found {
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => (json!({"found": false, "why": e.to_string()}), json!([])),
                Ok(v) => v,
            };
            f["maximum_level"] = level;
            f["thdn_against_output_level"] = rows;
            Ok(f)
        })
        .collect()
}

/// The channels of a file, each with its samples.
type Channels = Vec<Vec<f64>>;

/// The test signal of `parts` for every channel, each with its own dither, and what the converter makes of it.
fn play(
    with: &Convert,
    (from, to): (u32, u32),
    parts: &[Part],
    channels: usize,
    seed: u64,
) -> Result<(Channels, Channels)> {
    let x = (1..=channels as u64)
        .map(|c| signal(parts, from, 1000 * c + seed))
        .collect::<Result<Channels>>()?;
    let mut work = crate::device::Work::new(None)?;
    let (y, _) = convert_channels(&x, from, to, with, &mut work)?;
    Ok((x, y))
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
    let m = &r["maximum_level"];
    out.push((
        "maximum level",
        match m["why"].as_str() {
            Some(why) => format!("not found: {why}"),
            None => format!(
                "{} dBFS in, {} dBFS out, at 997 Hz",
                num(&m["input_dbfs"]),
                num(&m["output_dbfs"])
            ),
        },
    ));
    out.push((
        "IMD",
        format!(
            "{} dB with 18 and 20 kHz, {} dB with 41 and 7993 Hz at 4:1",
            limit(&r["difference_frequency"], "imd_db", "<"),
            limit(&r["modulation"], "imd_db", "<")
        ),
    ));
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

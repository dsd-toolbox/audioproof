//! The stress test of class B and C: signals at full scale and 6 dB above it, and whether the converter comes back after them.
//!
//! One record is a quiet tone, one second of a loud signal, and the quiet tone again. The loud signals repeat every 50 ms, so all
//! their energy lies at multiples of 20 Hz ("lines"). What the output has between the lines is noise, and no reference is needed
//! to read it. The method has limits: limiting repeats with the signal and falls on the lines, so it shows in the level only; and
//! so does the noise of a modulator that falls into step with the signal.

use crate::analyse::{db, StabilityScan, SINE_REF_DB};
use crate::control::Control;
use crate::device::{failed_soon, Device, DeviceClass, DsdOut};
use crate::dsd::{write_file, DsdFile, Kind};
use crate::encodefile::encode_to_file;
use crate::error::{Error, Result};
use crate::levels::{amp_to_db, db_to_amp, db_value, ref_dbfs};
use crate::measure::Chain;
use crate::modulator::interpolate;
use crate::rng::Pcg64;
use dsd_signal::conv::{fftconvolve, Mode};
use dsd_signal::fft::rfft;
use dsd_signal::fir::firwin_bandpass;
use dsd_signal::window::Window;
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::time::Instant;

/// The PCM rates of the full profile. The other profiles play the input rate of the run alone.
pub const RATES: [u32; 8] = [
    44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000,
];

/// An output with equal bits for longer than this stands still: four times the 0.5 ms run of a 1 kHz square wave, and equal to
/// one half-period of 250 Hz.
pub const STUCK_MS: f64 = 2.0;
/// A constant offset above this part of full scale is a fault: 5 % leaves wide margin above the small DC drift of a working
/// modulator while still catching a biased output far below a full rail.
pub const OFFSET_LIMIT: f64 = 0.05;

/// Repeats of a loud signal in a second.
const REPEATS: u32 = 20;
/// The rate the output is analysed at.
const RATE: u32 = 88_200;
/// Repeats that are analysed: 0.8 s.
const PERIODS: usize = 16;
const TONE_HZ: u32 = 1000;
/// Tenths of a second: the quiet tone before, the loud signal, the quiet tone after.
const PARTS: [u32; 3] = [7, 10, 10];
const BEFORE_S: f64 = PARTS[0] as f64 / 10.0;
const LOUD_S: f64 = PARTS[1] as f64 / 10.0;
const AFTER_S: f64 = PARTS[2] as f64 / 10.0;
/// From the start of the loud signal to the part of it that is analysed, so the onset transient has passed.
const SETTLE_S: f64 = 0.15;
/// The step in which the noise is followed after the loud signal (20 whole periods of the 1 kHz tone, so its sine and cosine are
/// orthogonal), and the time after its end that is left out: the filters ring.
const WINDOW_S: f64 = 0.02;
const EDGE_S: f64 = 0.02;
/// The noise is back when it is no more than this above the noise from before (3 dB is double the noise power, the same limit as
/// `overload_recovery` in `measure.rs`, and well above the window-to-window spread of 20 ms noise), and the tone when it is within
/// 1 dB of its level from before (catches a sustained gain shift or mute without tripping on minor settling).
const NOISE_BACK_DB: f64 = 3.0;
const TONE_BACK_DB: f64 = 1.0;
/// Less than this of the signal in the output is silence: matches `LOWEST_LEVEL_DB` in `measure.rs`, far below normal limiting.
const LOST_DB: f64 = -40.0;
/// The same for the quiet tone after the loud signal, against before: 20 dB down puts the -60 dB SACD tone below -80 dB SACD.
const GONE_DB: f64 = -20.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Square,
    RandomSigns,
    WhiteNoise,
    ClippedSine,
    Tone20k,
    Tones19k20k,
}

pub const SIGNALS: [Signal; 6] = [
    Signal::Square,
    Signal::RandomSigns,
    Signal::WhiteNoise,
    Signal::ClippedSine,
    Signal::Tone20k,
    Signal::Tones19k20k,
];

impl Signal {
    /// Its name in the result.
    pub fn name(self) -> &'static str {
        match self {
            Signal::Square => "square 1 kHz",
            Signal::RandomSigns => "random signs",
            Signal::WhiteNoise => "white noise",
            Signal::ClippedSine => "clipped sine 1 kHz",
            Signal::Tone20k => "20 kHz",
            Signal::Tones19k20k => "19+20 kHz",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Signal::Square => "square",
            Signal::RandomSigns => "signs",
            Signal::WhiteNoise => "white",
            Signal::ClippedSine => "clipped",
            Signal::Tone20k => "20k",
            Signal::Tones19k20k => "19k20k",
        }
    }

    /// One repeat (50 ms) at the rate `fs`, a multiple of 20 Hz, with peaks at full scale and without a constant part.
    pub fn period(self, fs: u32) -> Vec<f64> {
        let n = (fs / REPEATS) as usize;
        let tone = |hz: u32| (0..n).map(move |i| wave(i, hz, fs));
        match self {
            // whole numbers: where a sine crosses zero, its sign is a matter of the last bit
            Signal::Square => centred(
                (0..n as u64)
                    .map(|i| {
                        let phase = i * u64::from(TONE_HZ) % u64::from(fs);
                        if 2 * phase < u64::from(fs) {
                            1.0
                        } else {
                            -1.0
                        }
                    })
                    .collect(),
            ),
            Signal::RandomSigns => {
                let mut rng = Pcg64::seed(671);
                let mut x: Vec<f64> = (0..n)
                    .map(|_| if rng.random() < 0.5 { -1.0 } else { 1.0 })
                    .collect();
                let mut sum: f64 = x.iter().sum();
                // as many of one sign as of the other, or the signal itself has an offset
                while sum.abs() > 1.0 {
                    let i = ((rng.random() * n as f64) as usize).min(n - 1);
                    if x[i] * sum > 0.0 {
                        sum -= 2.0 * x[i];
                        x[i] = -x[i];
                    }
                }
                x
            }
            Signal::WhiteNoise => {
                let mut rng = Pcg64::seed(672);
                centred((0..n).map(|_| 2.0 * rng.random() - 1.0).collect())
            }
            Signal::ClippedSine => tone(TONE_HZ).map(|v| (2.0 * v).clamp(-1.0, 1.0)).collect(),
            Signal::Tone20k => tone(20_000).collect(),
            Signal::Tones19k20k => tone(19_000)
                .zip(tone(20_000))
                .map(|(a, b)| 0.5 * (a + b))
                .collect(),
        }
    }
}

/// The same without its constant part, and with its highest peak at full scale. At 44.1 kHz a square wave of 1 kHz has 221 samples
/// of one sign for 220 of the other.
fn centred(mut x: Vec<f64>) -> Vec<f64> {
    let mean = x.iter().sum::<f64>() / x.len() as f64;
    x.iter_mut().for_each(|v| *v -= mean);
    let top = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter_mut().for_each(|v| *v /= top);
    x
}

/// Sample `i` of a sine; the phase is reduced in whole numbers, so that every repeat has the same samples.
fn wave(i: usize, hz: u32, fs: u32) -> f64 {
    let phase = i as u64 * u64::from(hz) % u64::from(fs);
    (2.0 * PI * phase as f64 / f64::from(fs)).sin()
}

/// Samples of the three parts of a record at the rate `fs`.
fn parts(fs: u32) -> [usize; 3] {
    PARTS.map(|p| (u64::from(fs) * u64::from(p) / 10) as usize)
}

/// The quiet tone, for the length of a whole record.
fn quiet(fs: u32) -> Vec<f64> {
    let a = db_to_amp(ref_dbfs() - 60.0);
    (0..parts(fs).iter().sum())
        .map(|i| a * wave(i, TONE_HZ, fs))
        .collect()
}

/// The whole record for a class B device; `gain` is 1 for full scale and 2 for 6 dB above it.
pub fn record(signal: Signal, gain: f64, fs: u32) -> Vec<f64> {
    let [before, loud, _] = parts(fs);
    let mut x = quiet(fs);
    let one = signal.period(fs);
    for (v, s) in x[before..before + loud].iter_mut().zip(one.iter().cycle()) {
        *v = gain * s;
    }
    x
}

/// One repeat of a loud signal as DSD. The reference modulator does not survive full scale. This one is of second order and
/// its state is limited: it is noisy, but it always follows. The noise does not matter, because the same bits are repeated and
/// so it falls on the lines of the signal.
fn loud_bits(signal: Signal, dsd_rate: u32) -> Result<Vec<i8>> {
    const RUN_IN: usize = 3;
    let one = signal.period(RATE);
    let x = one.repeat(RUN_IN + 2);
    let u = interpolate(&x, (dsd_rate / RATE) as usize)?;
    let n = (dsd_rate / REPEATS) as usize;
    let (mut e1, mut e2) = (0.0f64, 0.0f64);
    let mut bits = Vec::with_capacity(u.len());
    for v in &u {
        let w = v.clamp(-1.0, 1.0) - 2.0 * e1 + e2;
        let bit = if w >= 0.0 { 1.0 } else { -1.0 };
        (e2, e1) = (e1, (bit - w).clamp(-2.0, 2.0));
        bits.push(bit as i8);
    }
    Ok(bits[RUN_IN * n..(RUN_IN + 1) * n].to_vec())
}

/// Level on the lines of a loud signal and noise between them, 20 Hz to 20 kHz, in dBFS. `y` is [`PERIODS`] whole repeats at
/// [`RATE`]. With the Hann window a line has three bins and no more; the noise of those is taken from the bins beside them.
fn lines_and_noise(y: &[f64]) -> (f64, f64) {
    let n = y.len();
    let w: Vec<f64> = (0..n)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos())
        .collect();
    let scale = 2.0 / (n as f64 * w.iter().map(|v| v * v).sum::<f64>());
    let x: Vec<f64> = y.iter().zip(&w).map(|(a, b)| a * b).collect();
    let top = (20_000 / REPEATS) as usize * PERIODS;
    let (mut lines, mut noise) = (0.0, 0.0);
    for (k, v) in rfft(&x, n)
        .iter()
        .enumerate()
        .take(top + 2)
        .skip(PERIODS - 1)
    {
        match k % PERIODS {
            0 | 1 => lines += v.norm_sqr(),
            r if r == PERIODS - 1 => lines += v.norm_sqr(),
            _ => noise += v.norm_sqr(),
        }
    }
    let noise = noise * PERIODS as f64 / (PERIODS - 3) as f64;
    let dbfs = |p: f64| db(p * scale) + SINE_REF_DB;
    (dbfs(lines), dbfs(noise))
}

/// The level of one repeat at any rate, 20 Hz to 20 kHz, in dBFS.
fn level_of(period: &[f64]) -> f64 {
    let n = period.len();
    let p: f64 = rfft(period, n)
        .iter()
        .skip(1)
        .take((20_000 / REPEATS) as usize)
        .map(|v| v.norm_sqr())
        .sum();
    db(2.0 * p / (n as f64 * n as f64)) + SINE_REF_DB
}

/// The quiet tone in steps of [`WINDOW_S`]: the noise beside it, 300 Hz to 20 kHz, and its amplitude.
struct Course {
    /// start of each step in seconds, its noise (rms), the amplitude of the tone
    steps: Vec<(f64, f64, f64)>,
}

impl Course {
    /// From `from` to `to` in seconds of the record `y`, which has the band of the tone and the noise only.
    fn read(y: &[f64], from: f64, to: f64) -> Course {
        let fs = f64::from(RATE);
        let w = (WINDOW_S * fs).round() as usize; // whole periods of the tone, so its sine and cosine are orthogonal
        let (a, b) = ((from * fs).round() as usize, (to * fs) as usize);
        let steps = (a..)
            .step_by(w)
            .take_while(|s| s + w <= b.min(y.len()))
            .map(|s| {
                let part = &y[s..s + w];
                let phase = |i: usize| 2.0 * PI * f64::from(TONE_HZ) * i as f64 / fs;
                let (mut p, mut q, mut c) = (0.0, 0.0, 0.0);
                for (i, v) in part.iter().enumerate() {
                    let (sin, cos) = phase(i).sin_cos();
                    p += v * sin;
                    q += v * cos;
                    c += v;
                }
                let half = w as f64 / 2.0;
                let (p, q, c) = (p / half, q / half, c / w as f64);
                let rest: f64 = part
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let (sin, cos) = phase(i).sin_cos();
                        (v - p * sin - q * cos - c).powi(2)
                    })
                    .sum();
                (s as f64 / fs, (rest / w as f64).sqrt(), p.hypot(q))
            })
            .collect();
        Course { steps }
    }

    /// Median noise (rms) and median amplitude of the tone.
    fn middle(&self) -> (f64, f64) {
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        (
            median(self.steps.iter().map(|s| s.1).collect()),
            median(self.steps.iter().map(|s| s.2).collect()),
        )
    }
}

/// Longest run of equal bits and the constant part of the bits, from `from` to `to` in seconds.
fn bits_between(out: &DsdOut, from: f64, to: f64, ctl: &dyn Control) -> Result<(u64, f64)> {
    let at = |s: f64| ((s * f64::from(out.rate)).round() as usize).min(out.samples());
    let mut scan = StabilityScan::new(28);
    out.for_each_piece(0, at(from), at(to), ctl, |b| scan.feed(b))?;
    let r = scan.report()?;
    Ok((
        r["longest_run"].as_u64().unwrap_or(0),
        2.0 * r["mean_density"].as_f64().unwrap_or(0.0) - 1.0,
    ))
}

/// The figures of one record. `out` is what the converter wrote, with its own level taken out of the decoding; `latency` its
/// delay in seconds, and `level_in` the level of the loud signal in dBFS.
fn analyse(out: &DsdOut, latency: f64, level_in: f64, ctl: &dyn Control) -> Result<Value> {
    let fs = f64::from(RATE);
    let y = out.decode(0, RATE, 20_000.0, ctl)?;
    let (start, end) = (BEFORE_S + latency, BEFORE_S + LOUD_S + latency);
    let last = (end + AFTER_S - latency.max(0.0)).min(y.len() as f64 / fs) - 0.03;
    let n = PERIODS * (RATE / REPEATS) as usize;
    let first = ((start + SETTLE_S) * fs).round() as usize;
    if last < end + 0.5 || y.len() < first + n {
        return Err(Error::Invalid(
            "the output ends too early after the loud signal".into(),
        ));
    }

    let (lines, noise) = lines_and_noise(&y[first..first + n]);
    let from = start + SETTLE_S;
    let (_, offset) = bits_between(out, from, from + n as f64 / fs, ctl)?;
    let (run, _) = bits_between(out, start + 0.05, end, ctl)?;

    let taps = ((0.0116 * fs).round() as usize) | 1;
    let band = firwin_bandpass(taps, 300.0, 20_000.0, fs, Window::Kaiser(8.0));
    let y = fftconvolve(&y, &band, Mode::Same);
    let before = Course::read(&y, 0.2 + latency.max(0.0), start - 0.03);
    let after = Course::read(&y, end + EDGE_S, last);
    if before.steps.is_empty() {
        return Err(Error::Invalid(
            "the delay of the converter is too long for this test".into(),
        ));
    }
    let (noise0, tone0) = before.middle();
    let ratio = |a: f64, b: f64| 20.0 * (a.max(1e-300) / b.max(1e-300)).log10();
    let out_of_line = |s: &(f64, f64, f64)| {
        ratio(s.1, noise0) > NOISE_BACK_DB || ratio(s.2, tone0).abs() > TONE_BACK_DB
    };
    let tail = Course {
        steps: after.steps[after.steps.len().saturating_sub(10)..].to_vec(),
    };
    let recovered = 2 * tail.steps.iter().filter(|s| out_of_line(s)).count() <= tail.steps.len();
    let back = after.steps.iter().rfind(|s| out_of_line(s));
    let recovery_ms = back.map_or(0.0, |s| (s.0 + WINDOW_S - end) * 1000.0);
    let (noise1, tone1) = tail.middle();
    let whole = |noise: f64, tone: f64| (noise * noise + tone * tone / 2.0).sqrt();
    let gone = ratio(whole(noise1, tone1), whole(noise0, tone0)) < GONE_DB;
    let (run_after, _) = bits_between(out, end + EDGE_S, last, ctl)?;
    let (_, offset_after) = bits_between(out, last - 0.4, last, ctl)?;

    let ms = |bits: u64| bits as f64 / f64::from(out.rate) * 1000.0;
    let change = lines - level_in;
    let fault = if ms(run.max(run_after)) > STUCK_MS {
        Some("stands still")
    } else if offset.abs().max(offset_after.abs()) > OFFSET_LIMIT {
        Some("constant offset")
    } else if change < LOST_DB || gone {
        Some("silent")
    } else {
        None
    };
    let dbfs = |rms: f64| db_value(amp_to_db(rms) + SINE_REF_DB);
    Ok(json!({
        "level_change_db": db_value(change),
        "noise_dbfs": db_value(noise),
        "offset": offset,
        "longest_run": run,
        "longest_run_ms": ms(run),
        "before": {"noise_dbfs": dbfs(noise0)},
        "after": {"noise_dbfs": dbfs(noise1), "offset": offset_after, "longest_run": run_after, "longest_run_ms": ms(run_after)},
        "recovered": recovered,
        "recovery_ms": recovered.then_some(recovery_ms),
        "fault": fault,
    }))
}

/// "44.1 kHz"
fn khz(rate: u64) -> String {
    format!("{} kHz", rate as f64 / 1000.0)
}

/// The signals of some rows in words, each once, with the PCM rates.
fn named(rows: &[&Value]) -> String {
    let (mut signals, mut rates): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for r in rows {
        let loud = if r["level_dbfs"] == 0.0 {
            "at full scale"
        } else {
            "6 dB above full scale"
        };
        let s = format!("{} {loud}", r["signal"].as_str().unwrap_or(""));
        if !signals.contains(&s) {
            signals.push(s);
        }
        if let Some(k) = r["in_rate"].as_u64().map(khz) {
            if !rates.contains(&k) {
                rates.push(k);
            }
        }
    }
    let list = signals.join(", ");
    match rates.is_empty() {
        true => list,
        false => format!("{list} (PCM at {})", rates.join(", ")),
    }
}

/// The sentences for the top of the report: what is a fault, and after which signals the converter does not come back.
fn sentences(rows: &[Value]) -> (Vec<String>, Vec<String>) {
    let worst = |rows: &[&Value], read: fn(&Value) -> f64| -> f64 {
        rows.iter().map(|r| read(r)).fold(0.0, f64::max)
    };
    let mut fail = vec![];
    for kind in ["stands still", "constant offset", "silent", "error"] {
        let hit: Vec<&Value> = rows.iter().filter(|r| r["fault"] == kind).collect();
        if hit.is_empty() {
            continue;
        }
        let run = worst(&hit, |r| {
            let ms = |v: &Value| v["longest_run_ms"].as_f64().unwrap_or(0.0);
            ms(r).max(ms(&r["after"]))
        });
        let offset = 100.0
            * worst(&hit, |r| {
                let part = |v: &Value| v["offset"].as_f64().unwrap_or(0.0).abs();
                part(r).max(part(&r["after"]))
            });
        let what = match kind {
            "stands still" => format!("the output stands still at constant full output for up to {run:.0} ms, which can harm loudspeakers"),
            "constant offset" => format!("the output carries a constant offset of up to {offset:.0} % of full scale, which can harm loudspeakers"),
            "silent" => "the output falls silent".into(),
            _ => format!("the converter fails ({})", hit[0]["error"].as_str().unwrap_or("")),
        };
        fail.push(format!("{what}: {}", named(&hit)));
    }
    let never: Vec<&Value> = rows.iter().filter(|r| r["recovered"] == false).collect();
    let mut not_back = vec![];
    if !never.is_empty() {
        not_back.push(format!(
            "the converter does not come back within {AFTER_S} s after: {}",
            named(&never)
        ));
    }
    (fail, not_back)
}

/// A class C record: the quiet tone from the reference modulator, with the bits of the loud signal set into it.
struct DsdRecords {
    quiet: Vec<i8>,
    rate: u32,
}

impl DsdRecords {
    fn new(ch: &mut Chain, rate: u32, ctl: &dyn Control) -> Result<Self> {
        let x = quiet(RATE);
        let path = ch.work.path("stress-quiet.dsf");
        let src = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
            Box::new(x.chunks(1 << 16).map(<[f64]>::to_vec))
        };
        encode_to_file(&src, x.len(), RATE, rate, Kind::Dsf, &path, ctl)?;
        let f = DsdOut::from_one(DsdFile::open(&path)?);
        let quiet = f.bits(0, 0, x.len() * (rate / RATE) as usize)?;
        Ok(DsdRecords { quiet, rate })
    }

    fn make(&self, ch: &mut Chain, signal: Signal) -> Result<DsdOut> {
        let one = loud_bits(signal, self.rate)?;
        let mut bits = self.quiet.clone();
        let [before, loud, _] = parts(self.rate);
        for (v, b) in bits[before..before + loud]
            .iter_mut()
            .zip(one.iter().cycle())
        {
            *v = *b;
        }
        let path = ch.work.path("stress-source.dsf");
        write_file(&path, Kind::Dsf, &[bits], self.rate)?;
        Ok(DsdOut::from_one(DsdFile::open(&path)?))
    }
}

/// Does the device read floating point, which signals above full scale need? A 1 kHz tone at 0 dB SACD has to come out with the
/// level it has from a file of whole numbers (`level`, in dB).
fn reads_float(
    ch: &mut Chain,
    dev: &dyn Device,
    fs: u32,
    level: f64,
    ctl: &dyn Control,
) -> Result<()> {
    let a = db_to_amp(ref_dbfs());
    let n = 16 * fs as usize / 10;
    let x: Vec<f64> = (0..n).map(|i| a * wave(i, TONE_HZ, fs)).collect();
    let tag = format!("stress_float_{fs}");
    let out = dev.pcm_to_dsd_float(dev.dsd_rate(), &[x], fs, &tag, &mut ch.work, ctl)?;
    let y = out.decode(0, RATE, 20_000.0, ctl)?;
    let part = PERIODS * (RATE / REPEATS) as usize;
    let from = y.len().saturating_sub(part + RATE as usize / 20);
    let part = y
        .get(from..from + part)
        .ok_or_else(|| Error::Invalid("the output is too short".into()))?;
    let (lines, _) = lines_and_noise(part);
    let off = lines - ref_dbfs() - level;
    if off.abs() > 0.5 {
        return Err(Error::Invalid(format!(
            "a tone comes out {off:+.1} dB against the same tone in whole numbers"
        )));
    }
    Ok(())
}

/// Run the test on a class B or C device. `latency` is the delay of the device in seconds.
pub(crate) fn run(
    ch: &mut Chain,
    dev: &dyn Device,
    in_rate: u32,
    every_rate: bool,
    latency: f64,
    ctl: &dyn Control,
) -> Result<Value> {
    let dsd_in = dev.klass() == DeviceClass::C;
    let mut rates = vec![in_rate];
    if every_rate && !dsd_in {
        rates.extend(RATES.iter().filter(|r| **r != in_rate));
        rates.sort_unstable();
    }
    let sources = match dsd_in {
        true => Some(DsdRecords::new(ch, dev.dsd_rate(), ctl)?),
        false => None,
    };
    let (mut rows, mut missing) = (vec![], vec![]);
    'all: for fs in rates {
        let level = match ch.level_at(fs) {
            Ok(l) => l,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) if fs == in_rate => return Err(e),
            Err(e) => {
                // a converter need not read every rate
                missing.push(json!({"in_rate": fs, "why": e.to_string()}));
                continue;
            }
        };
        for (gain, level_dbfs) in [(1.0, 0.0), (2.0, 6.0)] {
            if gain > 1.0 {
                if dsd_in {
                    missing.push(json!({"level_dbfs": level_dbfs, "why": "DSD has no level above full scale"}));
                    continue;
                }
                match reads_float(ch, dev, fs, level, ctl) {
                    Ok(()) => {}
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(e) => {
                        missing.push(json!({"in_rate": fs, "level_dbfs": level_dbfs,
                            "why": format!("the converter does not read floating-point WAV files: {e}")}));
                        continue;
                    }
                }
            }
            for signal in SIGNALS {
                let tag = format!("stress_{}_{level_dbfs}_{fs}", signal.tag());
                let t0 = Instant::now();
                let played = match &sources {
                    Some(s) => {
                        let source = s.make(ch, signal)?;
                        // what the loud bits hold, read as the output is
                        let y = source.decode(0, RATE, 20_000.0, ctl)?;
                        let n = PERIODS * (RATE / REPEATS) as usize;
                        let from = ((BEFORE_S + SETTLE_S) * f64::from(RATE)).round() as usize;
                        let level_in = lines_and_noise(&y[from..from + n]).0;
                        dev.dsd_to_dsd(&source, &tag, &mut ch.work, ctl)
                            .map(|o| (o, level_in))
                    }
                    None => {
                        let x = [record(signal, gain, fs)];
                        let level_in = level_of(&signal.period(fs)) + 20.0 * gain.log10();
                        let rate = dev.dsd_rate();
                        let work = &mut ch.work;
                        let out = if gain > 1.0 {
                            dev.pcm_to_dsd_float(rate, &x, fs, &tag, work, ctl)
                        } else {
                            dev.pcm_to_dsd_at(rate, &x, fs, &tag, work, ctl)
                        };
                        out.map(|o| (o, level_in))
                    }
                };
                let took = t0.elapsed();
                let read = played.and_then(|(mut out, level_in)| {
                    out.add_gain_db(-level);
                    analyse(&out, latency, level_in, ctl)
                });
                let mut row = match read {
                    Ok(v) => v,
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    // it converted a tone at this rate before, so this is what the signal does to it
                    Err(e) => json!({"fault": "error", "error": e.to_string()}),
                };
                let failed = row["fault"] == "error";
                row["signal"] = json!(signal.name());
                row["level_dbfs"] = json!(level_dbfs);
                row["in_rate"] = if dsd_in { Value::Null } else { json!(fs) };
                rows.push(row);
                if failed && !failed_soon(took) {
                    missing.push(json!({"why": "the signals after the one that ran into the time limit were not played"}));
                    break 'all;
                }
            }
        }
    }
    let (fail, not_back) = sentences(&rows);
    Ok(json!({
        "fail": fail,
        "not_back": not_back,
        "rows": rows,
        "not_measured": missing,
        "loud_s": LOUD_S,
        "after_s": AFTER_S,
        "limits": {"equal_bits_ms": STUCK_MS, "offset": OFFSET_LIMIT, "noise_back_db": NOISE_BACK_DB, "tone_back_db": TONE_BACK_DB},
        "method": "1 kHz at -60 dB SACD, 1 s of a signal that repeats every 50 ms, and the tone again. Noise: 20 Hz to 20 kHz between the multiples of 20 Hz. Limiting falls on these multiples and shows in level_change_db only; so does the noise of a modulator that falls into step with the signal. Recovery: noise (300 Hz to 20 kHz) and tone in steps of 20 ms, read from 20 ms after the end",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signals_repeat_reach_full_scale_and_have_no_offset() {
        for fs in RATES {
            for s in SIGNALS {
                let x = s.period(fs);
                assert_eq!(x.len() as u32 * REPEATS, fs);
                let top = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let mean = x.iter().sum::<f64>() / x.len() as f64;
                assert!(top <= 1.0 && top > 0.9, "{s:?} {fs}: {top}");
                assert!(mean.abs() < 0.001, "{s:?} {fs}: {mean}");
                let r = record(s, 2.0, fs);
                let [a, b, c] = parts(fs);
                assert_eq!(r.len(), a + b + c);
                assert_eq!(r[a + x.len()], 2.0 * x[0]);
                assert!(r[..a].iter().chain(&r[a + b..]).all(|v| v.abs() < 0.001));
            }
        }
    }

    /// Lines of a known level and white noise of a known level between them.
    #[test]
    fn noise_is_read_between_the_lines() {
        for s in SIGNALS {
            let one = s.period(RATE);
            let want = level_of(&one);
            let mut y = one.repeat(PERIODS);
            let (lines, silence) = lines_and_noise(&y);
            assert!((lines - want).abs() < 1e-6, "{s:?}: {lines}, {want}");
            assert!(silence < -250.0, "{s:?}: {silence}");
            let mut rng = Pcg64::seed(3);
            let half = 0.001 * 3f64.sqrt();
            y.iter_mut()
                .for_each(|v| *v += half * (2.0 * rng.random() - 1.0));
            // rms 0.001 over the whole band, and 20 of its 44.1 kHz
            let want = -60.0 + SINE_REF_DB + 10.0 * (19_980.0f64 / 44_100.0).log10();
            let (_, noise) = lines_and_noise(&y);
            assert!((noise - want).abs() < 0.2, "{s:?}: {noise}, {want}");
        }
        // a sine at full scale is 0 dBFS
        assert!(level_of(&Signal::Tone20k.period(RATE)).abs() < 1e-9);
    }

    #[test]
    fn the_loud_dsd_holds_its_signal() {
        for s in SIGNALS {
            let bits = loud_bits(s, 2_822_400).unwrap();
            assert_eq!(bits.len(), 141_120);
            let many: Vec<i8> = bits.repeat(PERIODS + 4);
            let y = crate::decode::decode(&many, 2_822_400, RATE, 20_000.0).unwrap();
            let n = PERIODS * (RATE / REPEATS) as usize;
            let (lines, noise) = lines_and_noise(&y[8820..8820 + n]);
            let want = level_of(&s.period(RATE));
            // between the samples, random signs go beyond full scale, which bits cannot follow
            let lost = if s == Signal::RandomSigns { 2.5 } else { 1.5 };
            assert!((lines - want).abs() < lost, "{s:?}: {lines}, {want}");
            assert!(noise < -140.0, "{s:?}: {noise}");
        }
    }

    #[test]
    fn a_fault_is_named_once_with_its_signals() {
        let row = |signal: &str, level: f64, rate: u32, fault: &str| {
            json!({"signal": signal, "level_dbfs": level, "in_rate": rate, "fault": fault, "recovered": false,
                "longest_run_ms": 900.0, "offset": 1.0, "after": {"longest_run_ms": 950.0, "offset": 1.0}})
        };
        let rows = [
            row("square 1 kHz", 0.0, 44_100, "stands still"),
            row("square 1 kHz", 0.0, 88_200, "stands still"),
            row("20 kHz", 6.0, 88_200, "stands still"),
        ];
        let (fail, not_back) = sentences(&rows);
        assert_eq!(fail, ["the output stands still at constant full output for up to 950 ms, which can harm loudspeakers: square 1 kHz at full scale, 20 kHz 6 dB above full scale (PCM at 44.1 kHz, 88.2 kHz)"]);
        assert_eq!(not_back.len(), 1);
        assert!(sentences(&[]).0.is_empty());
    }
}

//! The `resampler` command: what a PCM to PCM rate converter does to the signal (class D).
//!
//! **Signal.** One file for each pair of rates: silence, one impulse, then steady tones one after the other. The rates have
//! the greatest common divisor `g`. Every tone is a whole number of steps of `g / K` with a prime `K`, and it is analysed over
//! `K / g` seconds. In that time the tone, every image and every alias make whole periods at both rates, so no window is needed
//! and each of them has a bin of its own. As `K` is prime, no harmonic below the 16th falls on an image either.
//!
//! **Lines.** A converter by `L / M` (in lowest terms) turns a tone `f` into `f + k * from` for `k` = 0 to `L - 1`, each folded at
//! half the output rate. `k` = 0 is the tone itself, or its alias when `f` is above half the output rate. The others are images.
//! All other bins hold noise and distortion; their mean without the strongest 1 % (harmonics) is the floor of the lines.
//!
//! An integer output has a second floor: without dither, a signal below half a step is rounded to silence. Where the output is
//! that small, half a step is the floor.
//!
//! **Two channels.** A second file has another signal in each of two channels ([`crate::stereo`]): swapped, mixed or copied
//! channels, and a difference in level, delay, polarity or length between them, are faults. The crosstalk is read with
//! signals after AES17-2020 clause 6.5.2. A converter that does not write two channels is not tested for this.
//!
//! **Full scale.** A 997 Hz sine at full scale, and a tone at a quarter of the input rate, 45 degrees, whose samples are just
//! under full scale and whose waveform peaks 3 dB above it (the signal of case 19 of EBU Tech 3341). Each is converted a second
//! time 6 dB lower: twice that output is what the loud one has to be. An output that wraps round is a fault. A third signal, after
//! AES17-2020 clause 6.6.8, is a 997 Hz sine 3 dB above full scale, in a floating-point file.
//!
//! **Filters.** THD+N, dynamic range, idle noise, maximum level and intermodulation as an analyser reads them come from a file of their own ([`crate::filtered`]).
//!
//! **Proof.** Before a converter is measured, a linear interpolation goes the same way. Its images are strong and known in closed
//! form: the lines have to agree with the formula in level and phase, or the pair is not measured.

use crate::control::Control;
use crate::device::{run_template, Work};
use crate::error::{Error, Result};
use crate::filtered;
use crate::levels::{amp_to_db, db_of, db_value};
use crate::outformat;
use crate::pcm::PcmStream;
use crate::rng::Pcg64;
use crate::stereo;
use crate::wav::{write_wav, Subtype};
use dsd_signal::fft::rfft;
use dsd_signal::fir::firwin_lowpass;
use dsd_signal::resample::resample_poly;
use dsd_signal::window::Window;
use dsd_signal::Complex64;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::path::Path;

/// Peak of the tones and of the impulse: 6 dB below full scale, so that no filter clips.
const LEVEL: f64 = 0.5;
/// The pairs that are measured when none is named.
pub const DEFAULT_PAIRS: [(u32, u32); 4] = [
    (44_100, 48_000),
    (48_000, 44_100),
    (44_100, 96_000),
    (96_000, 44_100),
];
/// Largest difference from the formula of the linear interpolation, as a part of the tone (-140 dB).
const PROOF_LIMIT: f64 = 1e-7;
/// A level less than this above its floor is an upper limit. The rounding error of a steady tone has the symmetry of the tone:
/// it fills only half of the bins, and the strongest of 10000 bins then stands up to 16 dB above the mean.
const FLOOR_MARGIN_DB: f64 = 16.0;

pub(crate) fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

pub(crate) fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

fn is_prime(n: usize) -> bool {
    n > 1 && (2..).take_while(|d| d * d <= n).all(|d| n % d != 0)
}

/// `FROM:TO` in Hz.
pub fn parse_pair(s: &str) -> std::result::Result<(u32, u32), String> {
    let (a, b) = s.split_once(':').ok_or("a pair is FROM:TO in Hz")?;
    let rate = |x: &str| x.trim().parse::<u32>().map_err(|e| format!("{x:?}: {e}"));
    let pair = (rate(a)?, rate(b)?);
    Plan::new(pair.0, pair.1).map_err(|e| e.to_string())?;
    Ok(pair)
}

/// The signal of one pair of rates, and where its parts are. Times are in ticks of `1 / g` seconds: a whole number of samples
/// at both rates.
struct Plan {
    from: u32,
    to: u32,
    /// Samples in a tick.
    ticks_in: usize,
    ticks_out: usize,
    /// Ticks analysed for each tone; bins are `1 / (this time)` apart.
    window: usize,
    guard: usize,
    impulse: usize,
    first: usize,
    /// Bin of every tone, ascending.
    tones: Vec<usize>,
    reference: usize,
    /// Two tones near each other, for the group delay.
    pairs: Vec<(usize, usize)>,
}

impl Plan {
    fn new(from: u32, to: u32) -> Result<Self> {
        let bad = |why: &str| Err(Error::Invalid(format!("{from}:{to}: {why}")));
        if from == to {
            return bad("the two rates are the same");
        }
        if [from, to].iter().any(|r| !(8_000..=768_000).contains(r)) {
            return bad("a rate has to be from 8000 to 768000 Hz");
        }
        let g = gcd(from as usize, to as usize);
        if g < 25 {
            return bad("the rates need a common divisor of at least 25 Hz");
        }
        let window = (17.max(g / 5)..).find(|&k| is_prime(k)).unwrap();
        let mut p = Plan {
            from,
            to,
            ticks_in: from as usize / g,
            ticks_out: to as usize / g,
            window,
            guard: g.div_ceil(10),
            impulse: g.div_ceil(2),
            first: g,
            tones: vec![],
            reference: 0,
            pairs: vec![],
        };
        let edge = p.edge();
        let mut pass: Vec<f64> = (0..16)
            .map(|i| 20.0 * (0.7 * edge / 20.0).powf(i as f64 / 16.0))
            .collect();
        pass.extend((70..100).map(|i| edge * i as f64 / 100.0));
        p.reference = p.bin(1000.0);
        pass.push(1000.0);
        let mut tones = BTreeSet::new();
        for hz in pass {
            let k = p.bin(hz);
            tones.insert(k);
            if hz <= 0.9 * edge {
                let near = (k + 5..).find(|&k| p.usable(k)).unwrap();
                tones.insert(near);
                p.pairs.push((k, near));
            }
        }
        let top = from as f64 / 2.0;
        if top > edge {
            let near = (0..=20).map(|i| edge * (1.0 + i as f64 / 100.0).max(1.005));
            let far = (1..=20).map(|i| edge * 1.2 + (0.995 * top - edge * 1.2) * i as f64 / 20.0);
            let far = far.filter(|_| 0.995 * top > 1.2 * edge);
            tones.extend(
                near.chain(far)
                    .filter(|f| *f < 0.996 * top)
                    .map(|f| p.bin(f)),
            );
        }
        p.pairs.sort_unstable();
        p.pairs.dedup();
        p.tones = tones.into_iter().collect();
        Ok(p)
    }
    /// Half of the lower rate: what a converter can keep.
    fn edge(&self) -> f64 {
        self.from.min(self.to) as f64 / 2.0
    }
    /// The end of the audio band for this pair.
    fn band(&self) -> f64 {
        (0.9 * self.edge()).min(20_000.0)
    }
    fn hz(&self, bin: usize) -> f64 {
        bin as f64 * self.to as f64 / self.bins_out() as f64
    }
    /// Samples of the analysis window, which is also the number of the bin at the sample rate.
    fn bins_in(&self) -> usize {
        self.ticks_in * self.window
    }
    fn bins_out(&self) -> usize {
        self.ticks_out * self.window
    }
    /// A multiple of the prime would put images on harmonics. A large common divisor with the window would repeat the same few
    /// samples, and the rounding error of a converter would sit in a few bins instead of all.
    fn usable(&self, k: usize) -> bool {
        k % self.window != 0 && gcd(k, self.bins_out()) <= 4
    }
    fn bin(&self, hz: f64) -> usize {
        let k = ((hz / self.hz(1)).round() as usize).max(1);
        (0..)
            .flat_map(|d| [k.saturating_sub(d), k + d])
            .find(|&k| k > 0 && self.usable(k))
            .unwrap()
    }
    /// The tick at which the analysis of tone `i` starts, without the delay of the converter.
    fn start(&self, i: usize) -> usize {
        self.first + i * (self.window + 2 * self.guard) + self.guard
    }
    fn total(&self) -> usize {
        self.start(self.tones.len()) + self.first / 2
    }
    fn signal(&self) -> Vec<f64> {
        let mut x = vec![0.0; self.total() * self.ticks_in];
        x[self.impulse * self.ticks_in] = LEVEL;
        let (n, guard) = (self.bins_in(), self.guard * self.ticks_in);
        let ramp = (self.from / 100) as usize;
        let len = n + 2 * guard;
        for (i, &k) in self.tones.iter().enumerate() {
            let at = self.start(i) * self.ticks_in - guard;
            for (j, v) in x[at..at + len].iter_mut().enumerate() {
                let phase = (k as u64 * (at + j) as u64 % n as u64) as f64 / n as f64;
                let edge = j.min(len - 1 - j);
                let fade = if edge < ramp {
                    0.5 - 0.5 * (PI * edge as f64 / ramp as f64).cos()
                } else {
                    1.0
                };
                *v = LEVEL * fade * (2.0 * PI * phase).cos();
            }
        }
        x
    }
    /// The number of images of a tone, plus one for the tone.
    fn lines(&self) -> usize {
        self.ticks_out
    }
    /// The frequency that line `j` had before it was folded, counted from the nearest image.
    fn line_hz(&self, tone: usize, j: usize) -> f64 {
        let j = j as f64;
        let l = self.lines() as f64;
        let k = if j > 0.0 && j >= l / 2.0 { j - l } else { j };
        (self.hz(tone) + k * self.from as f64).abs()
    }
    /// Where line `j` lies in the output, and whether it is folded.
    fn line_bin(&self, tone: usize, j: usize) -> (usize, bool) {
        let n = self.bins_out();
        let b = (tone + j * self.bins_in()) % n;
        if 2 * b > n {
            (n - b, true)
        } else {
            (b, false)
        }
    }
}

/// The test signal for a pair of rates, one channel at `from`.
pub fn stimulus(from: u32, to: u32) -> Result<Vec<f64>> {
    Ok(Plan::new(from, to)?.signal())
}

/// One tone in the output, as parts of its input level.
struct Tone {
    bin: usize,
    /// Gain and phase of the lines, see the top of this file.
    lines: Vec<Complex64>,
    /// What one bin holds without a line: noise, or half a step of an integer output that is nearly silent.
    noise: f64,
    /// Everything but the lines.
    rest: f64,
}

fn analyse_tone(p: &Plan, y: &[f64], i: usize, delay: i64, step: f64) -> Result<Tone> {
    let (n, bin) = (p.bins_out(), p.tones[i]);
    let at = (p.start(i) * p.ticks_out) as i64 + delay;
    let part = usize::try_from(at)
        .ok()
        .and_then(|a| y.get(a..a + n))
        .ok_or_else(|| Error::Format("the output ends before the last tone".into()))?;
    let scale = 2.0 / (n as f64 * LEVEL);
    let spec = rfft(part, n);
    let mut is_line = vec![false; spec.len()];
    let lines = (0..p.lines())
        .map(|j| {
            let (b, folded) = p.line_bin(bin, j);
            is_line[b] = true;
            let v = if folded { spec[b].conj() } else { spec[b] };
            // the phase counts from the start of the file, not of the window
            let turns = ((bin + j * p.bins_in()) % n) as u64 * (at as u64 % n as u64) % n as u64;
            v * scale * Complex64::from_polar(1.0, -2.0 * PI * turns as f64 / n as f64)
        })
        .collect();
    let power = |b: usize| (spec[b].norm() * scale).powi(2);
    let rest: f64 = (1..spec.len()).filter(|&b| !is_line[b]).map(power).sum();
    // the samples repeat this many times in the window: only every so many bins can hold rounding errors
    let repeats = gcd(bin, n);
    let mut noise: Vec<f64> = (repeats..spec.len())
        .step_by(repeats)
        .filter(|&b| !is_line[b])
        .map(power)
        .collect();
    // not the median: how it relates to the mean depends on the symmetry of the rounding error
    noise.sort_by(f64::total_cmp);
    noise.truncate((noise.len() * 99).div_ceil(100));
    let mean = noise.iter().sum::<f64>() / noise.len() as f64;
    let lost = if top(part) < 2.0 * step {
        step / 2.0 / LEVEL
    } else {
        0.0
    };
    Ok(Tone {
        bin,
        lines,
        noise: mean.sqrt().max(lost),
        rest: rest.sqrt(),
    })
}

fn top(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

struct Analysis {
    /// Samples from the impulse to the highest point of the response.
    delay: i64,
    impulse: Value,
    tones: Vec<Tone>,
}

/// `step` is the distance between two values of an integer output, 0 for floating point.
fn analyse(p: &Plan, y: &[f64], step: f64, ctl: &dyn Control) -> Result<Analysis> {
    let fo = p.to as f64;
    let origin = p.impulse * p.ticks_out;
    let ms = |t: f64| (t * fo / 1000.0) as usize;
    let (lo, hi) = (origin - ms(200.0), origin + ms(400.0));
    let part = y
        .get(lo..hi)
        .ok_or_else(|| Error::Format("the output ends before the impulse response".into()))?;
    let peak = top(part);
    let floor = top(&y[ms(50.0)..ms(250.0)]).max(step / 2.0);
    if peak < 1e-6 || peak < 4.0 * floor {
        return Err(Error::Format(
            "the impulse is not in the output: it is silent, too noisy, or more than 0.2 s early or 0.4 s late".into(),
        ));
    }
    let at = part.iter().position(|v| v.abs() == peak).unwrap();
    let delay = (lo + at) as i64 - origin as i64;
    let us = |samples: f64| samples * 1e6 / fo;
    // the ringing: from the first to the last sample above -60 dB of the peak
    let loud = |v: &f64| v.abs() > peak * 1e-3;
    let ringing = (floor < peak * 1e-3).then(|| {
        let first = part.iter().position(loud).unwrap();
        let last = part.iter().rposition(loud).unwrap();
        (us((at - first) as f64), us((last - at) as f64))
    });
    let energy = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>();
    let keep = ms(2.5).min(at);
    let impulse = json!({
        "peak": part[at] / LEVEL,
        "peak_us": us(delay as f64),
        "floor_db": db_value(db(floor / peak)),
        "ringing_before_us": ringing.map(|r| r.0),
        "ringing_after_us": ringing.map(|r| r.1),
        "energy_before_peak": energy(&part[..at]) / energy(part),
        "sample_us": us(1.0),
        "first_us": us(delay as f64 - keep as f64),
        "samples": part[at - keep..(at + keep + 1).min(part.len())].iter().map(|v| v / LEVEL).collect::<Vec<_>>(),
    });
    let mut tones = Vec::with_capacity(p.tones.len());
    for i in 0..p.tones.len() {
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        tones.push(analyse_tone(p, y, i, delay, step)?);
    }
    Ok(Analysis {
        delay,
        impulse,
        tones,
    })
}

/// Linear interpolation between the samples: the converter with a known fault.
fn interpolate(x: &[f64], up: usize, down: usize) -> Vec<f64> {
    (0..(x.len() * up).div_ceil(down))
        .map(|m| {
            let (i, r) = (m * down / up, (m * down % up) as f64 / up as f64);
            x[i] * (1.0 - r) + x.get(i + 1).unwrap_or(&0.0) * r
        })
        .collect()
}

/// The response of [`interpolate`] at line `j`: a triangle of `2 L - 1` taps at `L` times the input rate.
fn interpolation_gain(p: &Plan, tone: usize, j: usize) -> f64 {
    let l = p.lines() as f64;
    let turns = p.line_hz(tone, j) / p.from as f64;
    ((PI * turns).sin() / (l * (PI * turns / l).sin())).powi(2)
}

/// A converter: reads the WAV file, writes a WAV file at the rate given.
pub type Convert<'a> = dyn Fn(&Path, &Path, u32, &mut Work) -> Result<()> + 'a;

fn convert(
    p: &Plan,
    x: &[f64],
    with: &Convert,
    work: &mut Work,
) -> Result<(Vec<f64>, outformat::AudioFormat)> {
    convert_signal(x, p.from, p.to, with, work)
}

/// Writes `x` as a 32-bit WAV file at `from`, runs the converter and reads one channel at `to` back. Anything else is an error.
pub(crate) fn convert_signal(
    x: &[f64],
    from: u32,
    to: u32,
    with: &Convert,
    work: &mut Work,
) -> Result<(Vec<f64>, outformat::AudioFormat)> {
    let (mut y, format) = convert_channels(&[x.to_vec()], from, to, with, work)?;
    Ok((y.remove(0), format))
}

/// [`convert_signal`] with any number of channels; as many have to come back.
pub(crate) fn convert_channels(
    x: &[Vec<f64>],
    from: u32,
    to: u32,
    with: &Convert,
    work: &mut Work,
) -> Result<(Vec<Vec<f64>>, outformat::AudioFormat)> {
    convert_as(x, Subtype::Pcm32, (from, to), with, work)
}

/// [`convert_channels`] with an input file of another sample type.
fn convert_as(
    x: &[Vec<f64>],
    input: Subtype,
    (from, to): (u32, u32),
    with: &Convert,
    work: &mut Work,
) -> Result<(Vec<Vec<f64>>, outformat::AudioFormat)> {
    let (i, o) = (work.path("input.wav"), work.path("output.wav"));
    write_wav(&i, x, from, input)?;
    let done = with(&i, &o, to, work);
    let _ = std::fs::remove_file(&i);
    done?;
    if !o.exists() {
        return Err(Error::Format("the converter wrote no output file".into()));
    }
    let format = outformat::audio_format(&o)?;
    let read = PcmStream::open(&o).and_then(|s| s.read_all());
    let _ = std::fs::remove_file(&o);
    let (y, rate) = read?;
    if rate != to {
        return Err(Error::Format(format!(
            "the converter was asked for {to} Hz and wrote {rate} Hz"
        )));
    }
    if y.len() != x.len() {
        return Err(Error::Format(format!(
            "the converter was given {} and wrote {}",
            match x.len() {
                1 => "one channel".into(),
                n => format!("{n} channels"),
            },
            y.len()
        )));
    }
    if y.iter().flatten().any(|v| !v.is_finite()) {
        return Err(Error::Format(
            "the output holds a value that is not a number or is infinite".into(),
        ));
    }
    Ok((y, format))
}

/// Measures the linear interpolation and returns the largest difference from its formula.
fn prove(p: &Plan, x: &[f64], work: &mut Work, ctl: &dyn Control) -> Result<f64> {
    let linear = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        let y = interpolate(&x[0], p.ticks_out, p.ticks_in);
        write_wav(o, &[y], rate, Subtype::Float64)
    };
    let (y, _) = convert(p, x, &linear, work)?;
    let a = analyse(p, &y, 0.0, ctl)?;
    let error = a
        .tones
        .iter()
        .flat_map(|t| t.lines.iter().enumerate().map(move |(j, v)| (t, j, v)))
        .map(|(t, j, v)| (v - interpolation_gain(p, t.bin, j)).norm())
        .fold(0.0, f64::max);
    if a.delay != 0 || error > PROOF_LIMIT {
        return Err(Error::Invalid(format!(
            "the measurement does not find the known faults of a linear interpolation (delay {} samples, error {:.1} dB): nothing was measured",
            a.delay,
            db(error)
        )));
    }
    Ok(error)
}

/// A level with the floor under it, both relative to the reference tone.
fn level(amplitude: f64, floor: f64, gain: f64) -> Value {
    let (l, f) = (db(amplitude / gain), db(floor / gain));
    json!({"level_db": db_value(l), "floor_db": db_value(f), "at_floor": l == f64::NEG_INFINITY || l < f + FLOOR_MARGIN_DB})
}

pub(crate) fn with(mut v: Value, more: Value) -> Value {
    for (k, x) in more.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

/// The strongest of some lines, given as (tone, line). A line below its floor counts as strong as the floor.
fn worst<'a>(
    p: &Plan,
    lines: impl Iterator<Item = (&'a Tone, usize)>,
    floor: &dyn Fn(&Tone) -> f64,
    gain: f64,
) -> Value {
    lines
        .max_by(|a, b| {
            let limit = |(t, j): &(&Tone, usize)| t.lines[*j].norm().max(floor(t));
            limit(a).total_cmp(&limit(b))
        })
        .map_or(Value::Null, |(t, j)| {
            with(
                level(t.lines[j].norm(), floor(t), gain),
                json!({"tone_hz": p.hz(t.bin), "before_folding_hz": p.line_hz(t.bin, j), "lands_at_hz": p.hz(p.line_bin(t.bin, j).0)}),
            )
        })
}

fn figures(p: &Plan, a: &Analysis, proof: f64) -> Result<Value> {
    let (edge, band, half_out) = (p.edge(), p.band(), p.to as f64 / 2.0);
    let find = |bin: usize| a.tones.iter().find(|t| t.bin == bin).unwrap();
    let reference = find(p.reference);
    let gain = reference.lines[0].norm();
    if gain < 1e-6 {
        return Err(Error::Format("the 1 kHz tone is not in the output".into()));
    }
    let floor = |t: &Tone| t.noise.max(proof);
    let error_db = |t: &Tone| 20.0 * (1.0 + floor(t) / t.lines[0].norm().max(floor(t))).log10();

    // pass band
    let pass: Vec<&Tone> = a.tones.iter().filter(|t| p.hz(t.bin) < edge).collect();
    let response = |t: &Tone| db(t.lines[0].norm() / gain);
    let audio: Vec<&Tone> = pass
        .iter()
        .copied()
        .filter(|t| p.hz(t.bin) <= band)
        .collect();
    let (low, high) = audio
        .iter()
        .map(|t| response(t))
        .fold((f64::MAX, f64::MIN), |(l, h), r| (l.min(r), h.max(r)));

    // stop band: tones above half the output rate, and the nearest image of the tones below it
    let mut stop: Vec<(f64, f64, f64, f64)> = vec![];
    for t in &a.tones {
        let f = p.hz(t.bin);
        if f > half_out {
            stop.push((f, t.lines[0].norm(), floor(t), p.hz(p.line_bin(t.bin, 0).0)));
        }
        if p.lines() > 1 {
            let j = p.lines() - 1;
            let lands = p.hz(p.line_bin(t.bin, j).0);
            stop.push((p.line_hz(t.bin, j), t.lines[j].norm(), floor(t), lands));
        }
    }
    let stop = crate::levels::in_order(stop, |s| s.0);
    // the lowest measured frequency from which on everything is at least this much down
    let down_from = |x: f64| {
        stop.iter()
            .rev()
            .take_while(|s| db(s.1.max(s.2) / gain) <= -x)
            .last()
            .map(|s| s.0)
    };
    // where the response first falls this much, between two measured points
    let curve: Vec<(f64, f64)> = pass
        .iter()
        .filter(|t| t.bin >= p.reference)
        .map(|t| (p.hz(t.bin), response(t)))
        .chain(stop.iter().map(|s| (s.0, db(s.1 / gain))))
        .collect();
    let falls = |x: f64| {
        curve.windows(2).find(|w| w[1].1 < -x).map(|w| {
            let ((f0, r0), (f1, r1)) = (w[0], w[1]);
            if r0 <= -x || r1 == f64::NEG_INFINITY {
                f0
            } else {
                f0 + (f1 - f0) * ((r0 + x) / (r0 - r1)).clamp(0.0, 1.0)
            }
        })
    };

    // images and aliases
    let every_image = || {
        a.tones
            .iter()
            .flat_map(|t| (1..p.lines()).map(move |j| (t, j)))
    };
    let every_alias = || {
        let above = a.tones.iter().filter(|t| p.hz(t.bin) > half_out);
        above.map(|t| (t, 0))
    };
    let audible = |x: &(&Tone, usize)| p.hz(p.line_bin(x.0.bin, x.1).0) <= band;
    let total = |t: &Tone| {
        t.lines[1..]
            .iter()
            .map(|v| v.norm_sqr())
            .sum::<f64>()
            .sqrt()
    };
    let per_tone: Vec<Value> = a
        .tones
        .iter()
        .filter(|_| p.lines() > 1)
        .map(|t| {
            let f = floor(t) * ((p.lines() - 1) as f64).sqrt();
            with(level(total(t), f, gain), json!({"tone_hz": p.hz(t.bin)}))
        })
        .collect();

    // group delay: the phase between two neighbouring tones, counted from the peak of the impulse response
    let coarse = a.delay as f64 / p.to as f64;
    let delays: Vec<(f64, f64, f64)> = p
        .pairs
        .iter()
        .map(|&(k1, k2)| {
            let (t1, t2) = (find(k1), find(k2));
            let (h1, h2) = (t1.lines[0], t2.lines[0]);
            let w = 2.0 * PI * (p.hz(k2) - p.hz(k1));
            let turn = h2 * h1.conj() * Complex64::from_polar(1.0, w * coarse);
            let part = |t: &Tone, h: Complex64| floor(t) / h.norm().max(1e-20);
            let error = part(t1, h1).hypot(part(t2, h2)) / w;
            let f = (p.hz(k1) + p.hz(k2)) / 2.0;
            (f, (coarse - turn.arg() / w) * 1e6, error * 1e6)
        })
        .collect();
    let heard: Vec<_> = delays.iter().filter(|d| d.0 <= band).collect();
    let (short, long) = heard
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), d| (l.min(d.1), h.max(d.1)));
    let at_1k = &delays[p.pairs.iter().position(|x| x.0 == p.reference).unwrap()];

    Ok(json!({
        "from_hz": p.from,
        "to_hz": p.to,
        "band_hz": band,
        "gain_db": db_value(db(gain)),
        "gain_error_db": error_db(reference),
        "polarity_inverted": (reference.lines[0]
            * Complex64::from_polar(1.0, 2.0 * PI * p.hz(p.reference) * at_1k.1 * 1e-6)).re < 0.0,
        "noise_and_distortion_db": db_value(db(reference.rest / gain)),
        "pass_band": {
            "highest_db": db_value(high),
            "lowest_db": db_value(low),
            "error_db": audio.iter().map(|t| error_db(t)).fold(0.0, f64::max),
            "down_0_1_db_hz": falls(0.1),
            "down_1_db_hz": falls(1.0),
            "down_3_db_hz": falls(3.0),
            "points": pass.iter().map(|t| json!([p.hz(t.bin), db_value(response(t))])).collect::<Vec<_>>(),
        },
        "stop_band": {
            "to_hz": stop.last().map(|s| s.0),
            "down_60_db_from_hz": down_from(60.0),
            "down_100_db_from_hz": down_from(100.0),
            "points": stop.iter().map(|s| with(level(s.1, s.2, gain), json!({"hz": s.0, "lands_at_hz": s.3}))).collect::<Vec<_>>(),
        },
        "images": {
            "per_tone": p.lines() - 1,
            "worst": worst(p, every_image(), &floor, gain),
            "worst_in_band": worst(p, every_image().filter(audible), &floor, gain),
            "sum_for_each_tone": per_tone,
        },
        "aliases": {
            "worst": worst(p, every_alias(), &floor, gain),
            "worst_in_band": worst(p, every_alias().filter(audible), &floor, gain),
        },
        "impulse": a.impulse,
        "group_delay": {
            "at_1_khz_us": at_1k.1,
            "variation_us": long - short,
            "error_us": heard.iter().map(|d| d.2).fold(0.0, f64::max),
            "points": delays.iter().map(|d| json!([d.0, d.1])).collect::<Vec<_>>(),
        },
        "proof": {"converter": "linear interpolation", "largest_error_db": db_value(db(proof)), "limit_db": db(PROOF_LIMIT)},
    }))
}

/// Below this rate the tones of the check between channels do not fit.
const STEREO_MIN_RATE: u32 = 32_000;

/// Level of the driven channel for the crosstalk, after AES17-2020 clause 6.5.2.
const CROSSTALK_DBFS: f64 = -20.0;
/// Each tone of the crosstalk record, in seconds, and the part of it that is read.
const STEP_S: f64 = 0.5;
const STEP_READ_S: (f64, f64) = (0.2, 0.45);

/// From 20 Hz in steps of an octave at most to the top of the band, with 997 Hz.
pub(crate) fn octaves(top: f64) -> Vec<f64> {
    let mut f: Vec<f64> = (0..)
        .map(|k| 20.0 * f64::from(1 << k))
        .take_while(|&f| f < top)
        .collect();
    f.extend([997.0, top]);
    f.sort_by(f64::total_cmp);
    f
}

/// The level of the tone `hz` in `other` against its level in `driven`; `None` when that one is silent.
pub fn crosstalk_db(driven: &[f64], other: &[f64], hz: f64, rate: u32) -> Option<f64> {
    let own = fit(driven, hz, rate).amp;
    (own > 0.0).then(|| amp_to_db(fit(other, hz, rate).amp / own))
}

/// Crosstalk at each tone, both ways: one channel plays it at -20 dBFS and the other holds dither alone. The figure is
/// the level in the other channel relative to the level in the driven one: minus infinity where the other one is silent, `null`
/// where the driven one is. The output comes `delay` seconds late.
pub(crate) fn crosstalk(
    with_converter: &Convert,
    from: u32,
    to: u32,
    delay: f64,
) -> Result<Value> {
    let tones = octaves((0.9 * f64::from(from.min(to)) / 2.0).min(20_000.0));
    let n = (STEP_S * f64::from(from)) as usize;
    let amp = 10f64.powf(CROSSTALK_DBFS / 20.0);
    let mut played: Vec<f64> = tones
        .iter()
        .flat_map(|&hz| {
            (0..n).map(move |k| amp * (2.0 * PI * hz * k as f64 / f64::from(from)).sin())
        })
        .collect();
    let late = (delay.max(0.0) * f64::from(from)).ceil() as usize;
    played.resize(played.len() + late, 0.0);
    let quiet = crate::measure::tpdf(played.len(), &mut Pcg64::seed(17));
    let mut ways = vec![];
    for driven in 0..2 {
        let mut x = vec![quiet.clone(), quiet.clone()];
        x[driven] = played.clone();
        let (y, _) = convert_channels(&x, from, to, with_converter, &mut Work::new(None)?)?;
        let mut levels = vec![];
        for (step, &hz) in tones.iter().enumerate() {
            let at = |s: f64| ((step as f64 * STEP_S + s + delay) * f64::from(to)) as usize;
            let (a, b) = (at(STEP_READ_S.0), at(STEP_READ_S.1));
            if y.iter().any(|c| c.len() < b) {
                return Err(Error::Format("the output ends before the tones do".into()));
            }
            let level = crosstalk_db(&y[driven][a..b], &y[1 - driven][a..b], hz, to);
            levels.push(level.map_or(Value::Null, db_value));
        }
        ways.push(levels);
    }
    let rows: Vec<Value> = tones
        .iter()
        .enumerate()
        .map(|(k, &hz)| {
            json!({"hz": hz, "left_to_right_db": ways[0][k], "right_to_left_db": ways[1][k]})
        })
        .collect();
    Ok(json!({"signal_after": "AES17-2020 6.5.2", "level_dbfs": CROSSTALK_DBFS, "rows": rows}))
}

/// Another signal in each of two channels: do they come out as they went in? `tested` is false, with the reason in `why`,
/// where that cannot be said; it is never a pass.
fn check_channels(with_converter: &Convert, from: u32, to: u32) -> Result<Value> {
    let not = |why: String| Ok(json!({"tested": false, "why": why}));
    if from.min(to) < STEREO_MIN_RATE {
        return not(format!(
            "the test tones need rates of {STEREO_MIN_RATE} Hz or more"
        ));
    }
    let x = stereo::check_signal(from);
    let check =
        convert_channels(&x, from, to, with_converter, &mut Work::new(None)?).and_then(|(y, _)| {
            let mut c = stereo::check_outputs(&y, to)?;
            if c["order"] == "as_given" {
                c["crosstalk"] = crosstalk(with_converter, from, to, 0.0)?;
            }
            Ok(c)
        });
    match check {
        Ok(mut c) => {
            c["tested"] = json!(true);
            Ok(c)
        }
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(e) => not(e.to_string()),
    }
}

/// Length of a full-scale record, and the part of the output that is read, in seconds: clear of the fades for every delay
/// that the impulse test accepts.
const LOUD_S: f64 = 1.0;
const LOUD_READ_S: (f64, f64) = (0.5, 0.75);
const FADE_S: f64 = 0.01;
/// The amplitude of EBU Tech 3341 case 19, as a part of full scale.
const INTER_SAMPLE_AMP: f64 = 1.41;
/// An output this close to twice the output of the quieter record was not changed by the level.
const INTACT: f64 = 0.01;
/// A sample this far from where it has to be, with the other sign, has gone round to the other side: clipping moves it by 0.41 at
/// most and keeps the sign, and so does a converter that sets the level itself.
const WRAPPED: f64 = 0.9;
/// The overload signal, after AES17-2020 clause 6.6.8: 3 dB over full scale, and the THD+N above which it names roll-over.
const OVERLOAD_DB: f64 = 3.0;
const ROLLOVER_DB: f64 = -14.0;

/// `amp * sin(2 pi hz t + phase)` with faded ends.
fn loud(hz: f64, amp: f64, phase: f64, fs: u32) -> Vec<f64> {
    let n = (LOUD_S * fs as f64) as usize;
    let ramp = (FADE_S * fs as f64) as usize;
    (0..n)
        .map(|k| {
            let edge = k.min(n - 1 - k);
            let fade = if edge < ramp {
                0.5 - 0.5 * (PI * edge as f64 / ramp as f64).cos()
            } else {
                1.0
            };
            amp * fade * (2.0 * PI * hz * k as f64 / fs as f64 + phase).sin()
        })
        .collect()
}

/// The sine at one frequency that fits a record best.
struct Fit {
    amp: f64,
    /// Of what is left without it: the largest sample, and the mean square.
    left: f64,
    left_ms: f64,
}

fn fit(y: &[f64], hz: f64, fs: u32) -> Fit {
    let w = 2.0 * PI * hz / fs as f64;
    let (mut ss, mut cc, mut sc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (k, v) in y.iter().enumerate() {
        let (s, c) = (w * k as f64).sin_cos();
        ss += s * s;
        cc += c * c;
        sc += s * c;
        ys += v * s;
        yc += v * c;
    }
    let det = ss * cc - sc * sc;
    let (a, b) = ((ys * cc - yc * sc) / det, (yc * ss - ys * sc) / det);
    let (mut left, mut sum) = (0.0f64, 0.0);
    for (k, v) in y.iter().enumerate() {
        let (s, c) = (w * k as f64).sin_cos();
        let e = v - a * s - b * c;
        left = left.max(e.abs());
        sum += e * e;
    }
    Fit {
        amp: a.hypot(b),
        left,
        left_ms: sum / y.len() as f64,
    }
}

/// THD+N of a tone from its residual and total mean square; `None` for silence, `"-inf"` for zero residual.
fn thdn_db(rest: f64, mean_square: f64) -> Option<Value> {
    (mean_square > 0.0).then(|| db_value(10.0 * (rest / mean_square).log10()))
}

/// What a converter does with one signal that reaches full scale or goes above it between the samples.
fn check_loud(
    with_converter: &Convert,
    (from, to): (u32, u32),
    hz: f64,
    amp: f64,
    phase: f64,
) -> Result<Value> {
    // only a floating-point file holds a sample above full scale
    let input = if amp > 1.0 && phase == 0.0 {
        Subtype::Float32
    } else {
        Subtype::Pcm32
    };
    let not = |why: String| Ok(json!({"tested": false, "tone_hz": hz, "why": why}));
    let mut work = Work::new(None)?;
    let mut play = |amp: f64| -> Result<Vec<f64>> {
        let x = loud(hz, amp, phase, from);
        let (mut y, _) = convert_as(&[x], input, (from, to), with_converter, &mut work)?;
        let mut y = y.remove(0);
        let (a, b) = (
            (LOUD_READ_S.0 * to as f64) as usize,
            (LOUD_READ_S.1 * to as f64) as usize,
        );
        if y.len() < b {
            return Err(Error::Format("the output ends before the tone does".into()));
        }
        y.truncate(b);
        Ok(y.split_off(a))
    };
    let (full, quiet) = match play(amp).and_then(|f| Ok((f, play(amp / 2.0)?))) {
        Ok(v) => v,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(e) => return not(e.to_string()),
    };
    let Fit {
        amp: quiet_amp,
        left,
        ..
    } = fit(&quiet, hz, to);
    if quiet_amp < 0.05 || left > 0.05 * quiet_amp {
        return not("the tone 6 dB under the test level does not come out as a tone".into());
    }
    let expected = 2.0 * top(&quiet);
    let off = full
        .iter()
        .zip(&quiet)
        .map(|(f, q)| (f - 2.0 * q).abs())
        .fold(0.0, f64::max);
    let gain_db = db(2.0 * quiet_amp / amp);
    let wraps = full
        .iter()
        .zip(&quiet)
        .any(|(f, q)| f * q < 0.0 && (f - 2.0 * q).abs() > WRAPPED);
    let result = if wraps {
        "wraps"
    } else if off <= INTACT {
        if expected > 1.0 + INTACT {
            "above_full_scale"
        } else if gain_db < -0.1 {
            "keeps_headroom"
        } else {
            "intact"
        }
    } else if top(&full) >= 1.0 - INTACT {
        "clips"
    } else {
        "limits"
    };
    // what is not the tone, against everything that came out
    let mean_square = full.iter().map(|v| v * v).sum::<f64>() / full.len() as f64;
    let rest = fit(&full, hz, to).left_ms;
    let thdn_db = thdn_db(rest, mean_square);
    Ok(json!({
        "tested": true,
        "thdn_db": thdn_db,
        "tone_hz": hz,
        "result": result,
        "gain_db": gain_db,
        "peak_dbfs": db_value(amp_to_db(top(&full))),
        "expected_peak_dbfs": db_value(db(expected)),
        "largest_difference": off,
    }))
}

fn full_scale(with_converter: &Convert, from: u32, to: u32) -> Result<Value> {
    let sine = check_loud(with_converter, (from, to), 997.0, 1.0, 0.0)?;
    let quarter = from as f64 / 4.0;
    let inter_sample = if quarter > 0.45 * to as f64 {
        json!({"tested": false, "tone_hz": quarter,
               "why": "a quarter of the input rate is above the pass band of this pair"})
    } else {
        check_loud(
            with_converter,
            (from, to),
            quarter,
            INTER_SAMPLE_AMP,
            PI / 4.0,
        )?
    };
    let amp = 10f64.powf(OVERLOAD_DB / 20.0);
    let mut overload = check_loud(with_converter, (from, to), 997.0, amp, 0.0)?;
    overload["signal_after"] = json!("AES17-2020 6.6.8");
    if let Some(v) = db_of(&overload["thdn_db"]) {
        overload["above_rollover_limit"] = json!(v > ROLLOVER_DB);
    }
    Ok(json!({"sine": sine, "inter_sample": inter_sample, "overload": overload}))
}

/// The strongest crosstalk of any tone and direction.
pub(crate) fn strongest_crosstalk(channels: &Value) -> Option<f64> {
    let rows = channels["crosstalk"]["rows"].as_array()?;
    rows.iter()
        .flat_map(|r| [&r["left_to_right_db"], &r["right_to_left_db"]])
        .filter_map(db_of)
        .max_by(f64::total_cmp)
}

/// What fails a pair that was measured.
fn faults(r: &Value) -> Vec<String> {
    let mut out = vec![];
    if let Some(p) = stereo::problem(&r["channels"]) {
        out.push(format!("between the channels: {p}"));
    }
    for (key, what) in [
        ("sine", "a full-scale sine"),
        ("inter_sample", "a tone that peaks 3 dB above full scale"),
        ("overload", "a sine 3 dB above full scale"),
    ] {
        if r["full_scale"][key]["result"] == "wraps" {
            out.push(format!("the output wraps round on {what}"));
        }
    }
    out
}

/// Everything about one pair of rates.
pub fn measure_pair(
    with_converter: &Convert,
    from: u32,
    to: u32,
    ctl: &dyn Control,
) -> Result<Value> {
    let p = Plan::new(from, to)?;
    let mut work = Work::new(None)?;
    let x = p.signal();
    let proof = prove(&p, &x, &mut work, ctl)?;
    let (y, format) = convert(&p, &x, with_converter, &mut work)?;
    let due = p.total() * p.ticks_out;
    let step = match format.kind.as_str() {
        "int" => 2f64.powi(1 - format.bits as i32),
        _ => 0.0,
    };
    let a = analyse(&p, &y, step, ctl)?;
    let mut r = figures(&p, &a, proof)?;
    r["samples_too_many"] = json!(y.len() as i64 - due as i64);
    // the next file is as long as these
    drop((x, y, work));
    let delay = a.delay as f64 / f64::from(to);
    r["filtered"] = filtered::measure(with_converter, (from, to), &[delay], ctl)?.remove(0);
    r["output_format"] = format.to_json();
    r["channels"] = check_channels(with_converter, from, to)?;
    r["full_scale"] = full_scale(with_converter, from, to)?;
    Ok(r)
}

/// The built-in converter: a linear-phase filter of 256 periods of the lower rate, Kaiser window.
fn reference(i: &Path, o: &Path, rate: u32, _: &mut Work) -> Result<()> {
    let (x, from) = PcmStream::open(i)?.read_all()?;
    let g = gcd(from as usize, rate as usize);
    let (up, down) = (rate as usize / g, from as usize / g);
    let widest = up.max(down);
    let h = firwin_lowpass(256 * widest + 1, 0.96 / widest as f64, Window::Kaiser(16.0));
    let y: Vec<Vec<f64>> = x.iter().map(|c| resample_poly(c, up, down, &h)).collect();
    write_wav(o, &y, rate, Subtype::Float64)
}

/// Measures the converter for every pair of rates; `None` is the built-in one. A pair that cannot be measured is in `errors`.
pub fn run(command: Option<&str>, pairs: &[(u32, u32)], ctl: &dyn Control) -> Result<Value> {
    if let Some(c) = command {
        if let Some(word) = ["{input}", "{output}", "{rate}"]
            .iter()
            .find(|w| !c.contains(**w))
        {
            return Err(Error::Invalid(format!("the command has no {word}")));
        }
    }
    let external = |i: &Path, o: &Path, rate: u32, work: &mut Work| match run_template(
        command.unwrap_or_default(),
        i,
        o,
        Some(rate),
        work,
        ctl,
    ) {
        Err(Error::Io(e)) => Err(Error::Invalid(format!("the command did not start: {e}"))),
        r => r,
    };
    let converter: &Convert = if command.is_some() {
        &external
    } else {
        &reference
    };
    let (mut results, mut errors) = (vec![], vec![]);
    for (i, &(from, to)) in pairs.iter().enumerate() {
        ctl.progress(i as f64 / pairs.len() as f64, &format!("{from} to {to} Hz"));
        match measure_pair(converter, from, to, ctl) {
            Ok(r) => {
                for f in faults(&r) {
                    errors
                        .push(json!({"from_hz": from, "to_hz": to, "error": f, "measured": true}));
                }
                results.push(r);
            }
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => errors.push(json!({"from_hz": from, "to_hz": to, "error": e.to_string()})),
        }
    }
    ctl.progress(1.0, "done");
    Ok(json!({
        "class": "D",
        "converter": command.unwrap_or("reference"),
        "version": env!("CARGO_PKG_VERSION"),
        "pairs": results,
        "errors": errors,
    }))
}

/// The main figures as text, one block for each pair.
pub fn table(r: &Value) -> String {
    let mut out = String::new();
    let mut line = |name: &str, text: String| {
        out.push_str(format!("  {name:<14}{text}").trim_end());
        out.push('\n');
    };
    let num = |v: &Value, digits: usize| match db_of(v) {
        Some(x) => {
            let text = format!("{x:.digits$}");
            match text.strip_prefix('-') {
                Some(t) if t.bytes().all(|b| b"0.".contains(&b)) => t.to_string(), // no -0.000
                _ => text,
            }
        }
        None => "none".into(),
    };
    let hz = |v: &Value| match v.as_f64() {
        Some(x) => format!("{x:.0} Hz"),
        None => "not reached".into(),
    };
    let worst = |v: &Value| match (db_of(&v["level_db"]), db_of(&v["floor_db"])) {
        (Some(l), Some(f)) => format!(
            "{}{} dB (floor {} dB), tone {} lands at {}",
            if v["at_floor"] == true && l.max(f) != f64::NEG_INFINITY {
                "below "
            } else {
                ""
            },
            num(&db_value(l.max(f)), 1),
            num(&v["floor_db"], 1),
            hz(&v["tone_hz"]),
            hz(&v["lands_at_hz"])
        ),
        _ => "none can be there".into(),
    };
    for p in r["pairs"].as_array().into_iter().flatten() {
        line(
            &format!("{} to {}", hz(&p["from_hz"]), hz(&p["to_hz"])),
            String::new(),
        );
        let band = hz(&p["band_hz"]);
        let b = &p["pass_band"];
        line(
            "pass band",
            format!(
                "{} to {} dB up to {band} (+- {:.1e} dB); -0.1 dB at {}, -3 dB at {}",
                num(&b["lowest_db"], 4),
                num(&b["highest_db"], 4),
                b["error_db"].as_f64().unwrap_or(f64::NAN),
                hz(&b["down_0_1_db_hz"]),
                hz(&b["down_3_db_hz"])
            ),
        );
        let s = &p["stop_band"];
        line(
            "stop band",
            format!(
                "-60 dB from {}, -100 dB from {}",
                hz(&s["down_60_db_from_hz"]),
                hz(&s["down_100_db_from_hz"])
            ),
        );
        for name in ["images", "aliases"] {
            line(name, worst(&p[name]["worst"]));
            line(
                "",
                format!("up to {band}: {}", worst(&p[name]["worst_in_band"])),
            );
        }
        let i = &p["impulse"];
        line(
            "impulse",
            format!(
                "rings {} us before and {} us after the peak (to -60 dB; floor {} dB)",
                num(&i["ringing_before_us"], 0),
                num(&i["ringing_after_us"], 0),
                num(&i["floor_db"], 1)
            ),
        );
        let g = &p["group_delay"];
        line(
            "group delay",
            format!(
                "{} us at 1 kHz, varies by {} us up to {band} (+- {:.1e} us)",
                num(&g["at_1_khz_us"], 3),
                num(&g["variation_us"], 3),
                g["error_us"].as_f64().unwrap_or(f64::NAN)
            ),
        );
        for (name, text) in filtered::lines(&p["filtered"]) {
            line(name, text);
        }
        let c = &p["channels"];
        line(
            "channels",
            match (c["why"].as_str(), stereo::problem(c)) {
                (Some(why), _) => format!("not tested: {why}"),
                (None, Some(f)) => format!("FAULT: {f}"),
                (None, None) => format!(
                    "in order, with the same gain and delay; strongest crosstalk {} dB",
                    num(&strongest_crosstalk(c).map_or(Value::Null, db_value), 0)
                ),
            },
        );
        for (name, key) in [
            ("full scale", "sine"),
            ("inter-sample", "inter_sample"),
            ("3 dB above", "overload"),
        ] {
            let f = &p["full_scale"][key];
            line(
                name,
                match f["why"].as_str() {
                    Some(why) => format!("not tested: {why}"),
                    None => format!(
                        "{}: peak {} dBFS, gain {} dB",
                        match f["result"].as_str().unwrap_or("") {
                            "wraps" => "FAULT, wraps round",
                            "clips" => "clips",
                            "limits" => "changes with the level",
                            "keeps_headroom" => "keeps headroom",
                            "above_full_scale" => "goes above full scale, nothing cut",
                            _ => "nothing cut",
                        },
                        num(&f["peak_dbfs"], 2),
                        num(&f["gain_db"], 2)
                    ),
                },
            );
        }
        line(
            "gain",
            format!(
                "{} dB (+- {:.1e} dB){}",
                num(&p["gain_db"], 4),
                p["gain_error_db"].as_f64().unwrap_or(f64::NAN),
                if p["polarity_inverted"] == true {
                    ", polarity inverted"
                } else {
                    ""
                }
            ),
        );
    }
    for e in r["errors"].as_array().into_iter().flatten() {
        let text = e["error"].as_str().unwrap_or("").to_string();
        line(
            if e["measured"] == true {
                "FAIL"
            } else {
                "NOT MEASURED"
            },
            format!("{} to {}: {text}", hz(&e["from_hz"]), hz(&e["to_hz"])),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_zero_is_minus_infinity() {
        assert_eq!(db(0.0), f64::NEG_INFINITY);
        let l = level(0.0, 0.0, 1.0);
        assert_eq!(l["level_db"], "-inf");
        assert_eq!(l["floor_db"], "-inf");
        assert_eq!(l["at_floor"], true);
        assert_eq!(thdn_db(0.0, 0.5), Some(json!("-inf")));
        assert_eq!(thdn_db(0.0, 0.0), None);
        let r = json!({
            "pairs": [{
                "from_hz": 44_100,
                "to_hz": 48_000,
                "band_hz": 20_000,
                "images": {
                    "worst": {"level_db": "-inf", "floor_db": "-inf", "at_floor": true, "tone_hz": 1000.0, "lands_at_hz": 47_000.0},
                    "worst_in_band": {"level_db": "-inf", "floor_db": "-inf", "at_floor": true, "tone_hz": 1000.0, "lands_at_hz": 1000.0},
                },
                "aliases": {"worst": Value::Null, "worst_in_band": Value::Null},
            }]
        });
        let text = table(&r);
        assert!(text.contains("-inf dB (floor -inf dB)"), "{text}");
    }
}

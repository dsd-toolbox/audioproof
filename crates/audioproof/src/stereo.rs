//! Two channels: a check of what they have to do with each other, and the measurement of both (`--channels 2`).
//!
//! **The check.** `check_signal` is one short stereo record: an impulse in both channels, then two tones that are the same in
//! both and a third one that only this channel has. The third tones say which input an output channel holds. The impulses give
//! the delay between the channels to a sample, and the phases of the common tones the rest of it. Their levels give the
//! difference in gain. What is left between the tones is noise: two channels with a dither of their own have noise that is
//! not related, and one dither used twice has the same noise in both.
//!
//! **Both channels.** Every test plays one channel. [`measure`] puts a second signal beside it, two steady tones that no
//! test uses, and gives the converter both. All tests run twice: once with the test signal on the left, once on the right.

use crate::analyse::{argmax_abs, bh7, SINE_REF_DB};
use crate::control::{CancelOnly, Control};
use crate::decode::StopBand;
use crate::device::{Device, DeviceClass, DsdOut, Work};
use crate::dsd::{DsdFile, Kind};
use crate::encodefile::encode_to_file;
use crate::error::{Error, Result};
use crate::gate::GATE_METRICS;
use crate::levels::{db_of, db_to_amp, db_value, ref_dbfs};
use crate::measure::{audio_band, cfreq, nfft_for, tpdf, REF_NFFT};
use crate::memory::keep_fewest;
use crate::modulator::Modulator;
use crate::outformat::AudioFormat;
use crate::repeat::{self, measure_repeated, Part};
use crate::rng::Pcg64;
use dsd_signal::fft::rfft;
use dsd_signal::Complex64;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Names of the channels.
pub const SIDES: [&str; 2] = ["left", "right"];

// the record of the check, in seconds: silence with the impulse, the tones, and the part of them that is read
const IMPULSE_S: f64 = 0.3;
const TONES_S: f64 = 1.0;
const READ_S: f64 = 1.6;
const LENGTH_S: f64 = 2.7;
/// Where the impulse is looked for: a converter may delay it by 0.65 s.
const SEARCH_S: (f64, f64) = (0.1, 0.95);
/// Tones of both channels in Hz, and the one that only the left or only the right channel has.
const COMMON_HZ: [f64; 2] = [1000.0, 11_000.0];
const OWN_HZ: [f64; 2] = [2700.0, 6300.0];
/// Peak of each tone.
const TONE: f64 = 0.1;

/// An own tone this far below the strongest one, as a factor, is not in the channel.
const ABSENT: f64 = 0.1;
/// Largest difference in gain between the channels that is none.
pub const GAIN_LIMIT_DB: f64 = 0.01;
/// The same for the delay. One bit of DSD512 is 0.044 us.
pub const DELAY_LIMIT_US: f64 = 0.02;
/// The same for the end of the sound: the tones cross zero, so it is good to a millisecond.
const END_LIMIT_MS: f64 = 2.0;
/// Noise with a larger correlation is shared. Unrelated noise reads about 0.02.
const NOISE_LIMIT: f64 = 0.2;
/// Below this, against the level of the input, the noise is not judged: the sidelobes of the window, which are the same in both
/// channels, come close to it.
const QUIET_DBFS: f64 = -160.0;

/// The signal of the check at the rate `fs`.
pub(crate) fn check_signal(fs: u32) -> [Vec<f64>; 2] {
    let rate = fs as f64;
    let at = |s: f64| (s * rate) as usize;
    [0, 1].map(|c| {
        let mut x = tpdf(at(LENGTH_S), &mut Pcg64::seed(21 + c as u64));
        x[at(IMPULSE_S)] += db_to_amp(ref_dbfs());
        let tones = [COMMON_HZ[0], COMMON_HZ[1], OWN_HZ[c]].map(cfreq);
        for (i, v) in x.iter_mut().enumerate().skip(at(TONES_S)) {
            let t = i as f64 / rate;
            *v += TONE * tones.iter().map(|f| (2.0 * PI * f * t).sin()).sum::<f64>();
        }
        x
    })
}

/// The part of one output channel that is read, and what was found in it.
struct Heard {
    /// Sample of the impulse in the search range, and its value.
    impulse: (usize, f64),
    common: [Complex64; 2],
    own: [f64; 2],
    /// The last sample that belongs to the tones.
    end: usize,
    spectrum: Vec<Complex64>,
}

fn hear(y: &[f64], rate: f64, window: &[f64], side: &str) -> Result<Heard> {
    let at = |s: f64| (s * rate) as usize;
    let (from, n) = (at(READ_S), window.len());
    let part = y.get(from..from + n).ok_or_else(|| {
        Error::Format(format!(
            "the {side} output is too short to compare the channels"
        ))
    })?;
    let sum: f64 = window.iter().sum();
    let tone = |hz: f64| -> Complex64 {
        let w = -2.0 * PI * cfreq(hz) / rate;
        let z: Complex64 = part
            .iter()
            .zip(window)
            .enumerate()
            .map(|(k, (v, g))| Complex64::from_polar(v * g, w * k as f64))
            .sum();
        z * (2.0 / sum)
    };
    let common = COMMON_HZ.map(tone);
    let search = &y[at(SEARCH_S.0)..at(SEARCH_S.1)];
    let i = argmax_abs(search);
    let half = 0.5 * common[0].norm();
    let weighted: Vec<f64> = part.iter().zip(window).map(|(v, g)| v * g).collect();
    Ok(Heard {
        impulse: (i, search[i]),
        common,
        own: OWN_HZ.map(|hz| tone(hz).norm()),
        end: y.iter().rposition(|v| v.abs() > half).unwrap_or(0),
        spectrum: rfft(&weighted, n),
    })
}

/// Is the impulse more than a peak of the noise around it?
fn stands_out(y: &[f64], rate: f64, peak: f64) -> bool {
    let part = &y[(SEARCH_S.0 * rate) as usize..(SEARCH_S.1 * rate) as usize];
    let rms = (part.iter().map(|v| v * v).sum::<f64>() / part.len() as f64).sqrt();
    peak.abs() > 20.0 * rms
}

/// How much of the noise between the tones is the same in both channels, 0 to 1. `None` when there is too little noise to say.
fn noise_correlation(h: &[Heard; 2], rate: f64, window: &[f64]) -> Option<f64> {
    let n = window.len();
    let bin = |hz: f64| (hz * n as f64 / rate) as usize;
    let top = 20_000f64.min(0.45 * rate);
    let bins = bin(20.0)..bin(top);
    let power: f64 = window.iter().map(|w| w * w).sum();
    let loud = h.iter().all(|h| {
        let mut p: Vec<f64> = h.spectrum[bins.clone()]
            .iter()
            .map(|z| z.norm_sqr())
            .collect();
        p.sort_by(f64::total_cmp);
        // the median does not see the tones; that of noise is ln 2 of its mean
        let mean = p[p.len() / 2] / std::f64::consts::LN_2 / power;
        // a converter that turns the level down turns its noise down as well
        let gain = h.common[0].norm() / TONE;
        let noise = mean * top / (rate / 2.0) / (gain * gain);
        10.0 * noise.max(1e-300).log10() + SINE_REF_DB > QUIET_DBFS
    });
    // only the phases count, so that a few strong lines do not decide
    let sum: Complex64 = bins
        .clone()
        .map(|k| h[0].spectrum[k] * h[1].spectrum[k].conj())
        .filter(|z| z.norm() > 0.0)
        .map(|z| z / z.norm())
        .sum();
    loud.then(|| sum.norm() / bins.len() as f64)
}

/// Compare the two channels a converter made of [`check_signal`]. `faults` in the answer is empty when they belong together;
/// `remarks` holds what is no fault for certain.
pub(crate) fn check_outputs(ys: &[Vec<f64>], fs: u32) -> Result<Value> {
    let [l, r] = ys else {
        return Err(Error::Format(format!(
            "{} channel(s) came back where 2 went in",
            ys.len()
        )));
    };
    // the audio band alone: the noise of a modulator above it can be louder than the signal
    let ((l, m), (r, _)) = (audio_band(l, fs)?, audio_band(r, fs)?);
    let rate = fs as f64 / m as f64;
    let window = bh7(nfft_for(rate, REF_NFFT));
    let h = [
        hear(&l, rate, &window, SIDES[0])?,
        hear(&r, rate, &window, SIDES[1])?,
    ];
    let top = h.iter().flat_map(|h| h.own).fold(0.0, f64::max);
    if top.is_nan() || top < 1e-6 {
        return Err(Error::Format(
            "the tones are not in the output, so the channels cannot be compared".into(),
        ));
    }
    let holds = |h: &Heard| h.own.map(|v| v > ABSENT * top);
    let order = match (holds(&h[0]), holds(&h[1])) {
        ([true, false], [false, true]) => "as_given",
        ([false, true], [true, false]) => "swapped",
        _ => "mixed",
    };
    let (mut faults, mut remarks) = (vec![], vec![]);
    if order == "mixed" {
        let name = |h: &Heard| match holds(h) {
            [true, true] => "both inputs",
            [true, false] => "the left input",
            [false, true] => "the right input",
            [false, false] => "neither input",
        };
        faults.push(format!(
            "the left output holds {} and the right output {}",
            name(&h[0]),
            name(&h[1])
        ));
        return Ok(json!({"order": order, "faults": faults, "remarks": remarks}));
    }
    if order == "swapped" {
        faults.push("the channels are swapped".to_string());
    }
    for (h, y) in h.iter().zip([&l, &r]) {
        if !stands_out(y, rate, h.impulse.1) {
            return Err(Error::Format(
                "the impulse is not in the output, so the delay between the channels cannot be read"
                    .into(),
            ));
        }
    }
    // right against left, positive when the right one is later
    let mut delay = (h[1].impulse.0 as f64 - h[0].impulse.0 as f64) / rate;
    // from the low tone, and not from the signs of the impulses: where a filter makes the largest swings up and down nearly equal,
    // a little noise decides which one is found
    let turned = h[1].common[0] / h[0].common[0];
    let inverted = (turned.arg() + 2.0 * PI * cfreq(COMMON_HZ[0]) * delay).cos() < 0.0;
    let ratio = [0, 1].map(|k| {
        let q = h[1].common[k] / h[0].common[k];
        if inverted {
            -q
        } else {
            q
        }
    });
    // every step tells the next one which period it is
    for (q, hz) in ratio.iter().zip(COMMON_HZ.map(cfreq)) {
        let turns = -q.arg() / (2.0 * PI);
        delay = (turns + (hz * delay - turns).round()) / hz;
    }
    let delay_us = delay * 1e6;
    let gains = ratio.map(|q| 20.0 * q.norm().log10());
    let gain = if gains[0].abs() >= gains[1].abs() {
        gains[0]
    } else {
        gains[1]
    };
    let end_ms = ((h[1].end as f64 - h[0].end as f64) / rate - delay) * 1000.0;
    if inverted {
        faults.push("one channel is inverted against the other".into());
    }
    if gain.is_nan() || gain.abs() > GAIN_LIMIT_DB {
        faults.push(format!(
            "the right channel is {gain:+.3} dB against the left one"
        ));
    }
    if delay_us.is_nan() || delay_us.abs() > DELAY_LIMIT_US {
        faults.push(format!(
            "the right channel comes {:.3} us {} than the left one",
            delay_us.abs(),
            if delay_us > 0.0 { "later" } else { "earlier" }
        ));
    }
    if end_ms.abs() > END_LIMIT_MS {
        faults.push(format!(
            "the sound of the right channel is {:.1} ms {} than that of the left one",
            end_ms.abs(),
            if end_ms > 0.0 { "longer" } else { "shorter" }
        ));
    }
    let noise = noise_correlation(&h, rate, &window);
    if let Some(c) = noise.filter(|c| *c > NOISE_LIMIT) {
        remarks.push(format!(
            "the noise of the two channels is related (correlation {c:.2}): they seem to share one dither"
        ));
    }
    Ok(json!({
        "order": order,
        "gain_difference_db": gain,
        "delay_difference_us": delay_us,
        "end_difference_ms": end_ms,
        "polarity_differs": inverted,
        "noise_correlation": noise,
        "faults": faults,
        "remarks": remarks,
    }))
}

/// The faults of a check in one sentence.
pub(crate) fn problem(check: &Value) -> Option<String> {
    let f: Vec<&str> = check["faults"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    (!f.is_empty()).then(|| f.join("; "))
}

/// The second signal: two steady tones at frequencies no test uses, 6 dB below 0 dB SACD together.
fn partner(samples: Range<usize>, fs: u32) -> Vec<f64> {
    let a = db_to_amp(ref_dbfs()) / 4.0;
    let w = [1237.0, 7411.0].map(|f| 2.0 * PI * cfreq(f) / fs as f64);
    samples
        .map(|i| a * ((w[0] * i as f64).sin() + (w[1] * i as f64).sin()))
        .collect()
}

/// PCM rate the second signal is modulated from.
const PARTNER_RATE: u32 = 88_200;

/// A partner file, once it is made.
type Slot = Arc<Mutex<Option<PathBuf>>>;

/// The second signal as DSD. A file is made once for each DSD rate and length, and the lengths are powers of two in seconds, so
/// that many tests share one and the bits do not depend on which test asks first.
struct Partners {
    work: Mutex<Work>,
    made: Mutex<HashMap<(u32, usize), Slot>>,
}

impl Partners {
    fn file(&self, rate: u32, samples: usize, ctl: &dyn Control) -> Result<DsdFile> {
        let secs = samples.div_ceil(rate as usize).max(2).next_power_of_two();
        let slot = self
            .made
            .lock()
            .unwrap()
            .entry((rate, secs))
            .or_default()
            .clone();
        let mut slot = slot.lock().unwrap(); // a second test that needs it waits for the first
        if slot.is_none() {
            let path = self
                .work
                .lock()
                .unwrap()
                .path(&format!("partner-{rate}-{secs}.dsf"));
            let n = secs * PARTNER_RATE as usize;
            let src = move || -> Box<dyn Iterator<Item = Vec<f64>>> {
                let piece = 1 << 16;
                Box::new(
                    (0..n)
                        .step_by(piece)
                        .map(move |s| partner(s..(s + piece).min(n), PARTNER_RATE)),
                )
            };
            let quiet = CancelOnly(ctl);
            encode_to_file(&src, n, PARTNER_RATE, rate, Kind::Dsf, &path, &quiet)?;
            *slot = Some(path);
        }
        DsdFile::open(slot.as_ref().unwrap())
    }
}

/// A stereo converter as the tests see it: they play one channel, and the other one gets the second signal. A test that plays two
/// channels itself reaches the converter as it is.
struct OneOfTwo<'a> {
    dev: &'a dyn Device,
    side: usize,
    partners: &'a Partners,
}

impl OneOfTwo<'_> {
    /// `x` with the second signal beside it, when it is one channel.
    fn pair(&self, x: &[Vec<f64>], fs: u32) -> Option<[Vec<f64>; 2]> {
        let [one] = x else { return None };
        let mut two = [one.clone(), partner(0..one.len(), fs)];
        two.rotate_left(self.side);
        Some(two)
    }
    fn dsd_pair(&self, dsd: &DsdOut, ctl: &dyn Control) -> Result<Option<DsdOut>> {
        if dsd.channels() != 1 {
            return Ok(None);
        }
        let other = self.partners.file(dsd.rate, dsd.samples(), ctl)?;
        dsd.beside(other, self.side).map(Some)
    }
}

impl Device for OneOfTwo<'_> {
    fn name(&self) -> &str {
        self.dev.name()
    }
    fn dsd_rate(&self) -> u32 {
        self.dev.dsd_rate()
    }
    fn klass(&self) -> DeviceClass {
        self.dev.klass()
    }
    fn gain_db(&self) -> f64 {
        self.dev.gain_db()
    }
    fn target_rate(&self) -> Option<u32> {
        self.dev.target_rate()
    }
    fn extra_rates(&self) -> &[u32] {
        self.dev.extra_rates()
    }
    fn output_format(&self) -> Option<AudioFormat> {
        self.dev.output_format()
    }
    fn source_dsd_rate(&self) -> Option<u32> {
        self.dev.source_dsd_rate()
    }
    fn fed_in_stereo(&self) -> bool {
        true
    }
    fn stop_band(&self) -> StopBand {
        self.dev.stop_band()
    }
    fn modulator(&self) -> Modulator {
        self.dev.modulator()
    }
    fn takes_full_scale(&self) -> bool {
        self.dev.takes_full_scale()
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        match self.pair(x, fs) {
            Some(two) => self
                .dev
                .pcm_to_dsd(&two, fs, tag, work, ctl)?
                .only(self.side),
            None => self.dev.pcm_to_dsd(x, fs, tag, work, ctl),
        }
    }
    fn pcm_to_dsd_at(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        match self.pair(x, fs) {
            Some(two) => self
                .dev
                .pcm_to_dsd_at(dsd_rate, &two, fs, tag, work, ctl)?
                .only(self.side),
            None => self.dev.pcm_to_dsd_at(dsd_rate, x, fs, tag, work, ctl),
        }
    }
    fn pcm_to_dsd_float(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        match self.pair(x, fs) {
            Some(two) => self
                .dev
                .pcm_to_dsd_float(dsd_rate, &two, fs, tag, work, ctl)?
                .only(self.side),
            None => self.dev.pcm_to_dsd_float(dsd_rate, x, fs, tag, work, ctl),
        }
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let Some(two) = self.dsd_pair(dsd, ctl)? else {
            return self.dev.dsd_to_pcm(dsd, tag, work, ctl);
        };
        let (mut ys, fs) = self.dev.dsd_to_pcm(&two, tag, work, ctl)?;
        if ys.len() != 2 {
            return Err(Error::Invalid(format!(
                "{} wrote {} channel(s) where 2 went in",
                self.name(),
                ys.len()
            )));
        }
        Ok((vec![ys.swap_remove(self.side)], fs))
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        match self.dsd_pair(dsd, ctl)? {
            Some(two) => self.dev.dsd_to_dsd(&two, tag, work, ctl)?.only(self.side),
            None => self.dev.dsd_to_dsd(dsd, tag, work, ctl),
        }
    }
    fn reference_convert(
        &self,
        dsd: &DsdOut,
        target_rate: u32,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.dev.reference_convert(dsd, target_rate, work, ctl)
    }
}

/// Which of two values is the less good one: 0, 1, or `None` when they are equal or neither is better.
fn less_good(better: &str, a: f64, b: f64) -> Option<usize> {
    let d = match better {
        "higher" => a - b,
        "lower" => b - a,
        "abs" => b.abs() - a.abs(),
        _ => 0.0,
    };
    // not a number: both are silent
    (d != 0.0 && !d.is_nan()).then_some((d > 0.0) as usize)
}

/// One figure of both channels. `None` when neither has it.
pub(crate) fn row(
    label: &str,
    key: &str,
    better: &str,
    left: Option<f64>,
    right: Option<f64>,
) -> Option<Value> {
    let (mut worse, mut difference) = (None, None);
    match (left, right) {
        (None, None) => return None,
        (Some(a), Some(b)) => {
            worse = less_good(better, a, b).map(|i| SIDES[i]);
            // two silent channels do not differ
            difference = Some(if a == b { 0.0 } else { b - a });
        }
        _ => {}
    }
    Some(
        json!({"label": label, "key": key, "left": left.map(db_value), "right": right.map(db_value), "worse": worse, "difference_db": difference}),
    )
}

fn at<'v>(v: &'v mut Value, path: &[&str]) -> Option<&'v mut Value> {
    path.iter().try_fold(v, |v, k| v.get_mut(k))
}

/// The result of the left channel with every figure of `gate` and `compare` replaced by that of the right one where that is less
/// good. A figure that one channel does not have is null.
fn merge(mut left: Value, mut right: Value) -> Value {
    let figures = GATE_METRICS.iter().map(|m| (m.0, m.1, m.2));
    let more = repeat::figures().filter(|f| !GATE_METRICS.iter().any(|m| m.1 == f.1));
    let mut rows = vec![];
    for (label, path, better) in figures.chain(more) {
        let key = path.join(".");
        let read = |v: &mut Value| at(&mut v["metrics"], path).and_then(|v| db_of(v));
        let (a, b) = (read(&mut left), read(&mut right));
        let Some(r) = row(label, &key, better, a, b) else {
            continue;
        };
        if let Some(v) = at(&mut left["metrics"], path) {
            *v = match (a, b) {
                (Some(_), Some(b)) if r["worse"] == SIDES[1] => db_value(b),
                (Some(a), Some(_)) => db_value(a),
                _ => Value::Null,
            };
        }
        rows.push(r);
        let other = at(&mut right, &["metrics", "repeatability", "figures", &key]).cloned();
        let intervals = at(&mut left, &["metrics", "repeatability", "figures"]);
        if let (None, Some(all)) = (&other, intervals.and_then(Value::as_object_mut)) {
            all.remove(&key); // the interval of one channel is not that of both
        }
        let path = ["metrics", "repeatability", "figures", &key];
        if let (Some(a), Some(b)) = (at(&mut left, &path), other) {
            if let (Some(x), Some(y)) = (db_of(&a["mid_db"]), db_of(&b["mid_db"])) {
                if less_good(better, x, y) == Some(1) {
                    *a = b;
                }
            }
        }
    }
    let texts = |v: &Value| -> Vec<String> {
        let list = v.as_array().into_iter().flatten();
        list.filter_map(|t| t.as_str().map(String::from)).collect()
    };
    let named = |test: &str| format!("{test} (right channel)");
    let not_for = texts(&right["not_applicable"]);
    for (test, why) in right["not_run"].as_object().into_iter().flatten() {
        if !not_for.contains(test) {
            left["not_run"][named(test)] = why.clone();
        }
    }
    if let Some(e) = left["errors"].as_array_mut() {
        e.extend(texts(&right["errors"]).iter().map(|t| json!(named(t))));
    }
    let faults = texts(&right["FAIL"]);
    if !faults.is_empty() {
        let mut all = texts(&left["FAIL"]);
        all.extend(faults.iter().map(|t| named(t)));
        left["FAIL"] = json!(all);
    }
    if let Some(all) = left["notes"].as_array_mut() {
        for n in texts(&right["notes"]) {
            if !all.iter().any(|a| *a == n) {
                all.push(json!(n));
            }
        }
    }
    keep_fewest(&mut left, &right);
    if let Some(o) = right.as_object_mut() {
        o.remove("plots"); // those of the left channel are there
    }
    left["metrics"]["channel_comparison"] = json!(rows);
    left["right"] = right;
    left
}

/// The tests that are not repeated for the right channel: one plays no converter, the other one plays both channels itself.
const ONCE: [&str; 2] = ["reference_floor", "crosstalk"];

/// [`measure_repeated`] with one or two channels. With two, the converter always gets stereo, with another signal in each
/// channel, and both are measured. The result is that of the left channel, except for the figures `gate` and `compare`
/// use: each of them is the less good one of the two. `metrics.channel_comparison` has both, and `right` everything that was
/// measured of the right channel.
#[allow(clippy::too_many_arguments)] // the settings of a run
pub fn measure(
    dev: &dyn Device,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    runs: usize,
    jobs: usize,
    channels: u32,
    ctl: &dyn Control,
) -> Result<Value> {
    match channels {
        1 => return measure_repeated(dev, profile, in_rate, only, runs, jobs, ctl),
        2 => {}
        n => {
            return Err(Error::Invalid(format!(
                "{n} channels: one or two can be measured"
            )))
        }
    }
    let partners = Partners {
        work: Mutex::new(Work::new(None)?),
        made: Mutex::default(),
    };
    let one = |side: usize, only: Option<&[String]>| {
        let dev = OneOfTwo {
            dev,
            side,
            partners: &partners,
        };
        let part = Part {
            inner: ctl,
            run: side,
            runs: 2,
        };
        measure_repeated(&dev, profile, in_rate, only, runs, jobs, &part)
    };
    let mut left = one(0, only)?;
    let tests: Vec<String> = left["run"]["tests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str())
        .filter(|t| !ONCE.contains(t))
        .map(String::from)
        .collect();
    if !tests.is_empty() {
        left = merge(left, one(1, Some(&tests))?);
    }
    left["run"]["channels"] = json!(2);
    Ok(left)
}

/// The rows of a comparison as text.
pub(crate) fn rows_table(rows: &[Value]) -> String {
    let num = |v: &Value, sign: bool| match db_of(v) {
        Some(x) if sign => format!("{x:+.2}"),
        Some(x) => format!("{x:.2}"),
        None => "-".into(),
    };
    let mut lines = vec![format!(
        "{:<38}  {:>9}  {:>9}  {:>10}  less good",
        "Figure (dB)", SIDES[0], SIDES[1], "difference"
    )];
    for r in rows {
        // a difference that prints as 0.00 names no channel
        let d = r["difference_db"].as_f64();
        let shown = d.is_none_or(|d| d.abs() >= 0.005);
        lines.push(format!(
            "{:<38}  {:>9}  {:>9}  {:>10}  {}",
            r["label"].as_str().unwrap_or(""),
            num(&r["left"], false),
            num(&r["right"], false),
            num(&r["difference_db"], true),
            r["worse"].as_str().filter(|_| shown).unwrap_or("-")
        ));
    }
    lines.join("\n")
}

/// Both channels of a result (its `metrics`) side by side, or `None` when one was measured.
pub fn table(metrics: &Value) -> Option<String> {
    let rows = metrics.get("channel_comparison")?.as_array()?;
    Some(rows_table(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: u32 = 44_100;

    /// What the check says about the signal after `fault`.
    fn check(fault: impl Fn(&mut Vec<Vec<f64>>)) -> Value {
        let mut y = check_signal(FS).to_vec();
        fault(&mut y);
        check_outputs(&y, FS).unwrap()
    }

    fn near(v: &Value, want: f64, within: f64) {
        let got = v.as_f64().unwrap();
        assert!((got - want).abs() <= within, "{got}, not {want}");
    }

    #[test]
    fn equal_channels_have_no_fault() {
        for delay in [0, 1000] {
            let v = check(|y| {
                for c in y {
                    c.splice(0..0, vec![0.0; delay]);
                }
            });
            assert_eq!(
                (problem(&v), &v["order"]),
                (None, &json!("as_given")),
                "{v}"
            );
            near(&v["gain_difference_db"], 0.0, 1e-6);
            near(&v["delay_difference_us"], 0.0, 1e-4);
            assert_eq!(v["remarks"], json!([]));
        }
    }

    #[test]
    fn every_fault_between_the_channels_is_named() {
        let later = |n: usize| {
            check(move |y| {
                y[1].splice(0..0, vec![0.0; n]);
                let len = y[0].len();
                y[1].truncate(len);
            })
        };
        // one sample, a hundred, and a block of DSF
        for n in [1, 100, 512] {
            let v = later(n);
            near(&v["delay_difference_us"], n as f64 * 1e6 / FS as f64, 0.001);
            assert!(problem(&v).unwrap().contains("later"), "{v}");
        }
        let named = |v: Value, words: &str| {
            let p = problem(&v).unwrap_or_default();
            assert!(p.contains(words), "{words}: {v}");
        };
        named(check(|y| y.swap(0, 1)), "swapped");
        named(
            check(|y| y[1] = y[0].clone()),
            "the right output the left input",
        );
        named(check(|y| y[0].fill(0.0)), "the left output holds neither");
        named(
            check(|y| y[1].iter_mut().for_each(|v| *v = -*v)),
            "inverted",
        );
        let v = check(|y| y[1].iter_mut().for_each(|v| *v *= 0.99));
        near(&v["gain_difference_db"], -0.0873, 1e-4);
        named(v, "-0.087 dB");
        named(
            check(|y| {
                let n = y[1].len();
                y[1][n - 2000..].fill(0.0)
            }),
            "shorter",
        );
        assert!(check_outputs(&vec![vec![0.0; 3 * FS as usize]; 2], FS).is_err());
        assert!(check_outputs(&vec![vec![0.1; 1000]; 2], FS).is_err());
    }

    /// The same two channels turned up or down: the noise is judged alike, also when it is close to the limit on either side.
    #[test]
    fn the_level_does_not_change_the_noise_check() {
        // white noise of this level in dBFS, the same in both channels
        let shared = |dbfs: f64, gain: f64| {
            check(move |y| {
                for c in y.iter_mut() {
                    let mut rng = Pcg64::seed(5);
                    let peak = 1.5f64.sqrt() * db_to_amp(dbfs);
                    for v in c.iter_mut() {
                        *v = gain * (*v + peak * (2.0 * rng.random() - 1.0));
                    }
                }
            })
        };
        for (dbfs, judged) in [(-156.0, true), (-164.0, false)] {
            let base = shared(dbfs, 1.0);
            assert_eq!(base["noise_correlation"].is_f64(), judged, "{dbfs}: {base}");
            for gain in [0.25, 2.0] {
                let v = shared(dbfs, gain);
                assert_eq!(v["remarks"], base["remarks"], "{dbfs}, {gain}");
                assert_eq!(v["noise_correlation"].is_f64(), judged, "{gain}: {v}");
                if judged {
                    let want = base["noise_correlation"].as_f64().unwrap();
                    near(&v["noise_correlation"], want, 1e-6);
                }
            }
        }
    }

    /// The largest swings up and down are equal here, and the channels disagree on which one is the largest.
    #[test]
    fn a_filter_with_two_equal_swings_is_not_read_as_inverted() {
        let filtered = |sign: f64| {
            check(move |y| {
                let at = (IMPULSE_S * FS as f64) as usize;
                for (c, d) in y.iter_mut().zip([0, 1]) {
                    for i in (1..c.len()).rev() {
                        c[i] -= c[i - 1];
                    }
                    c[at + d] *= 1.001;
                }
                y[1].iter_mut().for_each(|v| *v *= sign);
            })
        };
        let v = filtered(1.0);
        assert_eq!((problem(&v), &v["polarity_differs"]), (None, &json!(false)));
        let v = filtered(-1.0);
        assert_eq!(
            problem(&v).unwrap(),
            "one channel is inverted against the other"
        );
    }

    /// 16 bits with dither: noise of its own in each channel, and the same noise in both.
    #[test]
    fn a_dither_used_twice_is_named() {
        let dithered = |seeds: [u64; 2]| {
            check(move |y| {
                for (c, s) in y.iter_mut().zip(seeds) {
                    let mut rng = Pcg64::seed(s);
                    for v in c.iter_mut() {
                        let d = rng.random() - rng.random();
                        *v = (*v * 32768.0 + d).round() / 32768.0;
                    }
                }
            })
        };
        let (own, shared) = (dithered([1, 2]), dithered([3, 3]));
        assert_eq!(own["remarks"], json!([]), "{own}");
        assert_eq!((problem(&own), problem(&shared)), (None, None));
        assert!(own["noise_correlation"].as_f64().unwrap() < 0.05, "{own}");
        assert!(shared["remarks"][0].as_str().unwrap().contains("dither"));
    }

    #[test]
    fn the_less_good_channel_is_reported() {
        let result = |sinad: Option<f64>, noise: f64, gain: f64| {
            json!({"metrics": {"tone_0dbsacd": {"sinad_db": sinad}, "noise": {"unweighted_dbfs": noise},
                "gain_error_db": gain}, "not_run": {}, "errors": [], "notes": [], "not_applicable": []})
        };
        let v = merge(
            result(Some(100.0), -90.0, 0.1),
            result(Some(97.0), -95.0, -0.2),
        );
        let m = &v["metrics"];
        assert_eq!(m["tone_0dbsacd"]["sinad_db"], 97.0);
        assert_eq!(m["noise"]["unweighted_dbfs"], -90.0);
        assert_eq!(m["gain_error_db"], -0.2);
        assert_eq!(m["channel_comparison"].as_array().unwrap().len(), 3);
        assert_eq!(m["channel_comparison"][0]["worse"], "right");
        assert_eq!(m["channel_comparison"][0]["difference_db"], -3.0);
        assert_eq!(v["right"]["metrics"]["noise"]["unweighted_dbfs"], -95.0);
        // a figure that only one channel has is no figure
        let mut bad = result(None, -95.0, 0.0);
        bad["errors"] = json!(["levels"]);
        bad["not_run"] = json!({"levels": "failed: x"});
        let v = merge(result(Some(100.0), -90.0, 0.1), bad);
        assert!(v["metrics"]["tone_0dbsacd"]["sinad_db"].is_null());
        assert_eq!(v["errors"], json!(["levels (right channel)"]));
        assert_eq!(v["not_run"]["levels (right channel)"], "failed: x");
        // and has no interval either
        let with_interval = |mut r: Value| {
            r["metrics"]["repeatability"] =
                json!({"figures": {"noise.unweighted_dbfs": {"mid_db": -90.0, "half_db": 0.1}}});
            r
        };
        let mut none = result(None, -95.0, 0.0);
        none["metrics"]["noise"]["unweighted_dbfs"] = Value::Null;
        none["metrics"]["repeatability"] = json!({"figures": {}});
        let v = merge(with_interval(result(None, -90.0, 0.0)), none);
        assert!(v["metrics"]["noise"]["unweighted_dbfs"].is_null());
        assert_eq!(v["metrics"]["repeatability"]["figures"], json!({}));
    }

    #[test]
    fn a_fault_of_the_right_channel_is_at_the_top_too() {
        let of = |fail: Option<&str>| {
            let mut r = json!({"metrics": {}, "not_run": {}, "errors": [], "notes": [], "not_applicable": []});
            if let Some(f) = fail {
                r["FAIL"] = json!([f]);
            }
            r
        };
        let v = merge(of(Some("a")), of(Some("b")));
        assert_eq!(v["FAIL"], json!(["a", "b (right channel)"]));
        assert_eq!(
            merge(of(None), of(Some("b")))["FAIL"],
            json!(["b (right channel)"])
        );
        assert_eq!(merge(of(Some("a")), of(None))["FAIL"], json!(["a"]));
        assert!(merge(of(None), of(None)).get("FAIL").is_none());
    }
}

// Copyright 2019 Google LLC, Andrew Hines
// Copyright 2026 The audioproof authors
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The audio mode of [ViSQOL](https://github.com/google/visqol) v3.3.3: a score from 1 (bad) to 5 (excellent) for how good a
//! changed sound seems to a listener who knows the original.
//!
//! Changed from the original: translated from C++ to Rust, audio mode only, and calculated with 64 bits where the original's
//! Fourier transform has 32. What the original does is kept, also where it looks unintended; those places say so. The model in
//! `model/` is Google's file, unchanged. `scripts/listener-scores.sh` compares the scores with those that Google publishes.
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)] // a band is one index into several arrays

use dsd_signal::fft::{irfft, next_fast_len, rfft};
use std::f64::consts::PI;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The only sample rate of the audio mode.
pub const RATE: u32 = 48_000;
/// Bands of the spectrogram, from 50 Hz to half the sample rate.
pub const BANDS: usize = 32;
/// The score of a file against itself: the listeners the model learned from did not give 5 to a hidden original either.
pub const BEST: f64 = 4.732;

/// Samples in one frame of the spectrogram, and from one frame to the next.
const WINDOW: usize = 3840;
const HOP: usize = 960;
/// Frames in one patch, the piece that is looked for in the other file.
const PATCH: usize = 30;
/// Frames a patch is looked for before and after its own place: 60 patches.
const SEARCH: usize = 60 * PATCH;
const LOWEST_HZ: f64 = 50.0;
/// Below this similarity the two are different sounds, and the model's answer means nothing.
const UNLIKE: f64 = 0.15;
const MODEL: &str = include_str!("../model/libsvm_nu_svr_model.txt");

type Frame = [f64; BANDS];

/// Why there is no score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The original or the changed sound is shorter than a second.
    TooShort,
    /// The original is silent.
    Silent,
    /// A sample is not a finite number.
    NotFinite,
    /// No piece of the original was found in the changed sound.
    NoMatch,
    Cancelled,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Fault::TooShort => "ViSQOL needs at least one second of sound",
            Fault::Silent => "the original is silent",
            Fault::NotFinite => "a sample is not a finite number",
            Fault::NoMatch => "no part of the original was found in the changed sound",
            Fault::Cancelled => "cancelled",
        })
    }
}

impl std::error::Error for Fault {}

#[derive(Debug, Clone)]
pub struct Score {
    /// The mean opinion score the model expects (MOS-LQO), 1 to 5; at most about [`BEST`].
    pub mos: f64,
    /// Mean similarity of the two spectrograms, 1 when they are the same.
    pub similarity: f64,
    /// The same for each band.
    pub bands: Frame,
    /// Pieces of 0.6 s of the original that were compared.
    pub patches: usize,
    /// Pieces of the original past the end of the changed sound. They do not count.
    pub left_out: usize,
    /// How fast the changed sound runs, 1.06 for 6 % faster, by the places where the pieces were found. It is exact to 1 % from
    /// ten seconds on, and wrong for a sound that repeats exactly. `None` with fewer than four pieces. The original program has no
    /// such figure; a changed speed lowers the score although nothing is damaged.
    pub speed: Option<f64>,
}

/// Score `changed` against `reference`, both with one channel at [`RATE`]. `cancelled` is asked between pieces of work.
pub fn score(
    reference: &[f64],
    changed: &[f64],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Score, Fault> {
    if reference.iter().chain(changed).any(|v| !v.is_finite()) {
        return Err(Fault::NotFinite);
    }
    if frames_in(reference.len()) < PATCH + PATCH / 2 || changed.len() < WINDOW {
        return Err(Fault::TooShort);
    }
    if reference.iter().all(|&v| v == 0.0) {
        return Err(Fault::Silent);
    }
    let changed = globally_aligned(reference, changed).0;
    if changed.len() < WINDOW {
        return Err(Fault::TooShort);
    }
    let changed = at_the_level_of(reference, changed);
    let bank = FilterBank::new();
    let mut spectra = [
        bank.spectrogram(reference, cancelled)?,
        bank.spectrogram(&changed, cancelled)?,
    ];
    let [r, c] = &mut spectra;
    prepare(r, c);
    let found = best_patches(r, c, cancelled)?;
    let left_out = patch_starts(r.len()).len() - found.len();
    let mut bands = [0.0; BANDS];
    let fine = parallel(found.len(), &|i| {
        (!cancelled()).then(|| finely_aligned(&bank, reference, &changed, &found[i]))
    });
    for one in fine {
        let one = one.ok_or(Fault::Cancelled)?;
        bands.iter_mut().zip(&one).for_each(|(b, v)| *b += v);
    }
    bands.iter_mut().for_each(|b| *b /= found.len() as f64);
    let similarity = mean(&bands);
    let mos = if similarity < UNLIKE {
        1.0
    } else {
        predict(&bands)
    };
    Ok(Score {
        mos,
        similarity,
        bands,
        patches: found.len(),
        left_out,
        speed: speed(&found),
    })
}

/// The middle of the speeds between pieces that are a quarter of the sound apart: a place where something was cut out or put in
/// lies between fewer than half of these pairs.
fn speed(found: &[Found]) -> Option<f64> {
    let apart = found.len() / 4;
    if apart == 0 {
        return None;
    }
    let step = |(a, b): (&Found, &Found)| b.there?.checked_sub(a.there?);
    let mut steps: Vec<usize> = found.iter().zip(&found[apart..]).filter_map(step).collect();
    steps.sort_unstable();
    let middle = *steps.get(steps.len() / 2)?;
    (middle > 0).then(|| (apart * PATCH) as f64 / middle as f64)
}

/// `f(0)`, `f(1)` and so on, by up to four threads. The result does not depend on their number.
fn parallel<T: Send>(n: usize, f: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |t| t.get())
        .clamp(1, 4);
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                return done;
            }
            done.push((i, f(i)));
        }
    };
    let mut all: Vec<(usize, T)> = std::thread::scope(|s| {
        let started: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        started
            .into_iter()
            .flat_map(|t| t.join().expect("a thread of ViSQOL"))
            .collect()
    });
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, v)| v).collect()
}

fn mean(x: &[f64]) -> f64 {
    x.iter().sum::<f64>() / x.len() as f64
}

// ---- alignment ----

/// The upper envelope as the original has it. Its Hilbert transform gives back a real signal, twice the input, without half of
/// the constant part and without the line at half the sample rate, so no transform is needed here.
fn envelope(x: &[f64]) -> Vec<f64> {
    let m = mean(x);
    let size = x.len().next_power_of_two().max(32);
    let sign = |i: usize| if i % 2 == 0 { 1.0 } else { -1.0 };
    let (mut dc, mut top) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        dc += v - m;
        top += (v - m) * sign(i);
    }
    let dc = dc / size as f64;
    let top = top / size as f64 * if x.len() == size { 1.0 } else { 2.0 };
    let one = |(i, v): (usize, &f64)| (2.0 * (v - m) - dc - top * sign(i)).abs() + m;
    x.iter().enumerate().map(one).collect()
}

/// By how many samples `a` is later than `b`: where the correlation of the two is largest, and the earliest such place.
fn lag(a: &[f64], b: &[f64]) -> i64 {
    let n = a.len().max(b.len());
    let size = next_fast_len(2 * n - 1);
    let mut fa = rfft(a, size);
    for (p, q) in fa.iter_mut().zip(rfft(b, size)) {
        *p *= q.conj();
    }
    let corr = irfft(&fa, size);
    let (mut best, mut at) = (f64::NEG_INFINITY, 0);
    for k in 1 - n as i64..n as i64 {
        let v = corr[k.rem_euclid(size as i64) as usize];
        if v > best {
            (best, at) = (v, k);
        }
    }
    at
}

/// `changed`, cut or with silence in front, so that it starts with `reference`; and the lag in seconds. A lag of more than half
/// the original is not believed.
fn globally_aligned(reference: &[f64], changed: &[f64]) -> (Vec<f64>, f64) {
    let k = lag(&envelope(reference), &envelope(changed));
    if k == 0 || k.unsigned_abs() as f64 > reference.len() as f64 / 2.0 {
        return (changed.to_vec(), 0.0);
    }
    let moved = if k < 0 {
        changed.get(-k as usize..).unwrap_or(&[]).to_vec()
    } else {
        let mut v = vec![0.0; k as usize];
        v.extend_from_slice(changed);
        v
    };
    (moved, k as f64 / RATE as f64)
}

fn at_the_level_of(reference: &[f64], mut changed: Vec<f64>) -> Vec<f64> {
    let power = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64;
    let gain = (power(reference) / power(&changed)).sqrt();
    if gain.is_finite() {
        changed.iter_mut().for_each(|v| *v *= gain);
    }
    changed
}

// ---- spectrogram ----

fn frames_in(samples: usize) -> usize {
    match samples.checked_sub(WINDOW) {
        Some(rest) => 1 + rest / HOP,
        None => 0,
    }
}

/// Slaney's gammatone filters: four sections of second order for each band, the lowest band first.
struct FilterBank {
    window: Vec<f64>,
    /// `x[n]` and `x[n-1]` of each section; there is no `x[n-2]`.
    b0: [Frame; 4],
    b1: [Frame; 4],
    a1: Frame,
    a2: Frame,
}

impl FilterBank {
    fn new() -> Self {
        let (ear_q, min_bw) = (9.26449, 24.7);
        let t = 1.0 / RATE as f64;
        let high = RATE as f64 / 2.0 + ear_q * min_bw;
        let step = ((LOWEST_HZ + ear_q * min_bw).ln() - high.ln()) / BANDS as f64;
        let mut bank = FilterBank {
            window: (0..WINDOW)
                .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f64 / (WINDOW - 1) as f64).cos())
                .collect(),
            b0: [[t; BANDS]; 4],
            b1: [[0.0; BANDS]; 4],
            a1: [0.0; BANDS],
            a2: [0.0; BANDS],
        };
        for band in 0..BANDS {
            let hz = ((BANDS - band) as f64 * step).exp() * high - ear_q * min_bw;
            let bt = 1.019 * 2.0 * PI * (hz / ear_q + min_bw) * t;
            let w = 2.0 * PI * hz * t;
            let (sin, cos, decay) = (w.sin(), w.cos(), (-bt).exp());
            bank.a1[band] = -2.0 * cos * decay;
            bank.a2[band] = (-2.0 * bt).exp();
            let roots = [
                (3.0 + 2f64.powf(1.5)).sqrt(),
                -(3.0 + 2f64.powf(1.5)).sqrt(),
                (3.0 - 2f64.powf(1.5)).sqrt(),
                -(3.0 - 2f64.powf(1.5)).sqrt(),
            ];
            // the gain at the middle of the band: the size of the four sections there, z = exp(iw)
            let mut gain = 1.0;
            for (section, root) in roots.iter().enumerate() {
                let b1 = -t * decay * (cos + root * sin);
                bank.b1[section][band] = b1;
                // |T + b1 / z| over |1 + a1 / z + a2 / z^2|
                let up = (t + b1 * cos).hypot(b1 * sin);
                let (re, im) = (
                    1.0 + bank.a1[band] * cos + bank.a2[band] * (2.0 * w).cos(),
                    bank.a1[band] * sin + bank.a2[band] * (2.0 * w).sin(),
                );
                gain *= up / re.hypot(im);
            }
            bank.b0[0][band] /= gain;
            bank.b1[0][band] /= gain;
        }
        bank
    }

    /// The level of one frame in each band.
    fn frame(&self, x: &[f64]) -> Frame {
        let mut z = [[[0.0; BANDS]; 2]; 4];
        let mut sum = [0.0; BANDS];
        for (v, w) in x.iter().zip(&self.window) {
            let mut y = [v * w; BANDS];
            for (s, [z0, z1]) in z.iter_mut().enumerate() {
                let (b0, b1) = (&self.b0[s], &self.b1[s]);
                for b in 0..BANDS {
                    let out = b0[b] * y[b] + z0[b];
                    z0[b] = b1[b] * y[b] + z1[b] - self.a1[b] * out;
                    z1[b] = -self.a2[b] * out;
                    y[b] = out;
                }
            }
            for b in 0..BANDS {
                sum[b] += y[b] * y[b];
            }
        }
        sum.map(|s| (s / x.len() as f64).sqrt())
    }

    fn spectrogram(
        &self,
        x: &[f64],
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<Frame>, Fault> {
        parallel(frames_in(x.len()), &|i| {
            (!cancelled()).then(|| self.frame(&x[i * HOP..i * HOP + WINDOW]))
        })
        .into_iter()
        .collect::<Option<_>>()
        .ok_or(Fault::Cancelled)
    }
}

/// Levels in dB, at least -45 dB and at most 45 dB below the loudest band of the same frame in either sound; then the lowest of
/// all is 0.
fn prepare(r: &mut [Frame], c: &mut [Frame]) {
    let floor = |f: &mut Frame, least: f64| f.iter_mut().for_each(|v| *v = v.max(least));
    for f in r.iter_mut().chain(c.iter_mut()) {
        // ten and not twenty times the logarithm of an amplitude, as the original does
        for v in f.iter_mut() {
            let level = if *v == 0.0 { f64::EPSILON } else { *v };
            *v = 10.0 * level.log10();
        }
        floor(f, -45.0);
    }
    for (a, b) in r.iter_mut().zip(c.iter_mut()) {
        let top = a.iter().chain(b.iter()).fold(f64::MIN, |m, &v| m.max(v));
        floor(a, top - 45.0);
        floor(b, top - 45.0);
    }
    let all = || r.iter().chain(c.iter()).flatten();
    let least = all().fold(f64::MAX, |m, &v| m.min(v));
    for f in r.iter_mut().chain(c.iter_mut()) {
        f.iter_mut().for_each(|v| *v -= least);
    }
}

// ---- similarity ----

/// Each value with its eight neighbours; at an edge the value itself stands for the one that is missing.
fn blurred(x: &[Frame]) -> Vec<Frame> {
    const CORNER: f64 = 0.0113033910173052;
    const SIDE: f64 = 0.0838251475442633;
    const MIDDLE: f64 = 0.619485845753726;
    let n = x.len();
    (0..n)
        .map(|c| {
            let (l, m, r) = (&x[c.saturating_sub(1)], &x[c], &x[(c + 1).min(n - 1)]);
            std::array::from_fn(|b| {
                let (d, u) = (b.saturating_sub(1), (b + 1).min(BANDS - 1));
                CORNER * (l[d] + l[u] + r[d] + r[u])
                    + SIDE * (l[b] + r[b] + m[d] + m[u])
                    + MIDDLE * m[b]
            })
        })
        .collect()
}

/// A patch with its local mean and variance.
struct Patch<'a> {
    x: &'a [Frame],
    mean: Vec<Frame>,
    var: Vec<Frame>,
}

impl<'a> Patch<'a> {
    fn new(x: &'a [Frame]) -> Self {
        let mean = blurred(x);
        let squares: Vec<Frame> = x.iter().map(|f| f.map(|v| v * v)).collect();
        let mut var = blurred(&squares);
        for (v, m) in var.iter_mut().flatten().zip(mean.iter().flatten()) {
            *v -= m * m;
        }
        Patch { x, mean, var }
    }

    /// The similarity (NSIM) of each band.
    fn like(&self, other: &Patch) -> Frame {
        const C1: f64 = 0.01 * 0.01;
        const C3: f64 = 0.03 * 0.03 / 2.0;
        let pairs = self.x.iter().zip(other.x);
        let product: Vec<Frame> = pairs
            .map(|(a, b)| std::array::from_fn(|i| a[i] * b[i]))
            .collect();
        let both = blurred(&product);
        let mut sum = [0.0; BANDS];
        for (c, both) in both.iter().enumerate() {
            let (ma, mb) = (&self.mean[c], &other.mean[c]);
            let (va, vb) = (&self.var[c], &other.var[c]);
            for b in 0..BANDS {
                let mm = ma[b] * mb[b];
                let level = (2.0 * mm + C1) / (ma[b] * ma[b] + mb[b] * mb[b] + C1);
                // rounding can make a variance negative in silence
                let spread = (va[b] * vb[b]).max(0.0).sqrt();
                sum[b] += level * (both[b] - mm + C3) / (spread + C3);
            }
        }
        sum.map(|s| s / self.x.len() as f64)
    }
}

/// The first frame of each patch of the original.
fn patch_starts(frames: usize) -> Vec<usize> {
    let first = PATCH / 2;
    let end = (frames - PATCH).max(first + 1);
    (first..end).step_by(PATCH).map(|i| i - 1).collect()
}

/// A patch of the original and where it was found in the changed sound; `None` when it is missing there.
struct Found {
    start: usize,
    there: Option<usize>,
    bands: Frame,
}

/// For every patch of the original the place in the changed sound, in the same order, that makes the sum of all similarities
/// largest. A patch may have no place.
fn best_patches(
    r: &[Frame],
    c: &[Frame],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Found>, Fault> {
    let frames = c.len();
    let starts: Vec<usize> = patch_starts(r.len());
    let used = starts
        .iter()
        .rposition(|&s| s <= frames + PATCH / 2)
        .map_or(0, |i| i + 1);
    let starts = &starts[..used];
    if used == 0 {
        return Err(Fault::NoMatch);
    }
    // silence behind the end
    let mut longer = c.to_vec();
    longer.resize(frames + PATCH, [0.0; BANDS]);
    let there: Vec<Patch> = parallel(frames, &|o| Patch::new(&longer[o..o + PATCH]));
    let here: Vec<Patch> = starts
        .iter()
        .map(|&s| Patch::new(&r[s..s + PATCH]))
        .collect();
    let places = |i: usize| starts[i].saturating_sub(SEARCH)..(starts[i] + SEARCH + 1).min(frames);
    let alike = parallel(used, &|i| {
        places(i)
            .map(|o| (!cancelled()).then(|| mean(&here[i].like(&there[o]))))
            .collect::<Option<Vec<f64>>>()
    });
    // the best sum up to patch i when it lies at o, and where patch i - 1 lies then; o itself when patch i has no place
    let mut sums = vec![0.0; frames];
    // kept for the places of each patch only, or the memory would grow with the square of the length
    let mut back: Vec<Vec<usize>> = Vec::with_capacity(used);
    for (i, alike) in alike.into_iter().enumerate() {
        let alike = alike.ok_or(Fault::Cancelled)?;
        // a place that was not looked at counts as 0, as in the original
        let mut now = vec![0.0; frames];
        let mut from = vec![0; frames];
        let (mut before, mut before_at) = (f64::MIN, usize::MAX);
        let mut seen = if i > 0 { places(i - 1).start } else { 0 };
        for (o, like) in places(i).zip(alike) {
            now[o] = like;
            if i == 0 {
                continue;
            }
            while seen < o {
                // of two equal sums, the later place
                if sums[seen] >= before && sums[seen] > f64::MIN {
                    (before, before_at) = (sums[seen], seen);
                }
                seen += 1;
            }
            now[o] += before;
            from[o] = before_at;
            if sums[o] > now[o] {
                (now[o], from[o]) = (sums[o], o);
            }
        }
        sums = now;
        back.push(from[places(i)].to_vec());
    }
    // a place that was not looked at leads to 0, as in the original
    let before = |i: usize, at: usize| {
        let kept = at.checked_sub(places(i).start);
        kept.and_then(|k| back[i].get(k)).copied().unwrap_or(0)
    };
    let mut at = places(used - 1)
        .reduce(|a, b| if sums[b] > sums[a] { b } else { a })
        .ok_or(Fault::NoMatch)?;
    let mut found = Vec::with_capacity(used);
    for i in (0..used).rev() {
        let missing = i > 0 && before(i, at) == at;
        found.push(Found {
            start: starts[i],
            there: (!missing).then_some(at),
            bands: if missing {
                [0.0; BANDS]
            } else {
                here[i].like(&there[at])
            },
        });
        if i > 0 {
            at = before(i, at);
            if at >= frames {
                return Err(Fault::NoMatch);
            }
        }
    }
    found.reverse();
    Ok(found)
}

/// The sound of the patch that starts at frame `start`, as the original cuts it: what is missing behind the end is put in front.
fn cut(x: &[f64], start: usize) -> Vec<f64> {
    let (rate, frame) = (RATE as f64, HOP as f64 / RATE as f64);
    let from = start as f64 * frame;
    let to = from + frame * PATCH as f64;
    let end = ((to * rate) as usize).min(x.len() - 1);
    let missing = to * rate - x.len() as f64;
    let mut out = vec![0.0; missing.max(0.0) as usize];
    out.extend_from_slice(&x[((from * rate) as usize).min(end)..end]);
    out
}

/// The similarity of a patch after its sound was aligned to the sample, when that is better than before.
fn finely_aligned(bank: &FilterBank, reference: &[f64], changed: &[f64], f: &Found) -> Frame {
    let Some(there) = f.there else {
        return f.bands;
    };
    let mut a = cut(reference, f.start);
    let (mut b, lag) = globally_aligned(&a, &cut(changed, there));
    if a.len() > b.len() {
        a.truncate(b.len());
    } else if a.len() < b.len() {
        let skip = ((lag * RATE as f64) as usize).min(a.len());
        b.truncate(a.len());
        a.drain(..skip);
        b.drain(..skip);
    }
    if a.len() < WINDOW {
        return f.bands;
    }
    let all = |x: &[f64]| -> Vec<Frame> {
        (0..frames_in(x.len()))
            .map(|i| bank.frame(&x[i * HOP..i * HOP + WINDOW]))
            .collect()
    };
    let (mut a, mut b) = (all(&a), all(&b));
    prepare(&mut a, &mut b);
    let new = Patch::new(&a).like(&Patch::new(&b));
    if mean(&new) < mean(&f.bands) {
        f.bands
    } else {
        new
    }
}

// ---- from similarity to score ----

/// The support vector regression of `model/libsvm_nu_svr_model.txt`.
fn predict(bands: &Frame) -> f64 {
    predict_by(MODEL, bands)
}

/// The line ends of `model` may be those of Windows.
fn predict_by(model: &str, bands: &Frame) -> f64 {
    let (head, vectors) = model.split_once("\nSV").expect("the model file");
    let named = |name: &str| -> f64 {
        let line = head.lines().find_map(|l| l.strip_prefix(name));
        line.and_then(|v| v.trim().parse().ok())
            .expect("the model file")
    };
    let gamma = named("gamma ");
    let mut sum = -named("rho ");
    for line in vectors.trim_start().lines() {
        let mut words = line.split_ascii_whitespace();
        let weight: f64 = words
            .next()
            .and_then(|w| w.parse().ok())
            .expect("the model file");
        // a band that is not named is 0
        let mut vector = [0.0; BANDS];
        for w in words {
            let (i, v) = w.split_once(':').expect("the model file");
            let i: usize = i.parse().expect("the model file");
            vector[i - 1] = v.parse().expect("the model file");
        }
        let far: f64 = vector.iter().zip(bands).map(|(a, b)| (a - b).powi(2)).sum();
        sum += weight * (-gamma * far).exp();
    }
    sum.clamp(1.0, 5.0)
}

#[cfg(test)]
mod tests;

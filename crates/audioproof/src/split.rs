//! Bleedless and Fullness: what was added to a separated voice, and what is missing from it.
//!
//! The formula is that of Solovyev and others, "MVSep Quality Checker", TISMIR 2026, doi 10.5334/tismir.366, equations 3 to 5: the
//! difference of two mel spectra in dB, split into its positive and its negative part. The article leaves the sizes open; they are
//! those of the program it names: 44.1 kHz, pieces of 4096 samples every 1024, and 512 bands.

use crate::control::Control;
use crate::error::{Error, Result};
use dsd_signal::fft::rfft;
use dsd_signal::resample::{default_filter, resample_poly};
use dsd_signal::window::hann;

const RATE: u32 = 44_100;
const SIZE: usize = 4096;
const HOP: usize = 1024;
const BANDS: usize = 512;
/// Everything further below the loudest band is taken as this far below it, in dB.
const RANGE_DB: f64 = 80.0;
/// Pieces in the stretch of about a second whose place is named.
const STRETCH: usize = 43;

/// 100 is the best of both scores.
pub(crate) struct Split {
    pub bleedless: f64,
    pub fullness: f64,
    /// Where the most was added, in seconds: the start of the worst second.
    pub added_at: Option<f64>,
    pub missing_at: Option<f64>,
}

/// The weights of one band, from its first bin on.
struct Band {
    first: usize,
    weights: Vec<f64>,
}

/// Triangles of equal area on the mel scale of Slaney's Auditory Toolbox, from 0 Hz to half the rate.
fn bands() -> Vec<Band> {
    // linear up to 1000 Hz, which is 15 mel, then 27 steps for a factor of 6.4
    let step = 6.4f64.ln() / 27.0;
    let hz = |mel: f64| {
        if mel < 15.0 {
            mel * 200.0 / 3.0
        } else {
            1000.0 * ((mel - 15.0) * step).exp()
        }
    };
    let top = 15.0 + (f64::from(RATE) / 2000.0).ln() / step;
    let edge: Vec<f64> = (0..BANDS + 2)
        .map(|i| hz(top * i as f64 / (BANDS + 1) as f64))
        .collect();
    let bin = f64::from(RATE) / SIZE as f64;
    edge.windows(3)
        .map(|e| {
            let first = (e[0] / bin).ceil() as usize;
            let last = ((e[2] / bin).floor() as usize).min(SIZE / 2);
            let weight = |k: usize| {
                let f = k as f64 * bin;
                let side = ((f - e[0]) / (e[1] - e[0])).min((e[2] - f) / (e[2] - e[1]));
                side.max(0.0) * 2.0 / (e[2] - e[0])
            };
            Band {
                first,
                weights: (first..=last).map(weight).collect(),
            }
        })
        .collect()
}

/// The mel spectrum in dB of every channel, one after the other. `f32` because a song has ten million values.
fn spectrum(data: &[Vec<f64>], bands: &[Band], ctl: &dyn Control) -> Result<Vec<f32>> {
    let window = hann(SIZE, false);
    let (mut out, mut most) = (vec![], f64::NEG_INFINITY);
    let mut piece = vec![0.0; SIZE];
    for x in data {
        for at in (0..=x.len()).step_by(HOP) {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            // the first piece has its middle at the first sample
            for (i, (p, w)) in piece.iter_mut().zip(&window).enumerate() {
                let v = (at + i)
                    .checked_sub(SIZE / 2)
                    .and_then(|k| x.get(k))
                    .unwrap_or(&0.0);
                *p = v * w;
            }
            let bins = rfft(&piece, SIZE);
            for b in bands {
                let sum: f64 = b
                    .weights
                    .iter()
                    .zip(&bins[b.first.min(bins.len())..])
                    .map(|(w, c)| w * c.norm())
                    .sum();
                let db = 20.0 * sum.max(1e-10).log10();
                most = most.max(db);
                out.push(db as f32);
            }
        }
    }
    let least = (most - RANGE_DB) as f32;
    out.iter_mut().for_each(|v| *v = v.max(least));
    Ok(out)
}

fn at_rate(data: &[Vec<f64>], rate: u32) -> Option<Vec<Vec<f64>>> {
    (rate != RATE).then(|| {
        let (up, down, h) = default_filter(RATE as usize, rate as usize);
        data.iter()
            .map(|x| resample_poly(x, up, down, &h))
            .collect()
    })
}

/// Where the worst stretch starts. `sums` has one value for each piece; `None` when all are 0.
fn worst(sums: &[f64]) -> Option<f64> {
    let n = STRETCH.min(sums.len());
    let (at, most) = sums
        .windows(n.max(1))
        .map(|w| w.iter().sum::<f64>())
        .enumerate()
        .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    (most > 0.0).then(|| (at * HOP) as f64 / f64::from(RATE))
}

/// `changed` against `reference`, which have the same number of channels, the same rate and no delay between them.
pub(crate) fn split(
    reference: &[Vec<f64>],
    changed: &[Vec<f64>],
    rate: u32,
    ctl: &dyn Control,
) -> Result<Split> {
    let bands = bands();
    let of = |data: &[Vec<f64>]| match at_rate(data, rate) {
        Some(new) => spectrum(&new, &bands, ctl),
        None => spectrum(data, &bands, ctl),
    };
    let (r, c) = (of(reference)?, of(changed)?);
    let pieces = r.len() / BANDS / reference.len().max(1);
    let (mut added, mut missing) = (vec![0.0; pieces], vec![0.0; pieces]);
    let (mut more, mut less) = (0usize, 0usize);
    for (i, (r, c)) in r.chunks(BANDS).zip(c.chunks(BANDS)).enumerate() {
        for (r, c) in r.iter().zip(c) {
            let d = f64::from(c - r);
            if d > 0.0 {
                added[i % pieces] += d;
                more += 1;
            } else if d < 0.0 {
                missing[i % pieces] -= d;
                less += 1;
            }
        }
    }
    let score = |sums: &[f64], n: usize| 100.0 / (1.0 + sums.iter().sum::<f64>() / n.max(1) as f64);
    Ok(Split {
        bleedless: score(&added, more),
        fullness: score(&missing, less),
        added_at: worst(&added),
        missing_at: worst(&missing),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::NoControl;
    use std::f64::consts::TAU;

    const N: usize = 3 * RATE as usize;

    /// The same numbers everywhere, from -1 to 1.
    fn noise(seed: u32) -> Vec<f64> {
        let mut x = seed;
        (0..N)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f64::from(x) / f64::from(1u32 << 31) - 1.0
            })
            .collect()
    }

    fn tone(hz: f64, level: f64) -> Vec<f64> {
        let at = |i: usize| i as f64 / f64::from(RATE);
        (0..N)
            .map(|i| level * (TAU * hz * at(i)).sin() * (0.6 + 0.4 * (TAU * 1.5 * at(i)).sin()))
            .collect()
    }

    /// `a` + `gain` * `b`
    fn plus(a: &[f64], gain: f64, b: &[f64]) -> Vec<f64> {
        a.iter().zip(b).map(|(a, b)| a + gain * b).collect()
    }

    fn sound() -> Vec<Vec<f64>> {
        [1u32, 2]
            .map(|ch| {
                let x = plus(&tone(220.0 * f64::from(ch), 0.3), 1.0, &tone(1870.0, 0.1));
                plus(&plus(&x, 1.0, &tone(6400.0, 0.03)), 0.01, &noise(ch))
            })
            .to_vec()
    }

    fn of(r: &[Vec<f64>], c: &[Vec<f64>]) -> Split {
        split(r, c, RATE, &NoControl).unwrap()
    }

    /// The scores that the authors' own program gives these sounds (`bleed_full` in `utils/metrics.py` of
    /// Music-Source-Separation-Training, run on 1 January 2027).
    #[test]
    fn the_scores_are_those_of_the_authors_program() {
        let r = sound();
        let z = [noise(11), noise(12)];
        let with = |own: f64, gain: f64| -> Vec<Vec<f64>> {
            let scaled = |x: &Vec<f64>| x.iter().map(|v| own * v).collect::<Vec<_>>();
            r.iter()
                .zip(&z)
                .map(|(x, z)| plus(&scaled(x), gain, z))
                .collect()
        };
        for (changed, bleedless, fullness) in [
            (with(1.0, 0.02), 11.91767, 26.80430),
            (with(0.8, 0.01), 20.86385, 26.54109),
            (with(0.5, 0.0), 100.0, 14.24380),
        ] {
            let s = of(&r, &changed);
            assert!((s.bleedless - bleedless).abs() < 0.001, "{}", s.bleedless);
            assert!((s.fullness - fullness).abs() < 0.001, "{}", s.fullness);
        }
    }

    #[test]
    fn a_sound_against_itself_has_nothing_added_and_nothing_missing() {
        let r = sound();
        let s = of(&r, &r);
        assert_eq!((s.bleedless, s.fullness), (100.0, 100.0));
        assert!(s.added_at.is_none() && s.missing_at.is_none());
    }

    #[test]
    fn what_is_added_and_what_is_missing_are_told_apart_and_found_at_their_place() {
        let r = sound();
        let part = |c: &[f64], f: &dyn Fn(usize, f64) -> f64| -> Vec<f64> {
            let inside = (RATE as usize * 3 / 2)..N;
            let new = |(i, &v)| if inside.contains(&i) { f(i, v) } else { v };
            c.iter().enumerate().map(new).collect()
        };
        let z = noise(11);
        let louder = r
            .iter()
            .map(|c| part(c, &|i, v| v + 0.1 * z[i]))
            .collect::<Vec<_>>();
        let s = of(&r, &louder);
        assert!(s.bleedless < 10.0 && s.fullness > s.bleedless * 2.0);
        assert!(
            (1.4..2.1).contains(&s.added_at.unwrap()),
            "{:?}",
            s.added_at
        );
        // over 0.3 s: a hard step is a click, and a click was added
        let fade = |i: usize| {
            let t = (i as f64 / f64::from(RATE) - 1.5) / 0.3;
            0.5 - 0.5 * (TAU / 2.0 * t.min(1.0)).cos()
        };
        let quieter = r
            .iter()
            .map(|c| part(c, &|i, v| v * 10f64.powf(-fade(i))))
            .collect::<Vec<_>>();
        let s = of(&r, &quieter);
        assert!(s.fullness < 10.0 && s.bleedless > 50.0, "{}", s.bleedless);
        assert!((1.4..2.1).contains(&s.missing_at.unwrap()));
    }

    #[test]
    fn more_of_the_same_damage_never_gives_a_better_score() {
        let r = sound();
        let z = noise(11);
        let (mut added, mut missing) = (100.0, 100.0);
        for gain in [0.001, 0.003, 0.01, 0.03, 0.1, 0.3] {
            let c: Vec<_> = r.iter().map(|x| plus(x, gain, &z)).collect();
            let s = of(&r, &c);
            assert!(s.bleedless < added, "{gain}: {} {added}", s.bleedless);
            added = s.bleedless;
        }
        for gain in [0.9, 0.7, 0.5, 0.3, 0.1] {
            let c: Vec<Vec<f64>> = r
                .iter()
                .map(|x| x.iter().map(|v| v * gain).collect())
                .collect();
            let s = of(&r, &c);
            assert!(s.fullness < missing, "{gain}: {} {missing}", s.fullness);
            missing = s.fullness;
        }
    }
}

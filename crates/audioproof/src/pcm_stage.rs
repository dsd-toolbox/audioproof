//! The `pcm-stage` command: what a PCM to PCM stage that keeps the sample rate does to the signal (class E): a bit-depth
//! reduction with or without dither, a volume control, an equaliser, a limiter.
//!
//! **Signal.** One mono file for each rate `fs`: silence, one impulse, then steady tones one after the other. Every tone is
//! analysed over `fs` samples, one second, so a bin is 1 Hz wide and a tone of a whole number of Hz makes whole periods in the
//! window and has a bin of its own. No window function is needed, and no tone leaks into another bin. Before each window comes
//! a lead-in for the stage to settle in; the tone fades in and out over 20 ms, so that no click starts a filter ringing.
//!
//! **Tones.** 1 kHz at 14 levels from -1 to -100 dBFS (level, linearity, harmonics, noise next to a tone), 31 tones from 20 Hz to
//! 20 kHz or 0.45 of the rate at -20 dBFS (response), and one silent segment (noise without a signal).
//!
//! **Delay.** The impulse gives the delay in whole samples. The window of each tone starts that much later, and the phase of the
//! tone is counted back by it, so a pure delay has a response with the phase 0, and a polarity inversion the phase 180 degrees.
//!
//! **Floors.** A line is a bin of the spectrum. The rest of the spectrum is the floor of the line: the mean of the bins that
//! are not lines. A stage that works on a 16-bit grid makes an error that repeats with the tone, so it has energy only in every
//! `gcd(bin, fs)`-th bin; only those bins are counted. The rounding of the output file is a second floor. A level less than
//! [`LINE_MARGIN_DB`] above its floor is an upper limit.
//!
//! **Filters.** THD+N, dynamic range, idle noise, maximum level and intermodulation as an analyser reads them come from a file of their own ([`crate::filtered`]).
//!
//! **Two channels.** With `--channels 2` both channels are measured at the same time, and each plays its tones in another order, so
//! that no two tones of the same frequency meet. While one is silent the other plays 1 kHz at -1 dBFS.
//!
//! **Proof.** Before a command is measured, a stage with a known fault goes the same way: it is delayed by 7 samples, inverted, and
//! then y = x + a x^2 + b x^3. For a tone of amplitude A the lines are known in closed form: the tone has A + 3 b A^3 / 4, the
//! second harmonic a A^2 / 2, the third b A^3 / 4, and nothing else. The noise next to a tone, unweighted and A-weighted, and its
//! density in the third octaves, follow from the same two harmonics. If one differs by more than `PROOF_LIMIT`, the rate is not
//! measured.

use crate::analyse::a_weight_db;
use crate::control::Control;
use crate::device::{failed_soon, run_template, Work};
use crate::error::{Error, Result};
use crate::filtered;
use crate::levels::{db_of, db_value, SILENT};
use crate::outformat::AudioFormat;
use crate::pcm::PcmStream;
use crate::resampler::{self, convert_channels, convert_signal, db, gcd, with, Convert};
use crate::stereo;
use crate::wav::{write_wav, Subtype};
use dsd_signal::fft::rfft;
use dsd_signal::Complex64;
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;
use std::time::Instant;

/// The rates that are measured when none is named.
pub const DEFAULT_RATES: [u32; 2] = [44_100, 96_000];
/// Peak levels of the 1 kHz tones in dBFS, highest first.
const LEVELS: [f64; 14] = [
    -1.0, -3.0, -6.0, -10.0, -20.0, -30.0, -40.0, -50.0, -60.0, -70.0, -80.0, -90.0, -95.0, -100.0,
];
/// The level of the gain and of the response.
const REFERENCE_DBFS: f64 = -20.0;
/// The tone that the noise is measured next to.
const NOISE_DBFS: f64 = -60.0;
/// Levels of the harmonics: where missing dither shows, and where clipping shows.
const HARMONIC_DBFS: [f64; 5] = [-1.0, -60.0, -80.0, -90.0, -100.0];
/// The orders counted: 2nd to 9th. 9 kHz is below 0.45 of the lowest rate.
const ORDERS: std::ops::RangeInclusive<usize> = 2..=9;
/// Tones of the response, from 20 Hz to its top, a third of an octave apart or less.
const RESPONSE_POINTS: usize = 31;
/// Peak of the impulse.
const IMPULSE: f64 = 0.5;
/// A level that is behind the gain by more than this has fallen behind.
const BEHIND_DB: f64 = 0.1;
/// A line less than this above the floor of its bin is an upper limit. The strongest of a few bins that hold only noise stands
/// 12 dB above their mean in one of 10^7 cases.
pub const LINE_MARGIN_DB: f64 = 12.0;
/// A noise level less than this above the rounding floor is an upper limit: twice its power.
const NOISE_MARGIN_DB: f64 = 3.0;
/// Largest difference between a line and the formula of the proof, as a peak amplitude (-180 dBFS). The input is a 32-bit file,
/// whose rounding is at -186 dBFS.
const PROOF_LIMIT: f64 = 1e-9;
/// Largest relative difference of the noise from the formula of the proof.
const PROOF_NOISE: f64 = 1e-3;
/// The faults of the proof stage.
const PROOF_A: f64 = 0.1;
const PROOF_B: f64 = 0.1;
const PROOF_DELAY: usize = 7;

/// A rate in Hz, for the command line.
pub fn parse_rate(s: &str) -> std::result::Result<u32, String> {
    let r = s.trim().parse::<u32>().map_err(|e| format!("{s:?}: {e}"))?;
    Plan::new(r).map_err(|e| e.to_string())?;
    Ok(r)
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Level(usize),
    Response,
    Silence,
}

struct Seg {
    /// Frequency in Hz, which is also the bin; 0 for silence.
    bin: usize,
    amp: f64,
    role: Role,
}

/// The signal of one rate, and where its parts are.
struct Plan {
    fs: usize,
    segs: Vec<Seg>,
    /// How many places later each part is played; the last ones come first.
    shift: usize,
    /// Top of the noise band: 20 kHz, or 0.45 of a low rate.
    top_noise: usize,
}

impl Plan {
    fn new(rate: u32) -> Result<Self> {
        if !(32_000..=768_000).contains(&rate) {
            return Err(Error::Invalid(format!(
                "{rate}: a rate has to be from 32000 to 768000 Hz"
            )));
        }
        let fs = rate as usize;
        let top_response = (0.45 * fs as f64).min(20_000.0) as usize;
        let top_noise = if rate >= 44_100 {
            20_000
        } else {
            (0.45 * fs as f64) as usize
        };
        let mut segs: Vec<Seg> = LEVELS
            .iter()
            .enumerate()
            .map(|(i, l)| Seg {
                bin: 1000,
                amp: 10f64.powf(l / 20.0),
                role: Role::Level(i),
            })
            .collect();
        segs.push(Seg {
            bin: 0,
            amp: 0.0,
            role: Role::Silence,
        });
        let mut p = Plan {
            fs,
            segs,
            shift: 0,
            top_noise,
        };
        let top = top_response as f64;
        let mut last = 0;
        for i in 0..RESPONSE_POINTS {
            let hz = 20.0 * (top / 20.0).powf(i as f64 / (RESPONSE_POINTS - 1) as f64);
            let k = p.usable(hz.round() as usize);
            if k > last {
                p.segs.push(Seg {
                    bin: k,
                    amp: 10f64.powf(REFERENCE_DBFS / 20.0),
                    role: Role::Response,
                });
                last = k;
            }
        }
        Ok(p)
    }
    /// The nearest bin to `k` whose repeats are so few that the rounding error of the stage fills at least 30 bins of the band.
    fn usable(&self, k: usize) -> usize {
        (0..)
            .flat_map(|d| [k.saturating_sub(d), k + d])
            .find(|&k| k > 0 && gcd(k, self.fs) * 30 <= self.top_noise)
            .unwrap()
    }
    fn guard_in(&self) -> usize {
        self.fs * 3 / 10
    }
    fn seg_len(&self) -> usize {
        self.guard_in() + self.fs + self.fs / 10
    }
    fn impulse(&self) -> usize {
        self.fs / 4
    }
    /// The first sample of the window of segment `i`, without the delay of the stage.
    fn start(&self, i: usize) -> usize {
        let place = (i + self.shift) % self.segs.len();
        self.fs + place * self.seg_len() + self.guard_in()
    }
    fn total(&self) -> usize {
        self.fs + self.segs.len() * self.seg_len() + self.fs / 2
    }
    fn level_index(&self, dbfs: f64) -> usize {
        LEVELS.iter().position(|l| *l == dbfs).unwrap()
    }
    fn signal(&self) -> Vec<f64> {
        let mut x = vec![0.0; self.total()];
        x[self.impulse()] = IMPULSE;
        let ramp = self.fs / 50;
        for (i, s) in self.segs.iter().enumerate().filter(|(_, s)| s.bin > 0) {
            let at = self.start(i) - self.guard_in();
            let len = self.seg_len();
            for (j, v) in x[at..at + len].iter_mut().enumerate() {
                let phase =
                    (s.bin as u64 * (at + j) as u64 % self.fs as u64) as f64 / self.fs as f64;
                let edge = j.min(len - 1 - j);
                let fade = if edge < ramp {
                    0.5 - 0.5 * (PI * edge as f64 / ramp as f64).cos()
                } else {
                    1.0
                };
                *v = s.amp * fade * (2.0 * PI * phase).cos();
            }
        }
        x
    }
}

/// The test signal for a rate, one channel.
pub fn stimulus(rate: u32) -> Result<Vec<f64>> {
    Ok(Plan::new(rate)?.signal())
}

/// A bin that holds frequency `f` after the spectrum is folded at half the rate.
fn fold(f: usize, n: usize) -> usize {
    let b = f % n;
    if 2 * b > n {
        n - b
    } else {
        b
    }
}

/// Noise next to a tone, or without one.
struct Noise {
    /// Mean square of the bins of the band, with the tone left out, and the same with A-weighting.
    ms: f64,
    ms_a: f64,
    /// What the rounding of the output file alone would give.
    floor_ms: f64,
    floor_ms_a: f64,
    /// Per third octave: centre, first and last bin, mean square.
    thirds: Vec<(f64, usize, usize, f64)>,
    /// Mean square of one bin of the rounding of the output file.
    floor_bin: f64,
}

struct SegResult {
    /// Gain and phase of the tone, as a peak amplitude: the response times the input amplitude, delay taken out.
    h: Complex64,
    /// Peak amplitude of the 2nd to the 9th harmonic.
    harmonics: Vec<f64>,
    /// Peak amplitude of the noise in one bin, without lines.
    floor: f64,
    noise: Option<Noise>,
    exactly_zero: bool,
    dc: f64,
}

struct Analysis {
    delay: i64,
    peak: f64,
    peak_floor: f64,
    segs: Vec<SegResult>,
}

/// Steps of the output: `2^(1 - bits)` for integers, 0 for floating point.
fn step_of(f: &AudioFormat) -> f64 {
    match f.kind.as_str() {
        "int" => 2f64.powi(1 - f.bits as i32),
        _ => 0.0,
    }
}

fn top(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// Centres of the third octaves of 10^0.1 steps from 20 Hz up to `top`.
fn thirds(top: usize) -> Vec<f64> {
    (-17..=13)
        .map(|n| 1000.0 * 10f64.powf(n as f64 / 10.0))
        .filter(|f| *f <= top as f64)
        .collect()
}

fn analyse_seg(
    p: &Plan,
    y: &[f64],
    i: usize,
    delay: i64,
    format: &AudioFormat,
    proof: f64,
) -> Result<SegResult> {
    let (n, seg) = (p.fs, &p.segs[i]);
    let at = p.start(i) as i64 + delay;
    let part = usize::try_from(at)
        .ok()
        .and_then(|a| y.get(a..a + n))
        .ok_or_else(|| Error::Format("the output ends before the last tone".into()))?;
    let spec = rfft(part, n);
    let amp = |b: usize| 2.0 * spec[b].norm() / n as f64;
    let k = seg.bin;
    let turns = (k as u64 * p.start(i) as u64 % n as u64) as f64 / n as f64;
    let h = if k > 0 {
        spec[k] * (2.0 / n as f64) * Complex64::from_polar(1.0, -2.0 * PI * turns)
    } else {
        Complex64::new(0.0, 0.0)
    };
    // lines: the tone and its harmonics, which a stage with a known fault makes on purpose
    let lines: Vec<usize> = (1..=*ORDERS.end())
        .filter(|_| k > 0)
        .map(|m| fold(k * m, n))
        .collect();
    let harmonics = if matches!(seg.role, Role::Level(_)) {
        ORDERS.map(|m| amp(fold(k * m, n))).collect()
    } else {
        vec![]
    };
    // rounding of the output file: an integer grid, or the mantissa of a float
    let msq = part.iter().map(|v| v * v).sum::<f64>() / n as f64;
    let var = match format.kind.as_str() {
        "int" => step_of(format).powi(2) / 12.0,
        _ if format.bits <= 32 => 2f64.powi(-48) * msq / 3.0,
        _ => 2f64.powi(-106) * msq / 3.0,
    }
    // the test signal is a 32-bit file: its rounding is in every output
    + 2f64.powi(-62) / 12.0;
    let floor_bin = 2.0 * var / n as f64;
    let (lo, hi) = (20, p.top_noise);
    let repeats = if k > 0 { gcd(k, n) } else { 1 };
    let sparse: Vec<f64> = (lo..=hi)
        .filter(|b| b % repeats == 0 && !lines.contains(b))
        .map(|b| amp(b).powi(2))
        .collect();
    if sparse.len() < 4 {
        return Err(Error::Format(format!(
            "{} Hz: too few bins are left to find the noise next to the tone",
            k
        )));
    }
    let mean = sparse.iter().sum::<f64>() / sparse.len() as f64;
    let floor = mean.sqrt().max((2.0 * floor_bin).sqrt()).max(proof);
    let wanted = matches!(seg.role, Role::Silence)
        || matches!(seg.role, Role::Level(l) if LEVELS[l] == NOISE_DBFS);
    let noise = wanted.then(|| {
        let bins: Vec<usize> = (lo..=hi).filter(|b| *b != k).collect();
        let w = |b: usize| 10f64.powf(a_weight_db(b as f64) / 10.0);
        let ms_of = |b: usize| 2.0 * spec[b].norm_sqr() / (n as f64).powi(2);
        let bands = thirds(hi)
            .into_iter()
            .map(|fc| {
                let (a, z) = (fc / 10f64.powf(0.05), fc * 10f64.powf(0.05));
                let inside: Vec<usize> = bins
                    .iter()
                    .copied()
                    .filter(|&b| b as f64 >= a && (b as f64) < z)
                    .collect();
                (
                    fc,
                    *inside.first().unwrap_or(&0),
                    *inside.last().unwrap_or(&0),
                    inside.iter().map(|&b| ms_of(b)).sum::<f64>(),
                )
            })
            .filter(|b| b.2 >= b.1 && b.1 > 0)
            .collect();
        Noise {
            ms: bins.iter().map(|&b| ms_of(b)).sum(),
            ms_a: bins.iter().map(|&b| ms_of(b) * w(b)).sum(),
            floor_ms: floor_bin * bins.len() as f64,
            floor_ms_a: floor_bin * bins.iter().map(|&b| w(b)).sum::<f64>(),
            thirds: bands,
            floor_bin,
        }
    });
    Ok(SegResult {
        h,
        harmonics,
        floor,
        noise,
        exactly_zero: part.iter().all(|v| *v == 0.0),
        dc: part.iter().sum::<f64>() / n as f64,
    })
}

fn analyse(
    p: &Plan,
    y: &[f64],
    format: &AudioFormat,
    proof: f64,
    ctl: &dyn Control,
) -> Result<Analysis> {
    let fs = p.fs;
    let origin = p.impulse();
    let ms = |t: f64| (t * fs as f64) as usize;
    let (lo, hi) = (origin - ms(0.2), origin + ms(0.4));
    let part = y
        .get(lo..hi)
        .ok_or_else(|| Error::Format("the output ends before the impulse".into()))?;
    let peak = top(part);
    let floor = top(&y[ms(0.05)..ms(0.2)]).max(step_of(format) / 2.0);
    if peak < 1e-6 || peak < 4.0 * floor {
        return Err(Error::Format(
            "the impulse is not in the output: it is silent, too noisy, or more than 0.2 s early or 0.4 s late".into(),
        ));
    }
    let at = part.iter().position(|v| v.abs() == peak).unwrap();
    let delay = (lo + at) as i64 - origin as i64;
    let mut segs = Vec::with_capacity(p.segs.len());
    for i in 0..p.segs.len() {
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        segs.push(analyse_seg(p, y, i, delay, format, proof)?);
    }
    Ok(Analysis {
        delay,
        peak: y[lo + at],
        peak_floor: floor,
        segs,
    })
}

/// A stage with a known fault: delayed, inverted, then y = x + a x^2 + b x^3.
fn proof_stage(i: &Path, o: &Path, rate: u32, _: &mut Work) -> Result<()> {
    let (x, _) = PcmStream::open(i)?.read_all()?;
    let y: Vec<f64> = (0..x[0].len())
        .map(|n| {
            let v = n.checked_sub(PROOF_DELAY).map_or(0.0, |m| x[0][m]);
            -(v + PROOF_A * v * v + PROOF_B * v * v * v)
        })
        .collect();
    write_wav(o, &[y], rate, Subtype::Float64)
}

/// Measures the proof stage and returns the largest difference from its formulas, as an amplitude.
fn prove(p: &Plan, x: &[f64], work: &mut Work, ctl: &dyn Control) -> Result<f64> {
    let (y, format) = convert_signal(x, p.fs as u32, p.fs as u32, &proof_stage, work)?;
    let a = analyse(p, &y, &format, 0.0, ctl)?;
    let bad = |what: String| {
        Err(Error::Invalid(format!(
            "the measurement does not find the known faults of the test stage ({what}): nothing was measured"
        )))
    };
    if a.delay != PROOF_DELAY as i64 {
        return bad(format!("delay {} samples, not {PROOF_DELAY}", a.delay));
    }
    let mut worst = 0.0f64;
    for (s, r) in p.segs.iter().zip(&a.segs).filter(|(s, _)| s.bin > 0) {
        let aa = s.amp;
        // the fundamental is inverted
        worst = worst.max((r.h - -(aa + 3.0 * PROOF_B * aa.powi(3) / 4.0)).norm());
        if let Role::Level(_) = s.role {
            // the harmonics are not complex here, only their size is read
            let want = |m: usize| match m {
                2 => PROOF_A * aa * aa / 2.0,
                3 => PROOF_B * aa.powi(3) / 4.0,
                _ => 0.0,
            };
            for (m, v) in ORDERS.zip(&r.harmonics) {
                worst = worst.max((v - want(m)).abs());
            }
        }
    }
    // noise next to the tone: the 2nd and the 3rd harmonic, 2 kHz and 3 kHz
    let tone = &p.segs[p.level_index(NOISE_DBFS)];
    let r = &a.segs[p.level_index(NOISE_DBFS)];
    let aa = tone.amp;
    let (a2, a3) = (PROOF_A * aa * aa / 2.0, PROOF_B * aa.powi(3) / 4.0);
    let w = |f: f64| 10f64.powf(a_weight_db(f) / 10.0);
    let n = r.noise.as_ref().unwrap();
    let want = (a2 * a2 + a3 * a3) / 2.0;
    let want_a = (a2 * a2 * w(2000.0) + a3 * a3 * w(3000.0)) / 2.0;
    let off = |got: f64, want: f64| (got / want - 1.0).abs();
    if off(n.ms, want) > PROOF_NOISE || off(n.ms_a, want_a) > PROOF_NOISE {
        return bad(format!(
            "noise {:.4} dB, A-weighted {:.4} dB from the formula",
            10.0 * (n.ms / want).log10(),
            10.0 * (n.ms_a / want_a).log10()
        ));
    }
    // the third octave that holds the 2nd harmonic; the 3rd is below the rounding of the 32-bit input
    let band = n
        .thirds
        .iter()
        .find(|b| b.1 <= 2000 && 2000 <= b.2)
        .ok_or_else(|| Error::Invalid("the third octave of a harmonic is missing".into()))?;
    if off(band.3, a2 * a2 / 2.0) > PROOF_NOISE {
        return bad(format!("third octave at {:.0} Hz", band.0));
    }
    if worst > PROOF_LIMIT {
        return bad(format!("a line is off by {:.1} dBFS", db(worst)));
    }
    Ok(worst)
}

/// A figure in dBFS of a peak amplitude, `null` when there is nothing.
fn dbfs(a: f64) -> Value {
    if a < 1e-15 {
        Value::Null
    } else {
        json!(db(a))
    }
}

/// Level of a line with the floor under it. `uncertainty_db` is how far the floor can move the level.
fn level(amplitude: f64, floor: f64) -> Value {
    let (a, f) = (db(amplitude), db(floor));
    json!({
        "level_dbfs": dbfs(amplitude),
        "floor_db": db_value(f),
        "at_floor": a == f64::NEG_INFINITY || a < f + LINE_MARGIN_DB,
        "uncertainty_db": 20.0 * (1.0 + floor / amplitude.max(floor)).log10(),
    })
}

/// Noise referred to the input: its mean square divided by the square of the gain, floors too.
fn noise_json(n: &Noise, gain: f64, extra: Value) -> Value {
    // a full-scale sine has the mean square 1/2
    let lv = |ms: f64| 10.0 * (2.0 * ms / (gain * gain)).log10();
    let thirds: Vec<Value> = n
        .thirds
        .iter()
        .map(|&(fc, a, z, ms)| {
            let width = (z - a + 1) as f64;
            let d = lv(ms / width);
            json!({
                "centre_hz": fc, "from_hz": a, "to_hz": z,
                "density_dbfs_per_hz": db_value(d),
                "at_floor": d <= lv(n.floor_bin) + NOISE_MARGIN_DB,
            })
        })
        .collect();
    with(
        json!({
            "level_dbfs": db_value(lv(n.ms)),
            "a_weighted_dbfs": db_value(lv(n.ms_a)),
            "floor_db": db_value(lv(n.floor_ms)),
            "a_weighted_floor_db": db_value(lv(n.floor_ms_a)),
            "at_floor": lv(n.ms) <= lv(n.floor_ms) + NOISE_MARGIN_DB,
            "a_weighted_at_floor": lv(n.ms_a) <= lv(n.floor_ms_a) + NOISE_MARGIN_DB,
            "density_floor_db": db_value(lv(n.floor_bin)),
            "third_octaves": thirds,
        }),
        extra,
    )
}

/// The straight line over log frequency between the points of the target.
pub struct Target {
    points: Vec<(f64, f64)>,
}

impl Target {
    /// Lines `HZ,DB`; `#` starts a comment. At least two points, rising in frequency.
    pub fn parse(text: &str) -> Result<Self> {
        let bad = |n: usize, why: &str| Error::Invalid(format!("target, line {n}: {why}"));
        let mut points: Vec<(f64, f64)> = vec![];
        for (i, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let n = i + 1;
            let (hz, d) = line
                .split_once(',')
                .ok_or_else(|| bad(n, "expected HZ,DB"))?;
            let num = |s: &str| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| bad(n, &format!("{:?} is not a number", s.trim())))
            };
            let (hz, d) = (num(hz)?, num(d)?);
            if hz <= 0.0 {
                return Err(bad(n, "the frequency has to be above 0"));
            }
            if points.last().is_some_and(|l| hz <= l.0) {
                return Err(bad(n, "the frequencies have to rise"));
            }
            points.push((hz, d));
        }
        if points.len() < 2 {
            return Err(Error::Invalid(
                "target: at least two lines HZ,DB are needed".into(),
            ));
        }
        Ok(Target { points })
    }
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::Invalid(format!("target {}: {e}", path.display())))?;
        Self::parse(&text)
    }
    /// `None` outside the points.
    fn at(&self, hz: f64) -> Option<f64> {
        self.points.windows(2).find_map(|w| {
            let ((f0, d0), (f1, d1)) = (w[0], w[1]);
            (f0..=f1)
                .contains(&hz)
                .then(|| d0 + (d1 - d0) * (hz / f0).ln() / (f1 / f0).ln())
        })
    }
}

fn figures(p: &Plan, a: &Analysis, proof: f64, target: Option<&Target>) -> Result<Value> {
    let level_seg = |dbfs: f64| &a.segs[p.level_index(dbfs)];
    let reference = level_seg(REFERENCE_DBFS);
    let in_ref = 10f64.powf(REFERENCE_DBFS / 20.0);
    if reference.h.norm() < 1e-6 * in_ref {
        return Err(Error::Format(
            "the 1 kHz tone is not in the output: it is silent or lower than -120 dB".into(),
        ));
    }
    let gain = reference.h.norm() / in_ref;
    let gain_db = db(gain);
    let at_1k = reference.h;

    // level and linearity
    let rows: Vec<(f64, f64, f64, Value)> = LEVELS
        .iter()
        .enumerate()
        .map(|(i, &l)| {
            let r = &a.segs[i];
            let amp = r.h.norm();
            let input = 10f64.powf(l / 20.0);
            let error = db(amp.max(1e-15) / input) - gain_db;
            let unc = 20.0 * (1.0 + r.floor / amp.max(r.floor)).log10();
            let v = with(
                level(amp, r.floor),
                json!({"input_dbfs": l, "error_db": error}),
            );
            (l, error, unc, v)
        })
        .collect();
    // behind the gain by more than 0.1 dB, whatever the floor can move it by
    let behind = |r: &(f64, f64, f64, Value)| r.1 + r.2 < -BEHIND_DB;
    let from = rows
        .iter()
        .filter(|r| r.0 > REFERENCE_DBFS && behind(r))
        .map(|r| r.0)
        .fold(None, |m: Option<f64>, l| Some(m.map_or(l, |m| m.min(l))));
    let below = rows
        .iter()
        .filter(|r| r.0 < REFERENCE_DBFS && behind(r))
        .map(|r| r.0)
        .fold(None, |m: Option<f64>, l| Some(m.map_or(l, |m| m.max(l))));

    // harmonics
    let harmonics: Vec<Value> = HARMONIC_DBFS
        .iter()
        .map(|&l| {
            let r = level_seg(l);
            let fund = r.h.norm();
            let each: Vec<Value> = ORDERS
                .zip(&r.harmonics)
                .map(|(m, &v)| with(level(v / gain, r.floor / gain), json!({"order": m})))
                .collect();
            let sum = r.harmonics.iter().map(|v| v * v).sum::<f64>().sqrt();
            let floor = r.floor * (r.harmonics.len() as f64).sqrt();
            let strongest = ORDERS
                .zip(&r.harmonics)
                .filter(|(_, v)| db(**v) >= db(r.floor) + LINE_MARGIN_DB)
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(m, _)| m);
            json!({
                "input_dbfs": l,
                "referred_to_input_gain_db": gain_db,
                "orders": each,
                "sum": with(level(sum / gain, floor / gain), json!({"below_tone_db": if fund > 0.0 && sum > 0.0 { json!(db(sum / fund)) } else { Value::Null }})),
                "strongest_above_floor": strongest,
            })
        })
        .collect();

    // noise
    let tone_noise = level_seg(NOISE_DBFS).noise.as_ref().unwrap();
    let silent = a
        .segs
        .iter()
        .zip(&p.segs)
        .find(|(_, s)| s.role == Role::Silence)
        .map(|(r, _)| r)
        .unwrap();
    let sn = silent.noise.as_ref().unwrap();
    let present = !silent.exactly_zero && 10.0 * (sn.ms / sn.floor_ms).log10() > NOISE_MARGIN_DB;
    let statement = if silent.exactly_zero {
        "A silent input gives exactly zero: no dither and no noise are added."
    } else if present {
        "A silent input gives noise: dither or noise is added."
    } else {
        "A silent input gives no more than the rounding of the output file: no dither or noise can be told from it."
    };

    // response relative to 1 kHz
    let points: Vec<(f64, f64, f64, f64)> = a
        .segs
        .iter()
        .zip(&p.segs)
        .filter(|(_, s)| s.role == Role::Response)
        .map(|(r, s)| {
            let amp = r.h.norm();
            let unc = 20.0 * (1.0 + r.floor / amp.max(r.floor)).log10();
            let unc_ref =
                20.0 * (1.0 + reference.floor / reference.h.norm().max(reference.floor)).log10();
            (
                s.bin as f64,
                db(amp.max(1e-15) / reference.h.norm()),
                unc + unc_ref,
                db(r.floor / amp.max(1e-15)),
            )
        })
        .collect();
    let (low, high) = points
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), q| (l.min(q.1), h.max(q.1)));
    let target_json = match target {
        None => Value::Null,
        Some(t) => {
            let dev: Vec<(f64, f64, f64)> = points
                .iter()
                .filter_map(|q| t.at(q.0).map(|w| (q.0, q.1 - w, q.2)))
                .collect();
            let worst = dev
                .iter()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .ok_or_else(|| {
                    Error::Invalid(format!(
                        "the target covers {} to {} Hz, and no measured frequency lies there",
                        t.points[0].0,
                        t.points[t.points.len() - 1].0
                    ))
                })?;
            json!({
                "judged": false,
                "largest_deviation_db": worst.1,
                "at_hz": worst.0,
                "uncertainty_db": worst.2,
                "points_compared": dev.len(),
                "points_outside_target": points.len() - dev.len(),
                "deviations": dev.iter().map(|d| json!([d.0, d.1])).collect::<Vec<_>>(),
            })
        }
    };

    Ok(json!({
        "rate_hz": p.fs,
        "band_hz": [20, p.top_noise],
        "gain": {
            "reference_dbfs": REFERENCE_DBFS,
            "gain_db": gain_db,
            "uncertainty_db": 20.0 * (1.0 + reference.floor / reference.h.norm().max(reference.floor)).log10(),
            "polarity_inverted": at_1k.re < 0.0,
            "phase_deg_at_1_khz": at_1k.arg().to_degrees(),
        },
        "delay": {
            "samples": a.delay,
            "ms": a.delay as f64 * 1000.0 / p.fs as f64,
            "impulse_peak": a.peak / IMPULSE,
            "floor_db": db_value(db(a.peak_floor / a.peak.abs())),
        },
        "levels": rows.iter().map(|r| r.3.clone()).collect::<Vec<_>>(),
        "linearity": {
            "reference_dbfs": REFERENCE_DBFS,
            "limit_db": BEHIND_DB,
            "falls_behind_above_dbfs": from,
            "falls_behind_below_dbfs": below,
        },
        "harmonics": harmonics,
        "noise": {
            "referred_to_input_gain_db": gain_db,
            "band_hz": [20, p.top_noise],
            "next_to_1_khz_at_dbfs": NOISE_DBFS,
            "next_to_tone": noise_json(tone_noise, gain, json!({})),
            "silent_input": noise_json(sn, gain, json!({
                "exactly_zero": silent.exactly_zero,
                "dc_offset": silent.dc,
                "dither_or_noise_present": present,
                "statement": statement,
            })),
        },
        "response": {
            "input_dbfs": REFERENCE_DBFS,
            "reference_hz": 1000,
            "highest_db": high,
            "lowest_db": low,
            "floor_db": db_value(points.iter().map(|q| q.3).fold(f64::MIN, f64::max)),
            "points": points.iter().map(|q| json!({"hz": q.0, "db": q.1, "uncertainty_db": q.2})).collect::<Vec<_>>(),
            "target": target_json,
        },
        "proof": {
            "stage": "delay of 7 samples, inversion, y = x + 0.1 x^2 + 0.1 x^3",
            "largest_error_dbfs": db_value(db(proof)),
            "limit_dbfs": db(PROOF_LIMIT),
        },
    }))
}

/// The figures of one channel `y` of the output, which played the signal `p`.
fn read(
    p: &Plan,
    y: &[f64],
    format: &AudioFormat,
    proof: f64,
    target: Option<&Target>,
    ctl: &dyn Control,
) -> Result<Value> {
    // a stage that keeps the rate keeps the length, give or take a delay
    let (slack, given) = (p.fs / 2, p.total());
    if y.len().abs_diff(given) > slack {
        return Err(Error::Format(format!(
            "the output has {} samples and the input {given}: a stage that keeps the rate keeps the length, to within half a second",
            y.len()
        )));
    }
    let a = analyse(p, y, format, proof, ctl)?;
    let mut r = figures(p, &a, proof, target)?;
    r["samples_too_many"] = json!(y.len() as i64 - given as i64);
    r["output_format"] = format.to_json();
    Ok(r)
}

/// Everything about one rate.
pub fn measure_rate(
    stage: &Convert,
    rate: u32,
    target: Option<&Target>,
    ctl: &dyn Control,
) -> Result<Value> {
    let p = Plan::new(rate)?;
    let mut work = Work::new(None)?;
    let x = p.signal();
    let proof = prove(&p, &x, &mut work, ctl)?;
    let (y, format) = convert_signal(&x, rate, rate, stage, &mut work)?;
    let mut r = read(&p, &y, &format, proof, target, ctl)?;
    // the next file is as long as these
    drop((x, y, work));
    r["filtered"] = filtered::measure(stage, (rate, rate), &[delay_s(&r)], ctl)?.remove(0);
    Ok(r)
}

/// The delay among the figures of a channel, in seconds.
fn delay_s(r: &Value) -> f64 {
    r["delay"]["ms"].as_f64().unwrap_or(0.0) / 1000.0
}

/// The figures that are compared between two channels: label, place in the figures of a rate, and which one is better.
fn compared() -> Vec<(String, String, &'static str)> {
    let mut v = vec![("Gain at 1 kHz".into(), "/gain/gain_db".into(), "")];
    for (i, l) in HARMONIC_DBFS.iter().enumerate() {
        v.push((
            format!("Harmonics at {l:.0} dBFS"),
            format!("/harmonics/{i}/sum/level_dbfs"),
            "lower",
        ));
    }
    for (label, key, better) in [
        (
            "Noise next to a tone",
            "noise/next_to_tone/level_dbfs",
            "lower",
        ),
        (
            "Noise next to a tone, A-weighted",
            "noise/next_to_tone/a_weighted_dbfs",
            "lower",
        ),
        (
            "Noise of a silent input",
            "noise/silent_input/level_dbfs",
            "lower",
        ),
        (
            "Dynamic range, CCIR-RMS",
            "filtered/dynamic_range/ccir_rms_db",
            "higher",
        ),
        (
            "Idle noise, CCIR-RMS",
            "filtered/idle_noise/ccir_rms_dbfs",
            "lower",
        ),
        (
            "Difference-frequency distortion",
            "filtered/difference_frequency/imd_db",
            "lower",
        ),
        (
            "Modulation distortion",
            "filtered/modulation/imd_db",
            "lower",
        ),
        ("Response, lowest", "response/lowest_db", "abs"),
        ("Response, highest", "response/highest_db", "abs"),
    ] {
        v.push((label.into(), format!("/{key}"), better));
    }
    v
}

/// Both channels at one rate: the figures of the left one, those of the right one in `right`, and `channel_comparison`.
fn measure_both(
    stage: &Convert,
    rate: u32,
    target: Option<&Target>,
    ctl: &dyn Control,
) -> Result<Value> {
    let mut plans = [Plan::new(rate)?, Plan::new(rate)?];
    plans[1].shift = LEVELS.len();
    let mut work = Work::new(None)?;
    let x = [plans[0].signal(), plans[1].signal()];
    let mut proof = 0.0f64;
    for (p, x) in plans.iter().zip(&x) {
        proof = proof.max(prove(p, x, &mut work, ctl)?);
    }
    let (y, format) = convert_channels(&x, rate, rate, stage, &mut work)?;
    drop(x);
    let one = |i: usize| {
        read(&plans[i], &y[i], &format, proof, target, ctl).map_err(|e| match e {
            Error::Cancelled => e,
            e => Error::Format(format!("{} channel: {e}", stereo::SIDES[i])),
        })
    };
    let (mut left, mut right) = (one(0)?, one(1)?);
    drop((y, work));
    let delays = [delay_s(&left), delay_s(&right)];
    let mut both = filtered::measure(stage, (rate, rate), &delays, ctl)?;
    right["filtered"] = both.remove(1);
    left["filtered"] = both.remove(0);
    let rows: Vec<Value> = compared()
        .iter()
        .filter_map(|(label, key, better)| {
            let of = |v: &Value| v.pointer(key).and_then(db_of);
            stereo::row(label, key, better, of(&left), of(&right))
        })
        .collect();
    left["channel_comparison"] = json!(rows);
    left["right"] = right;
    Ok(left)
}

/// What the two channels of the output have to do with each other, from a short file of its own.
fn check_channels(stage: &Convert, rate: u32) -> Result<Value> {
    let x = stereo::check_signal(rate);
    let (y, _) = convert_channels(&x, rate, rate, stage, &mut Work::new(None)?)?;
    stereo::check_outputs(&y, rate)
}

/// Adds the crosstalk to a check that found the channels in order.
fn add_crosstalk(check: &mut Value, stage: &Convert, rate: u32, delay: f64) -> Result<()> {
    if check["order"] == "as_given" {
        check["crosstalk"] = match resampler::crosstalk(stage, rate, rate, delay) {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => json!({"tested": false, "why": e.to_string()}),
            Ok(c) => c,
        };
    }
    Ok(())
}

/// Does the stage convert a short file with two channels, and not one with one?
fn stereo_only(stage: &Convert, rate: u32) -> Result<bool> {
    let [x, _] = stereo::check_signal(rate);
    match convert_signal(&x, rate, rate, stage, &mut Work::new(None)?) {
        Ok(_) => Ok(false),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(_) => match check_channels(stage, rate) {
            Err(Error::Cancelled) => Err(Error::Cancelled),
            r => Ok(r.is_ok()),
        },
    }
}

/// One rate with one or two channels, and the check between the channels. The second value is a fault it found.
fn measure_channels(
    stage: &Convert,
    rate: u32,
    target: Option<&Target>,
    channels: u32,
    ctl: &dyn Control,
) -> Result<(Value, Option<String>)> {
    Plan::new(rate)?;
    if channels == 2 {
        let mut check = check_channels(stage, rate)?;
        let fault = stereo::problem(&check);
        if check["order"] != "as_given" {
            return Err(Error::Format(fault.unwrap_or_default()));
        }
        let mut r = measure_both(stage, rate, target, ctl)?;
        add_crosstalk(&mut check, stage, rate, delay_s(&r))?;
        r["channels"] = check;
        return Ok((r, fault));
    }
    let t0 = Instant::now();
    let mut r = match measure_rate(stage, rate, target, ctl) {
        Err(e) if !matches!(e, Error::Cancelled) && failed_soon(t0.elapsed()) => {
            return Err(match stereo_only(stage, rate)? {
                true => Error::StereoOnly(format!(
                    "the stage converts two channels, but not one: measure it with --channels 2. With one channel: {e}"
                )),
                false => e,
            });
        }
        r => r?,
    };
    // a stage for one channel is measured all the same
    let (mut check, fault) = match check_channels(stage, rate) {
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(e) => (json!({"not_checked": e.to_string()}), None),
        Ok(c) => {
            let fault = stereo::problem(&c);
            (c, fault)
        }
    };
    add_crosstalk(&mut check, stage, rate, delay_s(&r))?;
    r["channels"] = check;
    Ok((r, fault))
}

/// The built-in stage that changes nothing.
fn reference(i: &Path, o: &Path, rate: u32, _: &mut Work) -> Result<()> {
    let (x, _) = PcmStream::open(i)?.read_all()?;
    write_wav(o, &x, rate, Subtype::Float64)
}

/// Measures the stage at every rate with one channel; `None` is the built-in one. A rate that cannot be measured is in `errors`.
pub fn run(
    command: Option<&str>,
    rates: &[u32],
    target: Option<&Target>,
    ctl: &dyn Control,
) -> Result<Value> {
    run_channels(command, rates, target, 1, ctl)
}

/// [`run`] with one or two channels. With two, every rate has the figures of the left channel, those of the right one in `right`,
/// and both side by side in `channel_comparison`. `channels` of a rate is the check between the channels, which is made in
/// both cases; a fault it finds is in `errors` as well.
pub fn run_channels(
    command: Option<&str>,
    rates: &[u32],
    target: Option<&Target>,
    channels: u32,
    ctl: &dyn Control,
) -> Result<Value> {
    if !(1..=2).contains(&channels) {
        return Err(Error::Invalid(format!(
            "{channels} channels: one or two can be measured"
        )));
    }
    if let Some(c) = command {
        if let Some(word) = ["{input}", "{output}"].iter().find(|w| !c.contains(**w)) {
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
    let stage: &Convert = if command.is_some() {
        &external
    } else {
        &reference
    };
    let (mut results, mut errors) = (vec![], vec![]);
    for (i, &rate) in rates.iter().enumerate() {
        ctl.progress(i as f64 / rates.len() as f64, &format!("{rate} Hz"));
        match measure_channels(stage, rate, target, channels, ctl) {
            Ok((r, fault)) => {
                results.push(r);
                if let Some(f) = fault {
                    errors.push(
                        json!({"rate_hz": rate, "error": format!("between the channels: {f}"), "measured": true}),
                    );
                }
            }
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => errors.push(json!({"rate_hz": rate, "error": e.to_string()})),
        }
    }
    ctl.progress(1.0, "done");
    Ok(json!({
        "class": "E",
        "stage": command.unwrap_or("reference"),
        "version": env!("CARGO_PKG_VERSION"),
        "channels": channels,
        "rates": results,
        "errors": errors,
    }))
}

/// The check between the channels as one line of text.
fn check_text(c: &Value) -> String {
    if let Some(why) = c["not_checked"].as_str() {
        return format!("not checked with two channels: {why}");
    }
    let mut parts = match stereo::problem(c) {
        Some(p) => vec![format!("FAULT: {p}")],
        None => vec!["in order, with the same gain and delay".to_string()],
    };
    let remarks = c["remarks"].as_array().into_iter().flatten();
    parts.extend(remarks.filter_map(|r| r.as_str().map(String::from)));
    if let Some(why) = c["crosstalk"]["why"].as_str() {
        parts.push(format!("crosstalk not tested: {why}"));
    } else if let Some(x) = resampler::strongest_crosstalk(c) {
        parts.push(format!("strongest crosstalk {x:.0} dB"));
    }
    parts.join("; ")
}

/// The main figures as text, one block for each rate, or for each channel of a rate.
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
    // an upper limit is written with a less-than sign
    let lv = |v: &Value, key: &str| {
        if v[key].is_null() {
            return "no output".to_string();
        }
        let below = match v["at_floor"] == true && v[key] != SILENT {
            true => "<",
            false => "",
        };
        format!("{below}{}", num(&v[key], 1))
    };
    let ordinal = |m: u64| match m {
        2 => "2nd".to_string(),
        3 => "3rd".to_string(),
        m => format!("{m}th"),
    };
    // title, figures, and with the last block of a rate what belongs to both channels
    let mut blocks: Vec<(String, &Value, Option<&Value>)> = vec![];
    for p in r["rates"].as_array().into_iter().flatten() {
        let title = format!("{} Hz", p["rate_hz"]);
        if p["right"].is_object() {
            blocks.push((format!("{title}, {}", stereo::SIDES[0]), p, None));
            blocks.push((
                format!("{title}, {}", stereo::SIDES[1]),
                &p["right"],
                Some(p),
            ));
        } else {
            blocks.push((title, p, Some(p)));
        }
    }
    for (title, p, both) in blocks {
        line(&title, String::new());
        let g = &p["gain"];
        line(
            "gain",
            format!(
                "{} dB at 1 kHz, {} dBFS (+- {:.1e} dB){}, delay {} samples ({} ms)",
                num(&g["gain_db"], 4),
                num(&g["reference_dbfs"], 0),
                g["uncertainty_db"].as_f64().unwrap_or(f64::NAN),
                if g["polarity_inverted"] == true {
                    ", polarity inverted"
                } else {
                    ""
                },
                p["delay"]["samples"],
                num(&p["delay"]["ms"], 3)
            ),
        );
        let worst = p["levels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|l| !l["level_dbfs"].is_null())
            .filter_map(|l| l["error_db"].as_f64())
            .fold(0.0f64, |m, e| if e.abs() > m.abs() { e } else { m });
        let silent_levels = p["levels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|l| l["level_dbfs"].is_null())
            .count();
        let l = &p["linearity"];
        let behind = match (
            l["falls_behind_above_dbfs"].as_f64(),
            l["falls_behind_below_dbfs"].as_f64(),
        ) {
            (None, None) => "nowhere".to_string(),
            (Some(a), None) => format!("from {a:.0} dBFS up"),
            (None, Some(b)) => format!("at {b:.0} dBFS and below"),
            (Some(a), Some(b)) => format!("from {a:.0} dBFS up, and at {b:.0} dBFS and below"),
        };
        line(
            "linearity",
            format!(
                "largest level error {} dB{}; more than 0.1 dB behind {behind}",
                num(&json!(worst), 3),
                if silent_levels > 0 {
                    format!(" (and no output at {silent_levels} levels)")
                } else {
                    String::new()
                }
            ),
        );
        for h in p["harmonics"].as_array().into_iter().flatten() {
            let s = &h["sum"];
            line(
                &format!("harm. {:.0}", h["input_dbfs"].as_f64().unwrap_or(f64::NAN)),
                format!(
                    "2nd..9th together {} dBFS (floor {} dB), strongest: {}",
                    lv(s, "level_dbfs"),
                    num(&s["floor_db"], 1),
                    match h["strongest_above_floor"].as_u64() {
                        Some(m) => ordinal(m),
                        None => "none above the floor".into(),
                    }
                ),
            );
        }
        let n = &p["noise"];
        for (name, key) in [("noise", "next_to_tone"), ("silent input", "silent_input")] {
            let v = &n[key];
            if v["exactly_zero"] == true {
                line(name, "exactly zero".to_string());
                continue;
            }
            line(
                name,
                format!(
                    "{} dBFS, A-weighted {} dBFS (floor {} dB) in 20 Hz to {} Hz",
                    lv(v, "level_dbfs"),
                    lv(
                        &json!({"at_floor": v["a_weighted_at_floor"], "x": v["a_weighted_dbfs"]}),
                        "x"
                    ),
                    num(&v["floor_db"], 1),
                    n["band_hz"][1]
                ),
            );
        }
        line(
            "",
            n["silent_input"]["statement"]
                .as_str()
                .unwrap_or("")
                .to_string(),
        );
        for (name, text) in filtered::lines(&p["filtered"]) {
            line(name, text);
        }
        let resp = &p["response"];
        line(
            "response",
            format!(
                "{} to {} dB relative to 1 kHz, 20 Hz to {} Hz",
                num(&resp["lowest_db"], 3),
                num(&resp["highest_db"], 3),
                resp["points"]
                    .as_array()
                    .and_then(|a| a.last())
                    .map_or(Value::Null, |l| l["hz"].clone())
            ),
        );
        if resp["target"].is_object() {
            let t = &resp["target"];
            line(
                "target",
                format!(
                    "largest deviation {} dB (+- {:.1e}) at {} Hz; not judged",
                    num(&t["largest_deviation_db"], 3),
                    t["uncertainty_db"].as_f64().unwrap_or(f64::NAN),
                    t["at_hz"]
                ),
            );
        }
        let Some(both) = both else { continue };
        if both["channels"].is_object() {
            line("channels", check_text(&both["channels"]));
        }
        if let Some(rows) = both["channel_comparison"].as_array() {
            for l in stereo::rows_table(rows).lines() {
                line("", l.to_string());
            }
        }
    }
    for e in r["errors"].as_array().into_iter().flatten() {
        line(
            if e["measured"] == true {
                "FAULT"
            } else {
                "NOT MEASURED"
            },
            format!("{} Hz: {}", e["rate_hz"], e["error"].as_str().unwrap_or("")),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::NoControl;
    use crate::rng::Pcg64;

    const RATE: u32 = 44_100;

    /// A stage that changes the channels with `fault`; no channel left means that it refuses the file.
    fn stage(
        fault: impl Fn(&mut Vec<Vec<f64>>),
    ) -> impl Fn(&Path, &Path, u32, &mut Work) -> Result<()> {
        move |i, o, rate, _| {
            let (mut x, _) = PcmStream::open(i)?.read_all()?;
            fault(&mut x);
            if x.is_empty() {
                return Err(Error::Invalid("the stage refuses this".into()));
            }
            write_wav(o, &x, rate, Subtype::Float64)
        }
    }

    #[test]
    fn both_channels_are_measured_at_once() {
        let noisy = stage(|x| {
            if let [_, r] = &mut x[..] {
                let mut rng = Pcg64::seed(4);
                r.iter_mut()
                    .for_each(|v| *v += (rng.random() - 0.5) * 2.45e-4);
            }
        });
        let (r, fault) = measure_channels(&noisy, RATE, None, 2, &NoControl).unwrap();
        assert_eq!(fault, None);
        let noise = |v: &Value| db_of(&v["noise"]["silent_input"]["level_dbfs"]).unwrap();
        // the left one is silent while the right one plays 1 kHz at -1 dBFS
        assert!(noise(&r) < -150.0, "{}", noise(&r));
        // uniform noise 2.45e-4 wide: -80 dBFS, and of that the part up to 20 kHz
        assert!(
            (noise(&r["right"]) + 80.4).abs() < 0.3,
            "{}",
            noise(&r["right"])
        );
        let rows = r["channel_comparison"].as_array().unwrap();
        let row = rows
            .iter()
            .find(|r| r["key"] == "/noise/silent_input/level_dbfs")
            .unwrap();
        assert_eq!(row["worse"], "right");
        let text = table(&json!({"rates": [r], "errors": []}));
        assert!(
            text.contains("44100 Hz, left") && text.contains("44100 Hz, right"),
            "{text}"
        );
    }

    #[test]
    fn a_fault_between_the_channels_is_found_with_one_channel_too() {
        let late = stage(|x| {
            if let [_, r] = &mut x[..] {
                r.insert(0, 0.0);
                r.pop();
            }
        });
        let (r, fault) = measure_channels(&late, RATE, None, 1, &NoControl).unwrap();
        assert!(fault.unwrap().contains("later"));
        assert_eq!(r["gain"]["polarity_inverted"], false);
        let swapped = stage(|x| x.reverse());
        let e = measure_channels(&swapped, RATE, None, 2, &NoControl).unwrap_err();
        assert!(e.to_string().contains("swapped"), "{e}");
    }

    /// Both channels 0.3 s late, 0.01 % of the left one in the right one, which also clips at 0.9.
    #[test]
    fn crosstalk_and_the_maximum_level_are_those_of_each_channel() {
        let bad = stage(|x| {
            for c in x.iter_mut() {
                let n = c.len();
                c.splice(0..0, vec![0.0; 13_230]);
                c.truncate(n);
            }
            if let [l, r] = &mut x[..] {
                r.iter_mut()
                    .zip(l)
                    .for_each(|(r, l)| *r = (*r + 1e-4 * *l).clamp(-0.9, 0.9));
            }
        });
        let (r, _) = measure_channels(&bad, RATE, None, 2, &NoControl).unwrap();
        let rows = r["channels"]["crosstalk"]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 12);
        for row in rows {
            let there = db_of(&row["left_to_right_db"]).unwrap();
            assert!((there + 80.0).abs() < 0.05, "{row}");
            assert!(db_of(&row["right_to_left_db"]).unwrap() < -120.0, "{row}");
        }
        // by the Fourier series of a clipped sine, THD+N is -41.4 dB at -0.7 dBFS and -37.6 dB at -0.6 dBFS
        let level = |v: &Value| v["filtered"]["maximum_level"]["input_dbfs"].as_f64();
        assert_eq!((level(&r), level(&r["right"])), (Some(0.0), Some(-0.7)));
        let text = table(&json!({"rates": [r], "errors": []}));
        assert!(text.contains("strongest crosstalk -80 dB"), "{text}");
        assert!(text.contains("-0.7 dBFS in, -0.7 dBFS out"), "{text}");
    }

    #[test]
    fn a_stage_for_one_or_for_two_channels_only() {
        let mono = stage(|x| {
            if x.len() == 2 {
                x.clear()
            }
        });
        let (r, fault) = measure_channels(&mono, RATE, None, 1, &NoControl).unwrap();
        assert_eq!(fault, None);
        assert!(r["channels"]["not_checked"].is_string());
        let pair = stage(|x| {
            if x.len() == 1 {
                x.clear()
            }
        });
        let e = measure_channels(&pair, RATE, None, 1, &NoControl).unwrap_err();
        assert!(e.to_string().contains("--channels 2"), "{e}");
        assert!(measure_channels(&pair, RATE, None, 2, &NoControl).is_ok());
    }
}

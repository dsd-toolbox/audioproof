//! `identical`: do two PCM files (WAV, AIFF or FLAC) hold the same samples?
//!
//! For paths that must not change the audio: codecs, containers, players, streaming. Samples are compared as values, so
//! 16-bit audio in a 24-bit file is the same audio. When the files are not the same from the first sample on, a shift is
//! searched, and what is missing or added at either end is counted.

use crate::control::Control;
use crate::error::{Error, Result};
use crate::flac;
use crate::pcm::PcmStream;
use serde_json::{json, Value};
use std::io::Read;
use std::ops::RangeInclusive;
use std::path::Path;

/// Frames read at a time.
const PIECE: usize = 1 << 16;
/// Frames that have to match before a shift is looked at more closely.
const WINDOW: usize = 1024;
/// Shifts looked at more closely for each place the search starts from: a repeating signal fits at many.
const MOST_SHIFTS: usize = 16;

enum Reader {
    Pcm(PcmStream),
    Flac(flac::Flac, usize),
}

impl Reader {
    fn open(path: &Path) -> Result<Self> {
        let named = |e: Error| Error::Format(format!("{}: {e}", path.display()));
        let mut magic = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(4).read_to_end(&mut magic))
            .map_err(|e| named(e.into()))?;
        if magic == b"fLaC" {
            let f = std::fs::read(path)
                .map_err(Error::from)
                .and_then(|b| flac::read(&b))
                .map_err(named)?;
            Ok(Reader::Flac(f, 0))
        } else {
            PcmStream::open(path).map(Reader::Pcm).map_err(named)
        }
    }

    fn rate(&self) -> u32 {
        match self {
            Reader::Pcm(p) => p.rate,
            Reader::Flac(f, _) => f.rate,
        }
    }

    fn channels(&self) -> usize {
        match self {
            Reader::Pcm(p) => p.channels,
            Reader::Flac(f, _) => f.data.len(),
        }
    }

    /// Appends the next `PIECE` frames to `out`, fewer only at the end of the file, and 0 after it.
    fn read(&mut self, out: &mut [Vec<f64>]) -> Result<usize> {
        let before = out[0].len();
        let n = match self {
            Reader::Pcm(p) => {
                // a WAV file may come in smaller pieces than asked for
                let mut n = 0;
                while n < PIECE {
                    match p.read_frames(PIECE - n, out)? {
                        0 => break,
                        k => n += k,
                    }
                }
                n
            }
            Reader::Flac(f, pos) => {
                let end = (*pos + PIECE).min(f.data[0].len());
                let full = (1i64 << (f.bits - 1)) as f64;
                for (o, d) in out.iter_mut().zip(&f.data) {
                    o.extend(d[*pos..end].iter().map(|&v| v as f64 / full));
                }
                let n = end - *pos;
                *pos = end;
                n
            }
        };
        // a NaN equals nothing, not even itself
        if out
            .iter()
            .any(|c| c[before..].iter().any(|v| !v.is_finite()))
        {
            return Err(Error::Format(
                "a sample is not a finite number: nothing to compare".into(),
            ));
        }
        Ok(n)
    }
}

/// All samples of a WAV, AIFF or FLAC file, one vector for each channel, and the rate. A rate outside `rates` is refused before the
/// samples of a WAV or AIFF file are read.
pub(crate) fn load_with_rate(
    path: &Path,
    rates: RangeInclusive<u32>,
    ctl: &dyn Control,
) -> Result<(Vec<Vec<f64>>, u32)> {
    let r = Reader::open(path)?;
    let rate = r.rate();
    if !rates.contains(&rate) {
        return Err(Error::Invalid(format!(
            "{}: the sample rate is {rate} Hz, and it has to be from {} to {} Hz",
            path.display(),
            rates.start(),
            rates.end()
        )));
    }
    Ok((read_all(r, ctl)?, rate))
}

fn load(path: &Path, ctl: &dyn Control) -> Result<Vec<Vec<f64>>> {
    read_all(Reader::open(path)?, ctl)
}

fn read_all(mut r: Reader, ctl: &dyn Control) -> Result<Vec<Vec<f64>>> {
    let mut out = vec![Vec::new(); r.channels()];
    loop {
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        if r.read(&mut out)? == 0 {
            return Ok(out);
        }
    }
}

/// `Some(frames)` when both files hold the same samples from the first to the last. Memory does not grow with the length
/// of a WAV or AIFF file.
fn same_throughout(mut a: Reader, mut b: Reader, ctl: &dyn Control) -> Result<Option<usize>> {
    let ch = a.channels();
    let (mut x, mut y) = (vec![Vec::new(); ch], vec![Vec::new(); ch]);
    let (mut frames, mut sound) = (0, false);
    loop {
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        x.iter_mut().chain(&mut y).for_each(Vec::clear);
        let n = a.read(&mut x)?;
        // both readers give whole pieces, so equal files stay in step
        if n != b.read(&mut y)? || x != y {
            return Ok(None);
        }
        if n == 0 {
            return if sound {
                Ok(Some(frames))
            } else {
                Err(only_silence())
            };
        }
        sound |= x.iter().flatten().any(|&v| v != 0.0);
        frames += n;
    }
}

fn only_silence() -> Error {
    Error::Invalid("the reference holds no sound: a comparison would prove nothing".into())
}

type Track = [Vec<f64>];

fn silent(t: &Track, i: usize) -> bool {
    t.iter().all(|c| c[i] == 0.0)
}

/// Frames of both files that overlap when frame `i` of `a` is frame `i + shift` of `b`, as a range of `a`.
fn overlap(na: usize, nb: usize, shift: i64) -> std::ops::Range<usize> {
    let from = (-shift).clamp(0, na as i64);
    let to = (nb as i64 - shift).clamp(from, na as i64);
    from as usize..to as usize
}

/// The frames outside the overlap at the start and at the end, and how many of them are not silent.
fn outside(t: &Track, inside: std::ops::Range<usize>) -> [usize; 3] {
    let n = t[0].len();
    let sound = (0..inside.start)
        .chain(inside.end..n)
        .filter(|&i| !silent(t, i))
        .count();
    [inside.start, n - inside.end, sound]
}

/// The range of `b` that lies under the range `r` of `a`.
fn moved(r: &std::ops::Range<usize>, shift: i64) -> std::ops::Range<usize> {
    let at = |i: usize| (i as i64 + shift) as usize;
    if r.is_empty() {
        0..0
    } else {
        at(r.start)..at(r.end)
    }
}

/// Frames that do not fit at this shift: the ones that differ, and sound that the other file does not have.
/// Counting stops at `limit`.
fn misfit(a: &Track, b: &Track, shift: i64, limit: usize) -> usize {
    let r = overlap(a[0].len(), b[0].len(), shift);
    let m = moved(&r, shift);
    let start_b = m.start;
    let n = outside(a, r.clone())[2] + outside(b, m)[2];
    let start = r.start;
    n + r
        .filter(|&i| {
            let j = i - start + start_b;
            a.iter().zip(b).any(|(x, y)| x[i] != y[j])
        })
        .take(limit.saturating_sub(n))
        .count()
}

/// The shift with the fewest frames that do not fit; 0 when no other is better.
fn find_shift(a: &Track, b: &Track, most: usize, ctl: &dyn Control) -> Result<i64> {
    let (na, nb) = (a[0].len(), b[0].len());
    let Some(first) = (0..na).find(|&i| !silent(a, i)) else {
        return Err(only_silence());
    };
    let (mut best, mut fewest) = (0, misfit(a, b, 0, usize::MAX));
    let mut seen = vec![0];
    // one start may lie in a damaged or missing part, so there are four
    for k in 0..4 {
        let from = first + (na - first) * k / 4;
        let Some(p) = (from..na).find(|&i| !silent(a, i)) else {
            break;
        };
        let len = WINDOW.min(na - p);
        let fits = |shift: i64| {
            let q = p as i64 + shift;
            q >= 0
                && q as usize + len <= nb
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| x[p..p + len] == y[q as usize..q as usize + len])
        };
        let shifts = (1..=most as i64)
            .flat_map(|d| [d, -d])
            .filter(|&d| fits(d))
            .take(MOST_SHIFTS);
        for d in shifts {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            if seen.contains(&d) {
                continue;
            }
            seen.push(d);
            let n = misfit(a, b, d, fewest);
            if n < fewest {
                (best, fewest) = (d, n);
            }
        }
    }
    Ok(best)
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// Compare the file `test` with `reference`. A shift of up to `max_shift` seconds either way is searched.
///
/// `result` is `identical` (the same samples, the same length), `shifted` (every sample of the common part is the same, but
/// samples are missing or added at an end) or `different`. `only_silence_moved` says whether everything missing or added is
/// silence. `text` is one sentence for people. A reference without any sound is an error.
pub fn compare(reference: &Path, test: &Path, max_shift: f64, ctl: &dyn Control) -> Result<Value> {
    if !(0.0..=3600.0).contains(&max_shift) {
        return Err(Error::Invalid(format!(
            "the largest shift is {max_shift} s; it has to be 0 to 3600 s"
        )));
    }
    ctl.progress(0.0, "compare");
    let (a, b) = (Reader::open(reference)?, Reader::open(test)?);
    let (rate, ch) = (a.rate(), a.channels());
    let done = |mut v: Value| {
        v["reference"] = json!(reference.display().to_string());
        v["test"] = json!(test.display().to_string());
        v["rate"] = json!(rate);
        v["channels"] = json!(ch);
        ctl.progress(1.0, "compare");
        Ok(v)
    };
    let header = [
        ("sample rate", rate as usize, b.rate() as usize),
        ("number of channels", ch, b.channels()),
    ];
    if let Some((what, x, y)) = header.into_iter().find(|(_, x, y)| x != y) {
        return done(json!({
            "result": "different", "only_silence_moved": false,
            "text": format!("the {what} is {y}, the reference has {x}"),
        }));
    }
    if let Some(n) = same_throughout(a, b, ctl)? {
        return done(json!({
            "result": "identical", "only_silence_moved": false, "shift": 0, "compared": n, "differing": 0,
            "text": format!("all {} are the same", plural(n, "frame")),
        }));
    }

    ctl.progress(0.3, "find the shift");
    let (a, b) = (load(reference, ctl)?, load(test, ctl)?);
    let most = ((max_shift * rate as f64) as usize).min(a[0].len().max(b[0].len()));
    let shift = find_shift(&a, &b, most, ctl)?;
    ctl.progress(0.8, "compare");
    let common = overlap(a[0].len(), b[0].len(), shift);
    let under = moved(&common, shift);
    let [miss_start, miss_end, miss_sound] = outside(&a, common.clone());
    let [add_start, add_end, add_sound] = outside(&b, under.clone());
    let (mut differing, mut largest, mut first) = (0usize, 0f64, None);
    for (i, j) in common.clone().zip(under) {
        let mut same = true;
        for (c, (x, y)) in a.iter().zip(&b).enumerate() {
            if x[i] != y[j] {
                same = false;
                largest = largest.max((x[i] - y[j]).abs());
                first.get_or_insert((c, i, x[i], y[j]));
            }
        }
        differing += !same as usize;
    }

    let mut parts = Vec::new();
    if let Some((c, i, x, y)) = first {
        parts.push(format!(
            "{} of {} differ, first at frame {i}, channel {c}: {y}, the reference has {x}; largest difference {:.1} dB re full scale",
            differing,
            plural(common.len(), "frame"),
            20.0 * largest.log10()
        ));
    } else {
        parts.push(format!(
            "{} are the same",
            plural(common.len(), "common frame")
        ));
    }
    if shift != 0 {
        parts.push(format!(
            "the file is {} {}",
            plural(shift.unsigned_abs() as usize, "frame"),
            if shift > 0 { "late" } else { "early" }
        ));
    }
    for (what, start, end, sound) in [
        ("missing", miss_start, miss_end, miss_sound),
        ("added", add_start, add_end, add_sound),
    ] {
        if start + end > 0 {
            parts.push(format!(
                "{what}: {start} at the start, {end} at the end, {}",
                if sound == 0 {
                    "all silent".into()
                } else {
                    format!("{sound} of them not silent")
                }
            ));
        }
    }
    // without a common frame nothing was found to be the same
    let shifted = differing == 0 && !common.is_empty();
    done(json!({
        "result": if shifted { "shifted" } else { "different" },
        "only_silence_moved": shifted && miss_sound + add_sound == 0,
        "shift": shift, "compared": common.len(), "differing": differing,
        "first_difference": first.map(|(c, i, x, y)| json!({"frame": i, "channel": c, "reference": x, "test": y})),
        "largest_difference": largest,
        "missing": {"start": miss_start, "end": miss_end, "not_silent": miss_sound},
        "added": {"start": add_start, "end": add_end, "not_silent": add_sound},
        "text": parts.join("; "),
    }))
}

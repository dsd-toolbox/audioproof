//! `audio-verify`: is a FLAC decoder bit-exact?
//!
//! The command under test is run on each file and writes a WAV file; its samples are compared as integers with the strict
//! reader in [`crate::flac`]. Three kinds of input: a built-in corpus (and the `.flac` files of a folder), the same files
//! with flipped bits and cut ends, and seeded random damage.
//!
//! * A valid file: the output must match the reference sample for sample.
//! * A damaged file: the command must not crash or hang. When the reference still reads it, the output must match too.
//!   A command that accepts what the reference refuses is counted, not failed: decoders may skip checks.
//!
//! The other direction, a FLAC encoder, is [`crate::verify_encoder`].

use crate::control::Control;
use crate::device::split_command;
use crate::error::{Error, Result};
use crate::flac::{self, Flac, FIXED};
use crate::rng::Pcg64;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub(crate) const MAX_FAILURES: usize = 100;

// ------------------------------------------------------------------------------------------------ the corpus

/// Bits, most significant first.
#[derive(Default)]
struct Writer {
    out: Vec<u8>,
    bit: u32,
}

impl Writer {
    fn put(&mut self, v: i64, n: u32) {
        for k in (0..n).rev() {
            if self.bit == 0 {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= (((v >> k) & 1) as u8) << (7 - self.bit);
            self.bit = (self.bit + 1) % 8;
        }
    }
    fn unary(&mut self, zeros: u32) {
        (0..zeros).for_each(|_| self.put(0, 1));
        self.put(1, 1);
    }
}

/// How the writer codes a subframe.
#[derive(Clone, Copy)]
enum Coding {
    Constant,
    Verbatim,
    Fixed(usize),
    /// Coefficients (newest sample first) and shift.
    Lpc(&'static [i64], u32),
}

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Independent,
    LeftSide,
    SideRight,
    MidSide,
}

fn write_subframe(w: &mut Writer, x: &[i64], bps: u32, coding: Coding, wasted: u32) {
    let x: Vec<i64> = x.iter().map(|v| v >> wasted).collect();
    let bps = bps - wasted;
    let (code, coefs, shift) = match coding {
        Coding::Constant => (0, &[][..], 0),
        Coding::Verbatim => (1, &[][..], 0),
        Coding::Fixed(n) => (8 + n as i64, FIXED[n], 0),
        Coding::Lpc(c, s) => (31 + c.len() as i64, c, s),
    };
    w.put(code, 7);
    w.put((wasted > 0) as i64, 1);
    if wasted > 0 {
        w.unary(wasted - 1);
    }
    match coding {
        Coding::Constant => return w.put(x[0], bps),
        Coding::Verbatim => return x.iter().for_each(|v| w.put(*v, bps)),
        _ => {}
    }
    x[..coefs.len()].iter().for_each(|v| w.put(*v, bps));
    if let Coding::Lpc(..) = coding {
        w.put(11, 4); // 12-bit coefficients
        w.put(shift as i64, 5);
        coefs.iter().for_each(|c| w.put(*c, 12));
    }
    let res: Vec<i64> = (coefs.len()..x.len())
        .map(|i| {
            let p: i64 = coefs
                .iter()
                .enumerate()
                .map(|(j, c)| c * x[i - 1 - j])
                .sum();
            x[i] - (p >> shift)
        })
        .collect();
    // one Rice partition, with the parameter that suits the mean
    let mean = res.iter().map(|r| r.unsigned_abs()).sum::<u64>() / res.len().max(1) as u64;
    let k = mean.checked_ilog2().unwrap_or(0).min(14);
    w.put(0, 6);
    w.put(k as i64, 4);
    for r in res {
        let u = (r << 1) ^ (r >> 63);
        w.unary((u >> k) as u32);
        w.put(u, k);
    }
}

fn write_flac(
    pcm: &[Vec<i64>],
    rate: u32,
    bps: u32,
    coding: Coding,
    layout: Layout,
    wasted: u32,
) -> Vec<u8> {
    const BLOCK: usize = 1024;
    let (channels, total) = (pcm.len(), pcm[0].len());
    let mut out = b"fLaC\x80\0\0\x22".to_vec();
    out.extend([(BLOCK >> 8) as u8, 0, (BLOCK >> 8) as u8, 0]);
    out.extend([0; 6]);
    let v =
        (rate as u64) << 44 | (channels as u64 - 1) << 41 | (bps as u64 - 1) << 36 | total as u64;
    out.extend(v.to_be_bytes());
    let ints: Vec<Vec<i32>> = pcm
        .iter()
        .map(|c| c.iter().map(|x| *x as i32).collect())
        .collect();
    out.extend(flac::md5_of(&ints, bps));
    for (num, a) in (0..total).step_by(BLOCK).enumerate() {
        let ch: Vec<&[i64]> = pcm.iter().map(|c| &c[a..(a + BLOCK).min(total)]).collect();
        let side = |f: fn(i64, i64) -> i64| -> Vec<i64> {
            ch[0].iter().zip(ch[1]).map(|(l, r)| f(*l, *r)).collect()
        };
        let (code, parts): (u8, Vec<(Vec<i64>, u32)>) = match layout {
            Layout::Independent => (
                channels as u8 - 1,
                ch.iter().map(|c| (c.to_vec(), 0)).collect(),
            ),
            Layout::LeftSide => (8, vec![(ch[0].to_vec(), 0), (side(|l, r| l - r), 1)]),
            Layout::SideRight => (9, vec![(side(|l, r| l - r), 1), (ch[1].to_vec(), 0)]),
            Layout::MidSide => (
                10,
                vec![(side(|l, r| (l + r) >> 1), 0), (side(|l, r| l - r), 1)],
            ),
        };
        let size = match bps {
            8 => 1u8,
            12 => 2,
            16 => 4,
            20 => 5,
            _ => 6,
        };
        let mut f = vec![0xFF, 0xF8, 0x70, code << 4 | size << 1, num as u8];
        f.extend((ch[0].len() as u16 - 1).to_be_bytes());
        f.push(flac::crc8(&f));
        let mut w = Writer { out: f, bit: 0 };
        for (x, extra) in &parts {
            let wasted = if *extra == 0 { wasted } else { 0 };
            write_subframe(&mut w, x, bps + extra, coding, wasted);
        }
        let crc = flac::crc16(&w.out);
        out.extend(w.out);
        out.extend(crc.to_be_bytes());
    }
    out
}

pub(crate) fn signal(n: usize, bps: u32, seed: u64) -> Vec<i64> {
    let mut rng = Pcg64::seed(seed);
    (0..n)
        .map(|i| {
            let t = i as f64;
            let x = 0.5 * (t * 0.05).sin() + 0.2 * (t * 0.31).sin() + 0.04 * (rng.random() - 0.5);
            (x * ((1i64 << (bps - 1)) - 1) as f64).round() as i64
        })
        .collect()
}

/// The built-in files: every subframe kind, channel layout and sample size, several frames, unused low bits.
pub fn corpus() -> Vec<(String, Vec<u8>)> {
    use Layout::*;
    let mut out = vec![];
    for bps in [8, 16, 24] {
        let x = signal(3000, bps, bps as u64);
        let stereo = [x.clone(), signal(3000, bps, bps as u64 + 100)];
        for (name, c) in [
            ("verbatim", Coding::Verbatim),
            ("fixed0", Coding::Fixed(0)),
            ("fixed1", Coding::Fixed(1)),
            ("fixed2", Coding::Fixed(2)),
            ("fixed3", Coding::Fixed(3)),
            ("fixed4", Coding::Fixed(4)),
            ("lpc2", Coding::Lpc(&[1800, -800], 10)),
        ] {
            let mono = write_flac(&stereo[..1], 44100, bps, c, Independent, 0);
            out.push((format!("mono-{bps}bit-{name}"), mono));
            let both = write_flac(&stereo, 48000, bps, c, Independent, 0);
            out.push((format!("stereo-{bps}bit-{name}"), both));
        }
        for (name, l) in [
            ("left-side", LeftSide),
            ("side-right", SideRight),
            ("mid-side", MidSide),
        ] {
            let f = write_flac(&stereo, 44100, bps, Coding::Fixed(2), l, 0);
            out.push((format!("stereo-{bps}bit-{name}"), f));
        }
        let f = write_flac(
            &[vec![20; 2500]],
            44100,
            bps,
            Coding::Constant,
            Independent,
            0,
        );
        out.push((format!("mono-{bps}bit-constant"), f));
        let low: Vec<Vec<i64>> = stereo
            .iter()
            .map(|c| c.iter().map(|v| (v >> 3) << 3).collect())
            .collect();
        let f = write_flac(&low, 44100, bps, Coding::Fixed(1), Independent, 3);
        out.push((format!("stereo-{bps}bit-wasted"), f));
    }
    let six: Vec<Vec<i64>> = (0..6).map(|i| signal(2000, 16, 7 + i)).collect();
    let f = write_flac(&six, 48000, 16, Coding::Fixed(2), Independent, 0);
    out.push(("six-channels-16bit".into(), f));
    for bps in [12, 20] {
        let x = [signal(3000, bps, bps as u64)];
        let f = write_flac(&x, 44100, bps, Coding::Fixed(2), Independent, 0);
        out.push((format!("mono-{bps}bit-fixed2"), f));
    }
    let f = write_flac(
        &[signal(5, 16, 3)],
        8000,
        16,
        Coding::Verbatim,
        Independent,
        0,
    );
    out.push(("short-one-frame".into(), f));
    out
}

// ------------------------------------------------------------------------------------------------ the damage

/// Single flipped bits spread over the file, and cut ends.
pub(crate) fn corruptions(b: &[u8], per_file: usize) -> Vec<(String, Vec<u8>)> {
    let (n, mut out) = (b.len(), vec![]);
    if let Some(step) = (n * 8).checked_div(per_file) {
        for bit in (0..n * 8).step_by(step.max(1)) {
            let mut c = b.to_vec();
            c[bit >> 3] ^= 1 << (bit & 7);
            out.push((format!("bitflip@{bit}"), c));
        }
    }
    for cut in [n / 4, n / 2, n * 3 / 4, n * 99 / 100, 8.min(n), 0] {
        out.push((format!("truncate@{cut}"), b[..cut].to_vec()));
    }
    out
}

/// Overwritten, removed or inserted bytes at random places.
pub(crate) fn random_damage(b: &[u8], rng: &mut Pcg64) -> Vec<u8> {
    let mut below = |n: usize| ((rng.random() * n as f64) as usize).min(n.saturating_sub(1));
    let mut c = b.to_vec();
    if c.is_empty() {
        return c;
    }
    match below(3) {
        0 => {
            for _ in 0..1 + below(8) {
                let at = below(c.len());
                c[at] = below(256) as u8;
            }
        }
        1 => {
            let at = below(c.len());
            let end = (at + 1 + below(64)).min(c.len());
            c.drain(at..end);
        }
        _ => {
            let at = below(c.len());
            let new: Vec<u8> = (0..1 + below(64)).map(|_| below(256) as u8).collect();
            c.splice(at..at, new);
        }
    }
    c
}

// ------------------------------------------------------------------------------------------------ the check

/// Settings of [`run`].
pub struct VerifyOptions {
    /// The decoder, with `{input}` and `{output}`; run without a shell.
    pub command: String,
    pub out: PathBuf,
    /// A folder with more `.flac` files, which have to be valid.
    pub corpus: Option<PathBuf>,
    pub fuzz: usize,
    pub seed: u64,
    pub corrupt_per_file: usize,
    /// Longest time for one file.
    pub timeout: Duration,
}

/// Integer samples of a PCM WAV file of 8, 16, 24 or 32 bits.
pub fn read_wav_ints(path: &Path) -> Result<Vec<Vec<i64>>> {
    wav_ints(&std::fs::read(path)?)
}

/// A PCM WAV file with integer samples.
pub(crate) struct WavInts {
    pub rate: u32,
    /// Bits of a sample in the file: 8, 16, 24 or 32.
    pub width: u32,
    /// Bits that count, at the top of the others.
    pub bits: u32,
    /// `data[channel][sample]`, `width` bits each.
    pub data: Vec<Vec<i64>>,
}

/// [`read_wav_ints`] of the bytes of a file.
pub fn wav_ints(b: &[u8]) -> Result<Vec<Vec<i64>>> {
    parse_wav(b).map(|w| w.data)
}

pub(crate) fn parse_wav(b: &[u8]) -> Result<WavInts> {
    let bad = |t: &str| Err(Error::Format(format!("the output {t}")));
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return bad("is not a WAV file");
    }
    let u16_at = |s: &[u8], i: usize| u16::from_le_bytes([s[i], s[i + 1]]);
    let (mut p, mut fmt, mut data) = (12, None, None);
    while let Some(h) = b.get(p..p + 8) {
        let size = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
        let body = &b[p + 8..(p + 8).saturating_add(size).min(b.len())];
        match &h[..4] {
            b"fmt " if body.len() >= 16 => {
                let bits = u16_at(body, 14) as usize;
                let (tag, valid) = if u16_at(body, 0) == 0xFFFE && body.len() >= 26 {
                    (u16_at(body, 24), u16_at(body, 18) as usize)
                } else {
                    (u16_at(body, 0), bits)
                };
                let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                fmt = Some((tag, u16_at(body, 2) as usize, bits, valid, rate));
            }
            b"data" => data = Some(body),
            _ => {}
        }
        p = p.saturating_add(8 + size + (size & 1));
    }
    let (Some((tag, ch, bits, valid, rate)), Some(d)) = (fmt, data) else {
        return bad("has no fmt or data chunk");
    };
    if tag != 1 || ch == 0 || ![8, 16, 24, 32].contains(&bits) {
        return bad(&format!(
            "is not integer PCM of 8 to 32 bits (format {tag}, {bits} bits, {ch} channels)"
        ));
    }
    let w = bits / 8;
    let mut out = vec![Vec::with_capacity(d.len() / (w * ch)); ch];
    for f in d.chunks_exact(w * ch) {
        for (c, s) in f.chunks_exact(w).enumerate() {
            let mut v = [0u8; 8];
            v[8 - w..].copy_from_slice(s);
            let v = i64::from_le_bytes(v);
            out[c].push(if w == 1 {
                s[0] as i64 - 128
            } else {
                v >> (64 - bits)
            });
        }
    }
    let valid = if (1..=bits).contains(&valid) {
        valid
    } else {
        bits
    };
    Ok(WavInts {
        rate,
        width: bits as u32,
        bits: valid as u32,
        data: out,
    })
}

/// Zero bits below a sample in a WAV file: 12 and 20-bit samples sit at the top of their bytes.
pub(crate) fn padding(bits: u32) -> u32 {
    bits.div_ceil(8) * 8 - bits
}

/// Decode a FLAC file with the reference reader into a WAV file of the same sample size (whole bytes).
pub fn decode_to_wav(input: &Path, output: &Path) -> Result<()> {
    let f = flac::read(&std::fs::read(input)?)?;
    let w = f.bits.div_ceil(8) as usize;
    let up = padding(f.bits);
    let (ch, n) = (f.data.len(), f.data[0].len());
    let Ok(size) = u32::try_from(n * ch * w + 36) else {
        return Err(Error::Invalid(
            "the output is too long for a WAV file".into(),
        ));
    };
    let mut b = b"RIFF".to_vec();
    b.extend(size.to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    b.extend((ch as u16).to_le_bytes());
    b.extend(f.rate.to_le_bytes());
    b.extend((f.rate * (ch * w) as u32).to_le_bytes());
    b.extend(((ch * w) as u16).to_le_bytes());
    b.extend((w as u16 * 8).to_le_bytes());
    b.extend(b"data");
    b.extend((size - 36).to_le_bytes());
    for i in 0..n {
        for c in &f.data {
            let v = (c[i] << up) + if w == 1 { 128 } else { 0 };
            b.extend(&v.to_le_bytes()[..w]);
        }
    }
    std::fs::write(output, b)?;
    Ok(())
}

fn first_difference(want: &Flac, got: &[Vec<i64>]) -> Option<String> {
    difference("reference", &want.data, padding(want.bits), got, 0)
}

/// The first sample of `got` that is not the one of `want`, called `whose` in the text. The samples count shifted up by `up` and
/// `got_up` bits.
pub(crate) fn difference<A: Copy + Into<i64>, B: Copy + Into<i64>>(
    whose: &str,
    want: &[Vec<A>],
    up: u32,
    got: &[Vec<B>],
    got_up: u32,
) -> Option<String> {
    let differ = |g: usize, what: &str, w: usize| Some(format!("{g} {what}, the {whose} has {w}"));
    if want.len() != got.len() {
        return differ(got.len(), "channels", want.len());
    }
    if want[0].len() != got[0].len() {
        return differ(got[0].len(), "samples per channel", want[0].len());
    }
    let (mut first, mut n) = (None, 0usize);
    for (c, (w, g)) in want.iter().zip(got).enumerate() {
        for (i, (a, b)) in w.iter().zip(g).enumerate() {
            let (a, b) = ((*a).into() << up, (*b).into() << got_up);
            if a != b {
                n += 1;
                first.get_or_insert((c, i, b, a));
            }
        }
    }
    first.map(|(c, i, b, a)| {
        format!("first difference at channel {c}, sample {i}: got {b}, {whose} {a} ({n} samples differ)")
    })
}

/// Why an exit status means a crash: a signal, or a Windows error status such as 0xC0000005.
fn crash_reason(st: ExitStatus) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = st.signal() {
            return Some(format!("ended by signal {s}"));
        }
    }
    let code = st.code()? as u32;
    (cfg!(windows) && code >= 0xC000_0000)
        .then(|| format!("ended by Windows error status 0x{code:08X}"))
}

/// The words of a command line, which has to name `{input}` and `{output}`.
pub(crate) fn command_words(command: &str) -> Result<Vec<String>> {
    let words = split_command(command)?;
    for need in ["{input}", "{output}"] {
        if !words.iter().any(|w| w.contains(need)) {
            return Err(Error::Invalid(format!("the command has no {need}")));
        }
    }
    Ok(words)
}

/// How a command ended.
pub(crate) enum End {
    /// With status 0, after this time.
    Done(Duration),
    Refused(String),
    Crash(String),
}

/// Run a command on `input`, without a shell. An output of an earlier run is removed first.
pub(crate) fn run_command(
    words: &[String],
    input: &Path,
    output: &Path,
    timeout: Duration,
    ctl: &dyn Control,
) -> Result<End> {
    if output.exists() {
        std::fs::remove_file(output)?;
    }
    let words: Vec<String> = words
        .iter()
        .map(|w| {
            w.replace("{input}", &input.to_string_lossy())
                .replace("{output}", &output.to_string_lossy())
        })
        .collect();
    let t0 = Instant::now();
    let mut child = Command::new(&words[0])
        .args(&words[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Invalid(format!("cannot run {:?}: {e}", words[0])))?;
    let st = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        let late = t0.elapsed() > timeout;
        if late || ctl.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            if !late {
                return Err(Error::Cancelled);
            }
            let s = timeout.as_secs_f64();
            return Ok(End::Crash(format!("no result within {s} s")));
        }
        std::thread::sleep(Duration::from_micros(500));
    };
    let time = t0.elapsed();
    Ok(match crash_reason(st) {
        Some(r) => End::Crash(r),
        None if st.success() => End::Done(time),
        None => End::Refused(st.to_string()),
    })
}

/// A name for a kept file, from that of the case.
pub(crate) fn safe_name(case: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || c == '-';
    case.chars()
        .take(60)
        .map(|c| if safe(c) { c } else { '_' })
        .collect()
}

/// The files of a folder with this ending, sorted. None at all is an error.
pub(crate) fn files_of(folder: &Path, ending: &str) -> Result<Vec<(String, PathBuf)>> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ending))
        })
        .collect();
    found.sort();
    if found.is_empty() {
        let t = format!("{} holds no .{ending} file", folder.display());
        return Err(Error::Invalid(t));
    }
    let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
    Ok(found.into_iter().map(|p| (name(&p), p)).collect())
}

enum Outcome {
    Output(Vec<Vec<i64>>),
    Refused(String),
    Crash(String),
}

struct Check<'a> {
    opts: &'a VerifyOptions,
    words: Vec<String>,
    dir: tempfile::TempDir,
    ctl: &'a dyn Control,
    cases: usize,
    passed: usize,
    accepted: usize,
    refused: usize,
    failed: usize,
    failures: Vec<Value>,
}

impl Check<'_> {
    fn decode(&self, buf: &[u8]) -> Result<Outcome> {
        let (i, o) = (
            self.dir.path().join("in.flac"),
            self.dir.path().join("out.wav"),
        );
        std::fs::write(&i, buf)?;
        let (time, ctl) = (self.opts.timeout, self.ctl);
        Ok(match run_command(&self.words, &i, &o, time, ctl)? {
            End::Crash(why) => Outcome::Crash(why),
            End::Refused(why) => Outcome::Refused(why),
            End::Done(_) => match read_wav_ints(&o) {
                Ok(v) => Outcome::Output(v),
                Err(e) => Outcome::Refused(e.to_string()),
            },
        })
    }

    fn fail(&mut self, case: &str, kind: &str, detail: String, buf: &[u8]) -> Result<()> {
        self.failed += 1;
        if self.failures.len() < MAX_FAILURES {
            let d = self.opts.out.join("failures");
            std::fs::create_dir_all(&d)?;
            let file = format!("{:03}-{}.flac", self.failures.len() + 1, safe_name(case));
            std::fs::write(d.join(&file), buf)?;
            self.failures
                .push(json!({"case": case, "kind": kind, "detail": detail, "file": format!("failures/{file}")}));
        }
        Ok(())
    }

    fn case(&mut self, name: &str, buf: &[u8], damaged: bool) -> Result<()> {
        self.cases += 1;
        let want = flac::read(buf);
        let got = self.decode(buf)?;
        match (want, got) {
            (_, Outcome::Crash(why)) => return self.fail(name, "crash", why, buf),
            (Err(e), _) if !damaged => {
                let t = format!("the reference cannot read a file that should be valid: {e}");
                return self.fail(name, "reference-error", t, buf);
            }
            (Err(_), Outcome::Output(_)) => self.accepted += 1,
            (Err(_), Outcome::Refused(_)) => self.refused += 1,
            (Ok(_), Outcome::Refused(why)) => {
                let t = format!("no output for a file the reference reads ({why})");
                return self.fail(name, "rejected-valid", t, buf);
            }
            (Ok(w), Outcome::Output(g)) => {
                if let Some(d) = first_difference(&w, &g) {
                    return self.fail(name, "mismatch", d, buf);
                }
            }
        }
        self.passed += 1;
        Ok(())
    }
}

/// Run the check and write `report.json` and the failing files into the output folder. `result` is `pass` or `fail`.
pub fn run(opts: &VerifyOptions, ctl: &dyn Control) -> Result<Value> {
    let words = command_words(&opts.command)?;
    let mut files = corpus();
    if let Some(d) = &opts.corpus {
        for (name, p) in files_of(d, "flac")? {
            files.push((name, std::fs::read(p)?));
        }
    }
    std::fs::create_dir_all(&opts.out)?;
    let mut c = Check {
        opts,
        words,
        dir: tempfile::Builder::new().prefix("audio-verify-").tempdir()?,
        ctl,
        cases: 0,
        passed: 0,
        accepted: 0,
        refused: 0,
        failed: 0,
        failures: vec![],
    };
    let small: Vec<usize> = (0..files.len())
        .filter(|&i| files[i].1.len() < 20_000)
        .collect();
    for (i, (name, buf)) in files.iter().enumerate() {
        ctl.progress(0.2 * i as f64 / files.len() as f64, name);
        c.case(name, buf, false)?;
    }
    let none_valid = c.passed == 0;
    for (k, &i) in small.iter().enumerate() {
        let (name, buf) = &files[i];
        ctl.progress(0.2 + 0.6 * k as f64 / small.len() as f64, name);
        for (what, bad) in corruptions(buf, opts.corrupt_per_file) {
            c.case(&format!("{name}:{what}"), &bad, true)?;
        }
    }
    let mut rng = Pcg64::seed(opts.seed);
    for k in 0..opts.fuzz {
        ctl.progress(0.8 + 0.2 * k as f64 / opts.fuzz as f64, "random damage");
        let i = small[((rng.random() * small.len() as f64) as usize).min(small.len() - 1)];
        let bad = random_damage(&files[i].1, &mut rng);
        c.case(
            &format!("fuzz-{k} (seed {}) of {}", opts.seed, files[i].0),
            &bad,
            true,
        )?;
    }
    let res = json!({
        "tool": "audio-verify", "version": env!("CARGO_PKG_VERSION"), "codec": "flac", "mode": "bit-exact",
        "command": opts.command, "result": if c.failed == 0 { "pass" } else { "fail" },
        "cases": c.cases, "passed": c.passed, "failed": c.failed,
        "damaged_accepted_by_command_only": c.accepted, "damaged_rejected_by_both": c.refused,
        "every_valid_file_failed": none_valid, "failures": c.failures,
    });
    std::fs::write(
        opts.out.join("report.json"),
        serde_json::to_string_pretty(&res).unwrap() + "\n",
    )?;
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_reads_every_file_of_the_corpus() {
        let files = corpus();
        assert!(files.len() > 40);
        for (name, b) in files {
            let f = flac::read(&b).unwrap_or_else(|e| panic!("{name}: {e}")); // CRC and MD5 are checked in it
            assert!(!f.data[0].is_empty(), "{name}");
        }
        // the samples are the ones that went in
        let x = signal(3000, 24, 24);
        let y = [x.clone(), signal(3000, 24, 124)];
        for l in [
            Layout::Independent,
            Layout::LeftSide,
            Layout::SideRight,
            Layout::MidSide,
        ] {
            let f = flac::read(&write_flac(&y, 96000, 24, Coding::Fixed(3), l, 0)).unwrap();
            assert_eq!((f.rate, f.bits), (96000, 24));
            for (a, b) in y.iter().zip(&f.data) {
                assert!(a
                    .iter()
                    .eq(b.iter().map(|v| *v as i64).collect::<Vec<_>>().iter()));
            }
        }
    }

    #[test]
    fn a_sample_beyond_the_stated_size_is_refused() {
        // the prediction carries the last sample past the 8 bits the stream states
        let ok = vec![vec![100i64, 110, 120, 127]];
        let beyond = vec![vec![100i64, 110, 120, 128]];
        let file = |x: &[Vec<i64>]| {
            let mut b = write_flac(x, 44_100, 8, Coding::Fixed(1), Layout::Independent, 0);
            b[26..42].fill(0); // without the MD5, so that only the size is judged
            b
        };
        assert!(flac::read(&file(&ok)).is_ok());
        let e = flac::read(&file(&beyond)).err().unwrap().to_string();
        assert!(e.contains("outside the range"), "{e}");
    }

    #[test]
    fn damage_never_panics_and_a_flipped_bit_is_found() {
        let mut rng = Pcg64::seed(9);
        for (name, b) in corpus() {
            for (what, d) in corruptions(&b, 200) {
                // block sizes, frame sizes and the sample rate in STREAMINFO are covered by no checksum
                let ok = flac::read(&d).is_ok();
                if let Some(bit) = what.strip_prefix("bitflip@") {
                    let bit: usize = bit.parse().unwrap();
                    assert!(!ok || bit < 21 * 8, "{name}: {what} was not noticed");
                } else {
                    assert!(!ok, "{name}: {what} was not noticed");
                }
            }
            for _ in 0..200 {
                let _ = flac::read(&random_damage(&b, &mut rng));
            }
        }
    }

    #[test]
    fn wav_integers_of_every_size() {
        let d = tempfile::tempdir().unwrap();
        for bits in [8usize, 16, 24, 32] {
            let top = (1i64 << (bits - 1)) - 1;
            let want = [0, 1, -1, top, -top - 1];
            let mut b = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
            b.extend([0; 10]);
            b.extend((bits as u16).to_le_bytes());
            b.extend(b"data");
            b.extend((5 * bits as u32 / 8).to_le_bytes());
            for v in want {
                let v = if bits == 8 { v + 128 } else { v };
                b.extend(&v.to_le_bytes()[..bits / 8]);
            }
            let p = d.path().join("a.wav");
            std::fs::write(&p, b).unwrap();
            assert_eq!(read_wav_ints(&p).unwrap(), [want.to_vec()], "{bits} bits");
        }
    }

    /// A WAV file with these format fields; `extra` goes behind the first 16 bytes of the fmt chunk.
    fn wav(tag: u16, channels: u16, bits: u16, extra: &[u8], data: &[u8]) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend((16 + extra.len() as u32).to_le_bytes());
        b.extend(tag.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend([0; 10]);
        b.extend(bits.to_le_bytes());
        b.extend(extra);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn output_that_is_no_integer_wav_is_refused() {
        let data = [1u8, 0, 2, 0, 3, 0, 4, 0];
        let ok = wav(1, 2, 16, &[], &data);
        assert_eq!(wav_ints(&ok).unwrap(), [[1, 3], [2, 4]]);
        // the long form of the header names the format in its last field
        let long = |tag: u8| {
            let mut extra = [0u8; 24];
            extra[8] = tag;
            wav(0xFFFE, 2, 16, &extra, &data)
        };
        assert_eq!(wav_ints(&long(1)).unwrap(), [[1, 3], [2, 4]]);
        // a chunk of odd length has a byte of padding behind it
        let mut odd = ok[..12].to_vec();
        odd.extend(b"note\x03\0\0\0abc\0");
        odd.extend(&ok[12..]);
        assert_eq!(wav_ints(&odd).unwrap(), [[1, 3], [2, 4]]);

        for (what, b) in [
            ("float", wav(3, 1, 32, &[], &data)),
            ("float, long header", long(3)),
            ("no channel", wav(1, 0, 16, &[], &data)),
            ("12 bits", wav(1, 1, 12, &[], &data)),
            ("64 bits", wav(1, 1, 64, &[], &data)),
            ("no data chunk", ok[..36].to_vec()),
            ("not WAV", b"fLaC and some more text".to_vec()),
            ("empty", vec![]),
        ] {
            assert!(wav_ints(&b).is_err(), "{what}");
        }
    }

    #[test]
    fn missing_samples_and_channels_are_differences() {
        let x = [signal(2000, 16, 1), signal(2000, 16, 2)];
        let layout = Layout::Independent;
        let want = flac::read(&write_flac(&x, 44_100, 16, Coding::Fixed(2), layout, 0)).unwrap();
        let text = |got: &[Vec<i64>]| first_difference(&want, got).unwrap_or_default();
        assert_eq!(text(&x), "");
        assert_eq!(text(&x[..1]), "1 channels, the reference has 2");
        let short = x.clone().map(|c| c[..1999].to_vec());
        let t = "1999 samples per channel, the reference has 2000";
        assert_eq!(text(&short), t);
        assert_eq!(
            text(&[vec![], vec![]]),
            "0 samples per channel, the reference has 2000"
        );
        // the last sample of the last channel counts like the first
        let mut last = x.clone();
        last[1][1999] += 1;
        let t = text(&last);
        assert!(t.contains("channel 1, sample 1999: got"), "{t}");
        assert!(t.ends_with("(1 samples differ)"), "{t}");
        // exchanged channels
        let [l, r] = x;
        assert!(text(&[r, l]).contains("channel 0, sample 0"));
    }

    #[test]
    fn a_12_bit_sample_belongs_at_the_top_of_its_two_bytes() {
        let x = [signal(500, 12, 5)];
        let layout = Layout::Independent;
        let want = flac::read(&write_flac(&x, 44_100, 12, Coding::Verbatim, layout, 0)).unwrap();
        let up = x.clone().map(|c| c.iter().map(|v| v << 4).collect());
        assert!(first_difference(&want, &up).is_none());
        assert!(first_difference(&want, &x).is_some());
    }

    #[test]
    fn decoded_files_keep_samples_rate_and_channels() {
        let d = tempfile::tempdir().unwrap();
        let (i, o) = (d.path().join("a.flac"), d.path().join("a.wav"));
        for (name, b) in corpus() {
            std::fs::write(&i, &b).unwrap();
            decode_to_wav(&i, &o).unwrap();
            let want = flac::read(&b).unwrap();
            let got = read_wav_ints(&o).unwrap();
            assert_eq!(first_difference(&want, &got), None, "{name}");
            let f = crate::outformat::wav_format(&o).unwrap();
            assert_eq!(
                (f.rate, f.channels as usize, f.bits as u32),
                (want.rate, want.data.len(), want.bits.div_ceil(8) * 8),
                "{name}"
            );
        }
        // nothing is written for a damaged file
        let b = std::fs::read(&i).unwrap();
        std::fs::write(&i, &b[..b.len() - 1]).unwrap();
        std::fs::remove_file(&o).unwrap();
        assert!(decode_to_wav(&i, &o).is_err());
        assert!(!o.exists());
    }
}

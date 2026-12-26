//! `audio-verify --encoder`: is what a FLAC encoder writes really lossless?
//!
//! The command under test gets WAV files that are hard for encoders. Each file it writes is read by two independent readers: the
//! strict one in [`crate::flac`], and the official `flac` program where it is installed.
//!
//! * The samples, the MD5 and the header have to be right, and so have seek points and tags where the encoder writes them.
//! * An encoder may refuse a form of input with an error. That is counted, not failed.
//! * Input that FLAC cannot hold has to be refused.
//! * Damaged input must not crash the encoder or make it hang.
//!
//! The streamable subset, and size and time beside the official program, are told and not judged.

use crate::control::Control;
use crate::device::split_command;
use crate::error::{Error, Result};
use crate::flac::{self, Stream};
use crate::rng::Pcg64;
use crate::verify::{
    command_words, corruptions, difference, files_of, padding, parse_wav, random_damage,
    run_command, safe_name, signal, End, WavInts, MAX_FAILURES,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// Runs of each program for one time; the shortest counts.
const TIMED_RUNS: usize = 3;
/// The tags in the test files: the name in a WAV file, the name in FLAC, and the text.
const TAGS: [(&str, &str, &str); 2] =
    [("INAM", "TITLE", "Test tone"), ("IART", "ARTIST", "Nobody")];

// ------------------------------------------------------------------------------------------------ the input

/// A WAV file for the encoder.
pub struct Input {
    pub name: String,
    pub wav: Vec<u8>,
    /// What FLAC cannot hold in this file: the encoder has to refuse it.
    pub impossible: Option<&'static str>,
}

/// The parts of a WAV file that differ between the test files.
#[derive(Clone, Copy, Default)]
struct Form<'a> {
    /// The long form of the header (WAVEFORMATEXTENSIBLE) although the short one would do.
    long: bool,
    before: &'a [u8],
    behind: &'a [u8],
}

fn form<'a>(long: bool, before: &'a [u8], behind: &'a [u8]) -> Form<'a> {
    Form {
        long,
        before,
        behind,
    }
}

fn wav_file(rate: u32, bits: u32, data: &[Vec<i64>], form: Form) -> Vec<u8> {
    let (ch, n) = (data.len(), data.first().map_or(0, Vec::len));
    let (up, width) = (padding(bits), bits.div_ceil(8) as usize);
    let block = ch * width;
    let long = form.long || ch > 2 || up > 0;
    let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    b.extend(if long { 40u32 } else { 16 }.to_le_bytes());
    b.extend(if long { 0xFFFEu16 } else { 1 }.to_le_bytes());
    b.extend((ch as u16).to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * block as u32).to_le_bytes());
    b.extend((block as u16).to_le_bytes());
    b.extend((width as u16 * 8).to_le_bytes());
    if long {
        // the speakers that FLAC gives to this number of channels
        let mask = flac::MASKS.get(ch - 1).map_or(0, |m| m[0]);
        b.extend(22u16.to_le_bytes());
        b.extend((bits as u16).to_le_bytes());
        b.extend(mask.to_le_bytes());
        b.extend([
            1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71,
        ]);
    }
    b.extend(form.before);
    b.extend(b"data");
    b.extend(((n * block) as u32).to_le_bytes());
    for i in 0..n {
        for c in data {
            let v = (c[i] << up) + if width == 1 { 128 } else { 0 };
            b.extend(&v.to_le_bytes()[..width]);
        }
    }
    if n * block % 2 == 1 {
        b.push(0);
    }
    b.extend(form.behind);
    let size = b.len() as u32 - 8;
    b[4..8].copy_from_slice(&size.to_le_bytes());
    b
}

/// A chunk of a WAV file, with the byte behind it that makes its length even.
fn chunk(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut b = name.to_vec();
    b.extend((content.len() as u32).to_le_bytes());
    b.extend(content);
    b.resize(b.len().next_multiple_of(2), 0);
    b
}

/// [`TAGS`] as a WAV file holds them.
fn info_chunk() -> Vec<u8> {
    let mut c = b"INFO".to_vec();
    for (name, _, text) in TAGS {
        let name: &[u8; 4] = name.as_bytes().try_into().unwrap();
        c.extend(chunk(name, format!("{text}\0").as_bytes()));
    }
    chunk(b"LIST", &c)
}

/// The built-in files.
pub fn inputs() -> Vec<Input> {
    let mut out: Vec<Input> = vec![];
    let mut add = |name: String, wav: Vec<u8>, impossible: Option<&'static str>| {
        out.push(Input {
            name,
            wav,
            impossible,
        })
    };
    let plain = Form::default();
    // no usual block size divides it: the last block is a short one
    const N: usize = 10_007;
    for bits in [8u32, 12, 16, 20, 24, 32] {
        let top = (1i64 << (bits - 1)) - 1;
        let low = -top - 1;
        let mut rng = Pcg64::seed(bits as u64);
        let mut random = |n: usize| -> Vec<i64> {
            let range = (1i64 << bits) as f64;
            (0..n)
                .map(|_| (rng.random() * range) as i64 + low)
                .collect()
        };
        let noise = random(N);
        let tone = signal(N, bits, bits as u64);
        let square: Vec<i64> = (0..N).map(|i| if i % 2 == 0 { top } else { low }).collect();
        let mut last = vec![0; N];
        last[N - 1] = 1;
        let mono = [
            ("tone", tone.clone()),
            ("silence", vec![0; N]),
            ("one-sample", vec![top / 3]),
            ("zero-samples", vec![]),
            ("silence-but-the-last-sample", last),
            ("constant-offset", vec![top / 5; N]),
            ("alternating-extremes", square.clone()),
            (
                "random-extremes",
                noise
                    .iter()
                    .map(|v| if *v < 0 { low } else { top })
                    .collect(),
            ),
            ("noise", noise.clone()),
            (
                "unused-low-bits",
                noise.iter().map(|v| (v >> 3) << 3).collect(),
            ),
        ];
        for (name, x) in mono {
            let b = wav_file(44_100, bits, &[x], plain);
            add(format!("mono-{bits}bit-{name}"), b, None);
        }
        let other = signal(N, bits, bits as u64 + 100);
        let stereo = [
            ("tones", [tone.clone(), other]),
            ("equal-channels", [tone.clone(), tone.clone()]),
            (
                "opposite-channels",
                [tone.clone(), tone.iter().map(|v| -v).collect()],
            ),
            (
                // the difference of the channels needs one bit more than the samples
                "opposite-extremes",
                [square.clone(), square.iter().map(|v| -1 - v).collect()],
            ),
            ("noise", [noise, random(N)]),
        ];
        for (name, x) in stereo {
            let b = wav_file(48_000, bits, &x, plain);
            add(format!("stereo-{bits}bit-{name}"), b, None);
        }
    }
    let tones = |ch: usize, n: usize, bits: u32| -> Vec<Vec<i64>> {
        (0..ch as u64).map(|c| signal(n, bits, 7 + c)).collect()
    };
    for bits in [16, 24] {
        for ch in 3..=8 {
            let b = wav_file(48_000, bits, &tones(ch, N, bits), plain);
            add(format!("{ch}-channels-{bits}bit"), b, None);
        }
    }
    // around the usual block sizes and the largest one
    for n in [
        2, 15, 16, 17, 192, 1152, 4095, 4096, 4097, 4608, 4609, 65_535, 65_536, 70_000,
    ] {
        let b = wav_file(44_100, 16, &tones(1, n, 16), plain);
        add(format!("mono-16bit-{n}-samples"), b, None);
    }
    // rates with a code of their own, whole kHz, whole Hz, tens of Hz, and those that only the file header can state
    for rate in [
        1, 10, 8000, 12_345, 22_050, 32_000, 65_535, 65_536, 88_200, 96_000, 99_999, 176_400,
        192_000, 255_000, 256_000, 352_800, 384_000, 655_350, 655_360, 705_600, 768_000, 1_000_000,
        1_048_575,
    ] {
        let b = wav_file(rate, 16, &tones(2, 5000, 16), plain);
        add(format!("rate-{rate}"), b, None);
    }
    let info = info_chunk();
    let note = chunk(b"note", b"odd");
    let two = tones(2, N, 16);
    for (name, bits, x, f) in [
        ("long-header", 16, &two[..], form(true, &[], &[])),
        (
            "tags-before-the-audio",
            16,
            &two[..],
            form(false, &info, &[]),
        ),
        (
            "tags-behind-the-audio",
            16,
            &two[..],
            form(false, &[], &info),
        ),
        (
            "odd-chunk-before-the-audio",
            16,
            &two[..],
            form(false, &note, &[]),
        ),
    ] {
        add(name.into(), wav_file(44_100, bits, x, f), None);
    }
    // an odd number of bytes: a byte of padding and the tags follow, and none of them is a sample
    let b = wav_file(44_100, 8, &tones(1, N, 8), form(false, &[], &info));
    add("odd-length-and-tags-behind".into(), b, None);

    let b = wav_file(1_048_576, 16, &tones(1, 5000, 16), plain);
    add("rate-1048576".into(), b, Some("this sample rate"));
    let b = wav_file(48_000, 16, &tones(9, 5000, 16), plain);
    add("9-channels-16bit".into(), b, Some("nine channels"));
    // small fractions that no integer of 32 bits is equal to
    let mut b = wav_file(44_100, 32, &[vec![0; 5000]], plain);
    b[20] = 3;
    for (i, s) in b[44..].chunks_exact_mut(4).enumerate() {
        s.copy_from_slice(&((i % 7 + 1) as f32 / 3e6).to_le_bytes());
    }
    add("float-samples".into(), b, Some("these fractions"));
    out
}

/// Short files, so that the header is a good part of what gets damaged.
fn to_damage() -> Vec<(&'static str, Vec<u8>)> {
    let x = |ch: u64, bits| -> Vec<Vec<i64>> { (0..ch).map(|c| signal(50, bits, c)).collect() };
    let info = info_chunk();
    let tagged = Form {
        before: &info,
        ..Form::default()
    };
    vec![
        (
            "stereo-16bit",
            wav_file(44_100, 16, &x(2, 16), Form::default()),
        ),
        (
            "mono-24bit",
            wav_file(96_000, 24, &x(1, 24), Form::default()),
        ),
        (
            "6-channels-20bit",
            wav_file(48_000, 20, &x(6, 20), Form::default()),
        ),
        ("tags-8bit", wav_file(8000, 8, &x(1, 8), tagged)),
    ]
}

// ------------------------------------------------------------------------------------------------ the check

/// Settings of [`run`].
pub struct EncoderOptions {
    /// The encoder, with `{input}` (WAV) and `{output}` (FLAC); run without a shell.
    pub command: String,
    pub out: PathBuf,
    /// A folder with more `.wav` files, which have to be valid. Size and time are compared on them.
    pub corpus: Option<PathBuf>,
    pub fuzz: usize,
    pub seed: u64,
    pub corrupt_per_file: usize,
    /// Longest time for one file.
    pub timeout: Duration,
    /// The official FLAC program, 1.4.0 or newer. `None`: `flac`, if there is one.
    pub flac: Option<String>,
    /// Setting of the official program for the comparison of size and time, 0 to 8.
    pub level: u32,
}

/// The official program: its command line, and its name with the version.
struct Official {
    words: Vec<String>,
    name: String,
}

impl Official {
    fn find(command: &str) -> Result<Self> {
        let bad = |t: String| Err(Error::Invalid(t));
        let words = split_command(command)?;
        let Some(program) = words.first() else {
            return bad("no FLAC program is named".into());
        };
        let out = std::process::Command::new(program)
            .args(&words[1..])
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .output();
        let out = match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Err(e) => return bad(format!("cannot run {program:?}: {e}")),
        };
        let version = out.strip_prefix("flac ").and_then(|v| {
            let mut parts = v.split('.').map(|n| n.parse::<u32>().ok());
            Some((parts.next()??, parts.next()??))
        });
        match version {
            None => bad(format!("{program:?} is not the official FLAC program")),
            // the first version that knows 32 bits, and rates above 655350 Hz
            Some(v) if v < (1, 4) => bad(format!("{out} is too old, 1.4.0 is needed")),
            Some(_) => Ok(Official { words, name: out }),
        }
    }

    /// The command line with these arguments; `{input}` and `{output}` in them are filled in later.
    fn with(&self, args: &[&str]) -> Vec<String> {
        let args = args.iter().map(|a| a.to_string());
        self.words.iter().cloned().chain(args).collect()
    }
}

/// What the two programs needed for the files of a folder.
#[derive(Default)]
struct Sums {
    files: usize,
    wav_bytes: u64,
    bytes: [u64; 2],
    seconds: [f64; 2],
}

struct Check<'a> {
    opts: &'a EncoderOptions,
    words: Vec<String>,
    official: Option<Official>,
    dir: tempfile::TempDir,
    ctl: &'a dyn Control,
    cases: usize,
    passed: usize,
    failed: usize,
    failures: Vec<Value>,
    /// Files that were written and are right.
    right: usize,
    refused: Vec<String>,
    damaged_encoded: usize,
    damaged_refused: usize,
    /// Files that keep the streamable subset, and how many break each rule.
    in_subset: usize,
    rules: BTreeMap<&'static str, usize>,
    with_seek_points: usize,
    with_tags: usize,
    sums: Sums,
}

impl Check<'_> {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn encode(&self, wav: &[u8]) -> Result<End> {
        let input = self.path("in.wav");
        std::fs::write(&input, wav)?;
        let (time, output) = (self.opts.timeout, self.path("out.flac"));
        run_command(&self.words, &input, &output, time, self.ctl)
    }

    /// Counts a failed case and keeps its files.
    fn fail(&mut self, case: &str, kind: &str, detail: &str, wav: &[u8]) -> Result<()> {
        self.failed += 1;
        let k = self.failures.len() + 1;
        if k <= MAX_FAILURES {
            let folder = self.opts.out.join("failures");
            std::fs::create_dir_all(&folder)?;
            let name = format!("failures/{k:03}-{}", safe_name(case));
            let (input, output) = (format!("{name}.wav"), format!("{name}.flac"));
            std::fs::write(self.opts.out.join(&input), wav)?;
            let written = self.path("out.flac");
            let written =
                written.is_file() && std::fs::copy(written, self.opts.out.join(&output)).is_ok();
            self.failures.push(json!({
                "case": case, "kind": kind, "detail": detail,
                "input": input, "output": written.then_some(output),
            }));
        }
        Ok(())
    }

    fn case(&mut self, input: &Input) -> Result<()> {
        self.cases += 1;
        let (name, wav) = (&input.name, &input.wav);
        let end = self.encode(wav)?;
        match (end, input.impossible) {
            (End::Crash(why), _) => return self.fail(name, "crash", &why, wav),
            (End::Refused(_), Some(_)) => {}
            (End::Refused(_), None) => {
                self.refused.push(name.clone());
                return Ok(());
            }
            (End::Done(_), Some(what)) => {
                let t = format!("FLAC cannot hold {what}, but the command reports success");
                return self.fail(name, "not-refused", &t, wav);
            }
            (End::Done(_), None) => {
                let faults = self.judge(wav)?;
                if let Some((kind, _)) = faults.first() {
                    let all: Vec<&str> = faults.iter().map(|f| f.1.as_str()).collect();
                    return self.fail(name, kind, &all.join("; "), wav);
                }
                self.right += 1;
            }
        }
        self.passed += 1;
        Ok(())
    }

    /// Every fault of the file the encoder wrote: a short name and a sentence.
    fn judge(&mut self, wav: &[u8]) -> Result<Vec<(&'static str, String)>> {
        let output = self.path("out.flac");
        let Ok(b) = std::fs::read(&output) else {
            let t = "the command reports success, but there is no output file";
            return Ok(vec![("no-output", t.into())]);
        };
        let want = parse_wav(wav)?;
        let s = match flac::inspect(&b) {
            Ok(s) => s,
            Err(e) => {
                let t = format!("the strict reader cannot read the file: {e}");
                return Ok(vec![("unreadable", t)]);
            }
        };
        let mut faults = compare(&want, &s);
        faults.extend(tag_faults(wav, &s.tags));
        if let Some(official) = &self.official {
            let words = official.with(&["-d", "-s", "-f", "-o", "{output}", "{input}"]);
            let back = self.path("back.wav");
            let time = self.opts.timeout;
            let t = match run_command(&words, &output, &back, time, self.ctl)? {
                End::Crash(why) | End::Refused(why) => Some(format!("cannot read the file: {why}")),
                End::Done(_) => match std::fs::read(&back)
                    .map_err(Error::from)
                    .and_then(|b| parse_wav(&b))
                {
                    Ok(got) => sample_fault(&want, &got.data, got.width),
                    Err(e) => Some(format!("gives no audio: {e}")),
                },
            };
            faults.extend(t.map(|t| ("second-reader", format!("{}: {t}", official.name))));
        }
        self.in_subset += s.outside_subset.is_empty() as usize;
        for rule in &s.outside_subset {
            *self.rules.entry(rule).or_default() += 1;
        }
        self.with_seek_points += (s.seek_points > 0) as usize;
        self.with_tags += (!s.tags.is_empty()) as usize;
        Ok(faults)
    }

    fn damaged(&mut self, name: &str, wav: &[u8]) -> Result<()> {
        self.cases += 1;
        match self.encode(wav)? {
            End::Crash(why) => return self.fail(name, "crash", &why, wav),
            End::Done(_) => self.damaged_encoded += 1,
            End::Refused(_) => self.damaged_refused += 1,
        }
        self.passed += 1;
        Ok(())
    }

    /// Size and shortest time of the command and of the official program. Nothing is counted when one of them fails.
    fn compare_cost(&mut self, wav: &[u8]) -> Result<()> {
        let Some(official) = &self.official else {
            return Ok(());
        };
        let level = format!("-{}", self.opts.level);
        let theirs = official.with(&["-s", "-f", &level, "-o", "{output}", "{input}"]);
        let (input, output) = (self.path("in.wav"), self.path("cost.flac"));
        std::fs::write(&input, wav)?;
        let (mut bytes, mut seconds) = ([0; 2], [f64::INFINITY; 2]);
        for _ in 0..TIMED_RUNS {
            for (k, words) in [&self.words, &theirs].into_iter().enumerate() {
                match run_command(words, &input, &output, self.opts.timeout, self.ctl)? {
                    End::Done(t) if output.is_file() => {
                        bytes[k] = output.metadata()?.len();
                        seconds[k] = seconds[k].min(t.as_secs_f64());
                    }
                    _ => return Ok(()),
                }
            }
        }
        self.sums.files += 1;
        self.sums.wav_bytes += wav.len() as u64;
        for (sum, x) in self.sums.bytes.iter_mut().zip(bytes) {
            *sum += x;
        }
        for (sum, x) in self.sums.seconds.iter_mut().zip(seconds) {
            *sum += x;
        }
        Ok(())
    }
}

/// The first wrong sample of `got`, `width` bits each. Both count at the larger of the two sample sizes.
fn sample_fault(want: &WavInts, got: &[Vec<impl Copy + Into<i64>>], width: u32) -> Option<String> {
    let most = want.width.max(width);
    difference("input", &want.data, most - want.width, got, most - width)
}

/// What the strict reader found, beside the input.
fn compare(want: &WavInts, s: &Stream) -> Vec<(&'static str, String)> {
    let (a, mut faults) = (&s.audio, vec![]);
    faults.extend(sample_fault(want, &a.data, a.bits).map(|t| ("samples", t)));
    if a.rate != want.rate {
        let t = format!(
            "the header states {} Hz, the input has {}",
            a.rate, want.rate
        );
        faults.push(("header", t));
    }
    // 12 bits in two bytes may be kept as 12 or as 16 bits: the samples are the same
    if a.bits != want.bits && a.bits != want.width {
        let t = format!(
            "the header states {} bits, the input has {}",
            a.bits, want.bits
        );
        faults.push(("header", t));
    }
    faults.extend(s.faults.iter().cloned());
    faults
}

/// A tag of a built-in file that the encoder took over, but not as it was.
fn tag_faults(wav: &[u8], tags: &[String]) -> Vec<(&'static str, String)> {
    let info = info_chunk();
    if !wav.windows(info.len()).any(|w| w == info) {
        return vec![];
    }
    let mut faults = vec![];
    for (name, value) in tags.iter().filter_map(|t| t.split_once('=')) {
        for (_, known, text) in TAGS {
            if name.eq_ignore_ascii_case(known) && value != text {
                faults.push((
                    "tags",
                    format!("{known} is {value:?}, the input has {text:?}"),
                ));
            }
        }
    }
    faults
}

/// Run the check and write `report.json` and the files of the failed cases into the output folder. `result` is `pass` or `fail`.
pub fn run(opts: &EncoderOptions, ctl: &dyn Control) -> Result<Value> {
    let words = command_words(&opts.command)?;
    // a program that was asked for has to be there; the usual one is used when there is one
    let (official, no_official) = match (
        &opts.flac,
        Official::find(opts.flac.as_deref().unwrap_or("flac")),
    ) {
        (_, Ok(o)) => (Some(o), None),
        (Some(_), Err(e)) => return Err(e),
        (None, Err(e)) => (None, Some(e.to_string())),
    };
    let more = match &opts.corpus {
        Some(d) => files_of(d, "wav")?,
        None => vec![],
    };
    std::fs::create_dir_all(&opts.out)?;
    let mut c = Check {
        opts,
        words,
        official,
        dir: tempfile::Builder::new().prefix("audio-verify-").tempdir()?,
        ctl,
        cases: 0,
        passed: 0,
        failed: 0,
        failures: vec![],
        right: 0,
        refused: vec![],
        damaged_encoded: 0,
        damaged_refused: 0,
        in_subset: 0,
        rules: BTreeMap::new(),
        with_seek_points: 0,
        with_tags: 0,
        sums: Sums::default(),
    };
    let own = inputs();
    for (k, input) in own.iter().enumerate() {
        ctl.progress(0.4 * k as f64 / own.len() as f64, &input.name);
        c.case(input)?;
    }
    for (k, (name, path)) in more.iter().enumerate() {
        ctl.progress(0.4 + 0.3 * k as f64 / more.len() as f64, name);
        let wav = std::fs::read(path)?;
        if let Err(e) = parse_wav(&wav) {
            let e = e.to_string().replacen("the output", "the file", 1);
            return Err(Error::Invalid(format!("{}: {e}", path.display())));
        }
        let input = Input {
            name: name.clone(),
            wav,
            impossible: None,
        };
        let right = c.right;
        c.case(&input)?;
        if c.right > right {
            c.compare_cost(&input.wav)?;
        }
    }
    let files = to_damage();
    for (k, (name, wav)) in files.iter().enumerate() {
        ctl.progress(0.7 + 0.2 * k as f64 / files.len() as f64, "damaged input");
        for (what, bad) in corruptions(wav, opts.corrupt_per_file) {
            c.damaged(&format!("{name}:{what}"), &bad)?;
        }
    }
    let mut rng = Pcg64::seed(opts.seed);
    for k in 0..opts.fuzz {
        ctl.progress(0.9 + 0.1 * k as f64 / opts.fuzz as f64, "random damage");
        let (name, wav) = &files[k % files.len()];
        let bad = random_damage(wav, &mut rng);
        c.damaged(&format!("fuzz-{k} (seed {}) of {name}", opts.seed), &bad)?;
    }
    let pass = c.failed == 0 && c.right > 0;
    let s = &c.sums;
    let comparison = (s.files > 0).then(|| {
        json!({
            "files": s.files, "wav_bytes": s.wav_bytes, "official_level": opts.level,
            "command_bytes": s.bytes[0], "official_bytes": s.bytes[1],
            "command_seconds": s.seconds[0], "official_seconds": s.seconds[1],
        })
    });
    let res = json!({
        "tool": "audio-verify", "version": env!("CARGO_PKG_VERSION"), "codec": "flac", "mode": "encoder",
        "command": opts.command, "result": if pass { "pass" } else { "fail" },
        "cases": c.cases, "passed": c.passed, "failed": c.failed,
        "refused": c.refused.len(), "refused_cases": c.refused,
        "files_right": c.right,
        "damaged_encoded": c.damaged_encoded, "damaged_refused": c.damaged_refused,
        "second_reader": c.official.as_ref().map(|o| &o.name), "no_second_reader": no_official,
        "streamable_subset": {
            "kept": c.in_subset, "rules_not_kept": c.rules,
        },
        "with_seek_points": c.with_seek_points, "with_tags": c.with_tags,
        "comparison": comparison, "failures": c.failures,
    });
    std::fs::write(
        opts.out.join("report.json"),
        serde_json::to_string_pretty(&res).unwrap() + "\n",
    )?;
    ctl.progress(1.0, "done");
    Ok(res)
}

/// The result of [`run`] as text.
pub fn table(r: &Value) -> String {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut out = String::new();
    let mut line = |t: String| out += &(t + "\n");
    for f in r["failures"].as_array().into_iter().flatten().take(20) {
        let [kind, case, detail] = ["kind", "case", "detail"].map(|k| text(&f[k]));
        line(format!("FAIL {kind}: {case}: {detail}"));
    }
    if r["files_right"] == 0 {
        line("Not one file was encoded rightly: check the command line first.".into());
    }
    let refused = r["refused_cases"].as_array().map_or(&[][..], Vec::as_slice);
    if !refused.is_empty() {
        let names: Vec<String> = refused.iter().map(text).collect();
        line(format!("Refused, which is allowed: {}", names.join(", ")));
    }
    line(match r["second_reader"].as_str() {
        Some(name) => format!("Read by: the strict reader and {name}"),
        None => format!(
            "Read by: the strict reader only ({})",
            text(&r["no_second_reader"])
        ),
    });
    let subset = &r["streamable_subset"];
    line(format!(
        "Streamable subset: {} files keep it",
        subset["kept"]
    ));
    for (rule, n) in subset["rules_not_kept"].as_object().into_iter().flatten() {
        line(format!("  not in {n}: {rule}"));
    }
    line(format!(
        "Seek points in {} files, tags in {}",
        r["with_seek_points"], r["with_tags"]
    ));
    let c = &r["comparison"];
    if !c.is_null() {
        let number = |k: &str| c[k].as_f64().unwrap_or(0.0);
        let row = |who: &str, name: String| {
            let share = 100.0 * number(&format!("{who}_bytes")) / number("wav_bytes");
            let time = number(&format!("{who}_seconds"));
            format!("  {name}: {share:.2} % of the size, {time:.3} s")
        };
        line(format!(
            "Size and time on {} files of the folder:",
            c["files"]
        ));
        line(row("command", "the command".into()));
        let official = format!("{} -{}", text(&r["second_reader"]), c["official_level"]);
        line(row("official", official));
    }
    line(format!(
        "audio-verify: {}: {} of {} cases passed, {} failed, {} refused",
        text(&r["result"]),
        r["passed"],
        r["cases"],
        r["failed"],
        r["refused"]
    ));
    out
}

// The encoders with planted faults are in `tests/audio_verify_encoder.rs`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_input_files_are_what_their_names_say() {
        let all = inputs();
        let mut names: Vec<&str> = all.iter().map(|i| i.name.as_str()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "a name is there twice");
        let of = |name: &str| {
            let i = all.iter().find(|i| i.name == name).expect(name);
            parse_wav(&i.wav).unwrap()
        };
        for bits in [8, 12, 16, 20, 24, 32] {
            let w = of(&format!("mono-{bits}bit-alternating-extremes"));
            let up = w.width - w.bits;
            let top = (1i64 << (bits - 1)) - 1;
            assert_eq!((w.bits, w.rate, w.data.len()), (bits, 44_100, 1));
            assert_eq!(w.data[0][..2], [top << up, (-top - 1) << up]);
            let w = of(&format!("stereo-{bits}bit-opposite-extremes"));
            let difference = (w.data[0][0] - w.data[1][0]) >> up;
            assert_eq!(difference, (1 << bits) - 1, "{bits} bits");
            let w = of(&format!("mono-{bits}bit-noise"));
            let range = 1i64 << w.bits;
            let (min, max) = (w.data[0].iter().min(), w.data[0].iter().max());
            let span = (max.unwrap() - min.unwrap()) >> up;
            assert!(span < range && span > range * 9 / 10, "{bits} bits: {span}");
            assert!(of(&format!("mono-{bits}bit-zero-samples")).data[0].is_empty());
        }
        for ch in 3..=8 {
            let w = of(&format!("{ch}-channels-24bit"));
            assert_eq!(w.data.len(), ch);
            // every channel differs from the others, so that an exchange is seen
            let mut d = w.data;
            d.sort();
            d.dedup();
            assert_eq!(d.len(), ch);
        }
        assert_eq!(of("rate-1048575").rate, 1_048_575);
        assert_eq!(of("tags-behind-the-audio").data[0].len(), 10_007);
        assert_eq!(of("odd-length-and-tags-behind").data[0].len(), 10_007);
        assert_eq!(all.iter().filter(|i| i.impossible.is_some()).count(), 3);
        for i in &all {
            let size = u32::from_le_bytes(i.wav[4..8].try_into().unwrap()) as usize;
            assert_eq!(size + 8, i.wav.len(), "{}", i.name);
        }
    }

    #[test]
    fn samples_are_compared_at_the_top_of_their_bytes() {
        let want = parse_wav(&wav_file(8000, 12, &[vec![1, -2, 3]], Form::default())).unwrap();
        assert_eq!((want.width, want.bits), (16, 12));
        assert_eq!(sample_fault(&want, &[vec![1, -2, 3]], 12), None);
        assert_eq!(sample_fault(&want, &[vec![16, -32, 48]], 16), None);
        assert_eq!(
            sample_fault(&want, &[vec![16 << 8, -32 << 8, 48 << 8]], 24),
            None
        );
        assert!(sample_fault(&want, &[vec![1, -2, 3]], 16).is_some());
        assert!(sample_fault(&want, &[vec![1, -2]], 12).is_some());
    }
}

//! The same WAV files read by audioproof, SoX and ffmpeg, and every difference as a table.
//!
//! ```text
//! cargo run --release --example compare_tools -- SOX FFMPEG [FOLDER]
//! ```
//!
//! `scripts/compare-tools.sh` builds the two programs in fixed versions and runs this. The signals and their answers are calculated
//! here, not taken from the library. SoX and ffmpeg run as separate programs, each with its own filters and its own level meter.
//! The WAV files stay in FOLDER when it is given. Status 1: a difference is larger than its limit. docs/tool-comparison.md explains the table.

#[path = "../tests/ebu/mod.rs"]
mod ebu;

use audioproof::analyse as an;
use audioproof::content;
use audioproof::control::NoControl;
use audioproof::device::{Device, ReferenceDevice, Work};
use audioproof::pcm::PcmStream;
use audioproof::wav::{write_wav, Subtype};
use std::error::Error;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

type Res<T> = Result<T, Box<dyn Error>>;

const FS: u32 = 88_200;
/// The tones have whole periods in this many samples; it is also the record of a report, 0.74 s.
const REPORT: usize = 1 << 16;
/// All programs read the same samples: 5.9 s, from 5 s on, when every filter has settled.
const START: usize = 5 * FS as usize;
const LEN: usize = 1 << 19;
const TOTAL: usize = 12 * FS as usize;
const DSD64: u32 = 2_822_400;
/// The tone: this many periods in `REPORT` samples, 999.948 Hz.
const LINE: usize = 743;
const TONE_HZ: f64 = LINE as f64 * FS as f64 / REPORT as f64;

/// Largest differences allowed, in dB. The signals are the same in every run, so a figure that moves has another cause than chance.
/// Sines only: nothing is left to chance.
const LIMIT_SINES: f64 = 0.002;
/// White noise: one standard deviation of its power in 5.9 s of 20 kHz is 0.013 dB.
const LIMIT_NOISE: f64 = 0.05;
/// The noise of the chain lies in a narrower band, and audioproof's window counts the middle of the stretch more than its ends.
const LIMIT_CHAIN: f64 = 0.1;
/// One record as short as in a report, against the whole stretch.
const LIMIT_RECORD: f64 = 0.6;
/// Loudness: half of what EBU Tech 3341 allows.
const LIMIT_LOUDNESS: f64 = 0.05;
/// Loudness range: a tenth of what EBU Tech 3342 allows.
const LIMIT_RANGE: f64 = 0.1;
/// True peak: EBU Tech 3341 allows +0.2 and -0.4 dB.
const LIMIT_PEAK: f64 = 0.1;

#[derive(Clone, Copy)]
enum Reading {
    /// The level between 20 Hz and 20 kHz, dBFS.
    Level,
    /// Everything but the tone between 20 Hz and 20 kHz, against the tone, dB.
    Thdn,
    /// Noise between 20 Hz and 20 kHz, dBFS.
    Noise,
    /// Noise between 20 and 40 kHz, dBFS.
    Ultrasonic,
    /// The level without any filter, dBFS.
    Whole,
    /// The constant offset against full scale, dB.
    Offset,
}

impl Reading {
    fn name(self) -> &'static str {
        match self {
            Self::Level => "tone level",
            Self::Thdn => "THD+N",
            Self::Noise => "noise, 20 Hz to 20 kHz",
            Self::Ultrasonic => "noise, 20 to 40 kHz",
            Self::Whole => "level, no filter",
            Self::Offset => "offset",
        }
    }
}

/// One file, what is read from it, and the answer where there is one.
struct Case {
    name: &'static str,
    path: PathBuf,
    limit: f64,
    readings: Vec<(Reading, Option<f64>)>,
}

fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// `amp` times a sine with `LINE * order` periods in `period` samples.
fn sine(amp: f64, order: usize, phase: f64, period: usize, len: usize) -> Vec<f64> {
    let at = |k: usize| ((LINE * order * k) % period) as f64 / period as f64;
    (0..len)
        .map(|k| amp * (2.0 * PI * at(k) + phase).sin())
        .collect()
}

/// White noise with this rms (xorshift64*).
fn white(rms: f64, mut s: u64) -> Vec<f64> {
    (0..TOTAL)
        .map(|_| {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            let u = (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64;
            12f64.sqrt() * rms * (u - 0.5)
        })
        .collect()
}

fn add(a: &mut [f64], b: &[f64]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
}

/// The part of the power of white noise that a band of this width holds, in dB.
fn share(width_hz: f64) -> f64 {
    10.0 * (width_hz / (FS as f64 / 2.0)).log10()
}

fn known_files(folder: &Path) -> Res<Vec<Case>> {
    let mut cases = vec![];
    let mut case = |name, file: &str, limit, x: Vec<f64>, readings| -> Res<()> {
        let path = folder.join(file);
        write_wav(&path, &[x], FS, Subtype::Float64)?;
        cases.push(Case {
            name,
            path,
            limit,
            readings,
        });
        Ok(())
    };
    // the third harmonic is 6 dB below the second
    for (name, file, level, second) in [
        (
            "tone -6 dBFS, harmonics -100 and -106 dB",
            "tone-100.wav",
            -6.0,
            -100.0,
        ),
        (
            "tone -6 dBFS, harmonics -120 and -126 dB",
            "tone-120.wav",
            -6.0,
            -120.0,
        ),
        (
            "tone -6 dBFS, harmonics -140 and -146 dB",
            "tone-140.wav",
            -6.0,
            -140.0,
        ),
        (
            "tone -60 dBFS, harmonics -90 and -96 dB",
            "quiet-tone-90.wav",
            -60.0,
            -90.0,
        ),
    ] {
        let a = amp(level);
        let (h2, h3) = (a * amp(second), a * amp(second - 6.0));
        let mut x = sine(a, 1, 0.0, REPORT, TOTAL);
        add(&mut x, &sine(h2, 2, 0.5, REPORT, TOTAL));
        add(&mut x, &sine(h3, 3, 0.7, REPORT, TOTAL));
        let thdn = db(h2.hypot(h3) / a);
        case(
            name,
            file,
            LIMIT_SINES,
            x,
            vec![(Reading::Level, Some(level)), (Reading::Thdn, Some(thdn))],
        )?;
    }
    // noise levels are against the rms of a full-scale sine
    let dbfs = |rms: f64| db(rms * 2f64.sqrt());
    let rms = 1e-6;
    let mut x = sine(amp(-6.0), 1, 0.0, REPORT, TOTAL);
    add(&mut x, &white(rms, 0x9E37_79B9_7F4A_7C15));
    let thdn = dbfs(rms) + share(19_980.0) + 6.0;
    case(
        "tone -6 dBFS and white noise",
        "tone-noise.wav",
        LIMIT_NOISE,
        x,
        vec![(Reading::Level, Some(-6.0)), (Reading::Thdn, Some(thdn))],
    )?;
    for (name, file, rms, seed) in [
        (
            "white noise, rms 1e-4",
            "noise-1e-4.wav",
            1e-4,
            0x1234_5678_9ABC_DEF1,
        ),
        (
            "white noise, rms 3e-6",
            "noise-3e-6.wav",
            3e-6,
            0x2345_6789_ABCD_EF12,
        ),
        (
            "white noise, rms 1e-7",
            "noise-1e-7.wav",
            1e-7,
            0x3456_789A_BCDE_F123,
        ),
    ] {
        case(
            name,
            file,
            LIMIT_NOISE,
            white(rms, seed),
            vec![
                (Reading::Whole, Some(dbfs(rms))),
                (Reading::Noise, Some(dbfs(rms) + share(19_980.0))),
                (Reading::Ultrasonic, Some(dbfs(rms) + share(20_000.0))),
            ],
        )?;
    }
    let mut x = sine(0.3, 1, 0.0, REPORT, TOTAL);
    add(&mut x, &vec![1e-3; TOTAL]);
    case(
        "offset 0.001 under a tone",
        "offset.wav",
        LIMIT_SINES,
        x,
        vec![(Reading::Offset, Some(db(1e-3)))],
    )?;
    Ok(cases)
}

/// Tones through the built-in modulator to DSD64 and through the built-in decoder back to PCM.
fn chain_files(folder: &Path) -> Res<Vec<Case>> {
    let modulator = ReferenceDevice::new(DSD64);
    let decoder = ReferenceDevice::new_class_a(DSD64, FS);
    let mut work = Work::new(None)?;
    let mut cases = vec![];
    for (name, file, below) in [
        ("built-in chain, DSD64, 0 dB SACD", "chain-0.wav", 0.0),
        ("built-in chain, DSD64, -60 dB SACD", "chain-60.wav", -60.0),
    ] {
        let x = sine(0.5 * amp(below), 1, 0.0, 2 * REPORT, 2 * TOTAL);
        let dsd = modulator.pcm_to_dsd(&[x], 2 * FS, file, &mut work, &NoControl)?;
        let (y, fs) = decoder.dsd_to_pcm(&dsd, file, &mut work, &NoControl)?;
        assert_eq!(fs, FS);
        let path = folder.join(file);
        write_wav(&path, &y, FS, Subtype::Float64)?;
        cases.push(Case {
            name,
            path,
            limit: LIMIT_CHAIN,
            readings: vec![
                (Reading::Level, None),
                (Reading::Thdn, None),
                (Reading::Ultrasonic, None),
            ],
        });
    }
    Ok(cases)
}

fn number(v: &serde_json::Value) -> Res<f64> {
    v.as_f64()
        .ok_or_else(|| "audioproof gives no figure".into())
}

/// audioproof's reading, by the functions a report uses.
fn audioproof(path: &Path, what: Reading) -> Res<f64> {
    let (x, fs) = PcmStream::open(path)?.read_all()?;
    let (x, fs) = (&x[0][START..START + LEN], fs as f64);
    let tone = || an::tone_metrics(x, fs, TONE_HZ, LEN, (20.0, 20_000.0), 9, None);
    // up to eight spectra, averaged, as in a report
    let noise = |lo, hi| an::noise_floor(x, fs, 2 * REPORT, 8, &[(lo, hi)]).0;
    match what {
        Reading::Level => number(&tone()["fundamental_dbfs"]),
        Reading::Thdn => number(&tone()["thdn_db"]),
        Reading::Noise => number(&noise(20.0, 20_000.0)["bands"]["20-20000"]),
        Reading::Ultrasonic => number(&noise(20_000.0, 40_000.0)["bands"]["20000-40000"]),
        Reading::Whole => number(&noise(0.0, 44_100.0)["bands"]["0-44100"]),
        Reading::Offset => number(&an::dc_offset(x)["dc_dbfs"]),
    }
}

/// audioproof's THD+N of each record of a report's length in the stretch: the lowest and the highest.
fn records(path: &Path) -> Res<(f64, f64)> {
    let (x, fs) = PcmStream::open(path)?.read_all()?;
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in x[0][START..START + LEN].chunks_exact(REPORT) {
        let r = an::tone_metrics(x, fs as f64, TONE_HZ, REPORT, (20.0, 20_000.0), 9, None);
        let v = number(&r["thdn_db"])?;
        (low, high) = (low.min(v), high.max(v));
    }
    Ok((low, high))
}

/// What a program wrote on standard error; an error when it failed.
fn run(program: &str, args: &[&str]) -> Res<String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        return Err(format!("{program} {args:?} failed: {text}").into());
    }
    Ok(text)
}

/// The number behind `label` in the lines of a program.
fn after(text: &str, label: &str) -> Res<f64> {
    text.lines()
        .find_map(|l| l.split_once(label))
        .and_then(|(_, v)| v.trim().parse().ok())
        .ok_or_else(|| format!("no {label:?} in: {text}").into())
}

/// SoX: `sinc` filters and `stat`. The scale makes `stat` write billionths, as it has six decimals only.
fn sox(program: &str, path: &Path, what: Reading) -> Res<f64> {
    let meter = |label: &str, filters: &str| -> Res<f64> {
        let effects = format!("{filters} trim {START}s {LEN}s stat -s 2.147483648");
        let mut args = vec!["-D", path.to_str().ok_or("a path that is not UTF-8")?, "-n"];
        args.extend(effects.split_whitespace());
        let text = run(program, &args)?;
        if text.contains("WARN") {
            return Err(format!("SoX warns: {text}").into());
        }
        // against the rms of a full-scale sine
        Ok(after(&text, label)? * 1e-9)
    };
    let rms =
        |filters: &str| -> Res<f64> { Ok(db(meter("RMS     amplitude:", filters)? * 2f64.sqrt())) };
    let band = "sinc -a 160 -t 30 20 sinc -a 160 -t 150 -20000";
    // 60 Hz round the tone, taken out twice
    let (lo, hi) = (TONE_HZ - 30.0, TONE_HZ + 30.0);
    let notch = format!("sinc -a 140 -t 40 {hi:.3}-{lo:.3} ").repeat(2);
    match what {
        Reading::Level | Reading::Noise => rms(band),
        Reading::Thdn => Ok(rms(&format!("{band} {notch}"))? - rms(band)?),
        Reading::Ultrasonic => rms("sinc -a 160 -t 150 20000-40000"),
        Reading::Whole => rms(""),
        Reading::Offset => Ok(db(meter("Mean    amplitude:", "")?)),
    }
}

/// ffmpeg: a notch, a Butterworth high-pass, a linear-phase FIR filter and `astats`. Its low-pass `asupercut` is not steep enough: from
/// a decoded DSD file it lets so much noise above 20 kHz through that THD+N reads 3.4 dB too high.
fn ffmpeg(program: &str, path: &Path, what: Reading) -> Res<f64> {
    let meter = |label: &str, filters: &str| -> Res<f64> {
        let end = START + LEN;
        let graph = format!(
            "{filters}atrim=start_sample={START}:end_sample={end},astats=measure_overall=none"
        );
        let file = path.to_str().ok_or("a path that is not UTF-8")?;
        let text = run(
            program,
            &[
                "-nostdin",
                "-hide_banner",
                "-nostats",
                "-i",
                file,
                "-af",
                &graph,
                "-c:a",
                "pcm_f64le",
                "-f",
                "null",
                "-",
            ],
        )?;
        after(&text, label)
    };
    let rms =
        |filters: &str| -> Res<f64> { Ok(meter("RMS level dB:", filters)? + an::SINE_REF_DB) };
    let pass = |lo: u32, hi: u32| {
        format!("firequalizer=gain='if(between(f,{lo},{hi}),0,-200)':delay=0.05:wfunc=nuttall:zero_phase=on,")
    };
    let band = format!("asubcut=cutoff=20:order=20,{}", pass(0, 20_000));
    let notch = format!("bandreject=f={TONE_HZ}:t=h:w=20:r=f64,");
    match what {
        Reading::Level | Reading::Noise => rms(&band),
        Reading::Thdn => Ok(rms(&format!("{notch}{band}"))? - rms(&band)?),
        Reading::Ultrasonic => rms(&pass(20_000, 40_000)),
        Reading::Whole => rms(""),
        Reading::Offset => Ok(db(meter("DC offset:", "")?)),
    }
}

/// Loudness and true peak in the units of `content::analyse`, by ffmpeg's `ebur128`: the last value it writes for the file.
fn ebur128(program: &str, path: &Path, key: &str) -> Res<f64> {
    let graph = "ebur128=metadata=1:peak=true:framelog=quiet,ametadata=mode=print";
    let file = path.to_str().ok_or("a path that is not UTF-8")?;
    let text = run(
        program,
        &[
            "-nostdin",
            "-hide_banner",
            "-nostats",
            "-i",
            file,
            "-af",
            graph,
            "-c:a",
            "pcm_f64le",
            "-f",
            "null",
            "-",
        ],
    )?;
    let last = |label: &str| -> Res<f64> {
        text.lines()
            .rev()
            .find_map(|l| l.split_once(label))
            .and_then(|(_, v)| v.trim().parse().ok())
            .ok_or_else(|| {
                let end = text.len().saturating_sub(2000);
                format!(
                    "no {label:?} in: {}",
                    String::from_utf8_lossy(&text.as_bytes()[end..])
                )
                .into()
            })
    };
    match key {
        "integrated_lufs" => last("lavfi.r128.I="),
        "loudness_range_lu" => last("lavfi.r128.LRA="),
        // an amplitude, for each channel; the files have the same signal in both
        "true_peak_dbtp" => Ok(db(last("lavfi.r128.true_peaks_ch0=")?)),
        _ => Err(format!("ffmpeg does not read {key}").into()),
    }
}

/// The signals of the EBU, and white noise for the whole curve of the filter, by audioproof and ffmpeg: what is too far off.
fn loudness(ffmpeg_program: &str, folder: &Path) -> Res<Vec<String>> {
    const FS: u32 = 48_000;
    let mut files: Vec<(&str, &str, f64, Vec<f64>)> = ebu::CASES
        .iter()
        .map(|c| (c.name, c.key, c.answer, c.samples(FS)))
        .collect();
    // the mean gain of the filter in ITU-R BS.1770 from 0 to 24 kHz is +3.829 dB, and two channels are 3.010 dB more than one
    let rms = 0.05;
    let answer = db(rms) + 3.829 + 3.010 - 0.691;
    let noise = white(rms, 0x1234_5678_9ABC_DEF1);
    files.push(("white noise, rms 0.05", "integrated_lufs", answer, noise));
    let mut too_far = vec![];
    println!("\n| File | Reading | Known answer | audioproof | ffmpeg |");
    println!("|---|---|---:|---:|---:|");
    for (name, key, answer, x) in files {
        let path = folder.join("loudness.wav");
        write_wav(&path, &[x.clone(), x], FS, Subtype::Float64)?;
        let ours = number(&content::analyse(&path, &NoControl)?[key])?;
        let theirs = ebur128(ffmpeg_program, &path, key)?;
        let (what, limit) = match key {
            "integrated_lufs" => ("loudness, LUFS", LIMIT_LOUDNESS),
            "loudness_range_lu" => ("loudness range, LU", LIMIT_RANGE),
            _ => ("true peak, dBTP", LIMIT_PEAK),
        };
        if !row(&[name, what], answer, &[ours, theirs], limit) {
            too_far.push(format!("{name}, {what}"));
        }
    }
    Ok(too_far)
}

fn first_line(program: &str, arg: &str) -> Res<String> {
    let out = Command::new(program).arg(arg).output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(text.lines().next().unwrap_or("").trim().to_string())
}

/// One line of a table, and whether every difference is within the limit; NaN is not.
fn row(cells: &[&str], base: f64, readings: &[f64], limit: f64) -> bool {
    let mut line = format!("| {} | {base:.3} |", cells.join(" | "));
    for v in readings {
        line += &format!(" {:+.3} |", v - base);
    }
    println!("{line}");
    readings.iter().all(|v| (v - base).abs() <= limit)
}

/// What audioproof, SoX and ffmpeg read from each file, in the order of its readings; the files are read at the same time.
fn read_all(cases: &[Case], sox_program: &str, ffmpeg_program: &str) -> Res<Vec<Vec<[f64; 3]>>> {
    let read = &|c: &Case| -> Res<Vec<[f64; 3]>> {
        let one = |&(what, _): &(Reading, Option<f64>)| {
            Ok([
                audioproof(&c.path, what)?,
                sox(sox_program, &c.path, what)?,
                ffmpeg(ffmpeg_program, &c.path, what)?,
            ])
        };
        c.readings.iter().map(one).collect()
    };
    std::thread::scope(|s| {
        let threads: Vec<_> = cases
            .iter()
            .map(|c| s.spawn(move || read(c).map_err(|e| e.to_string())))
            .collect();
        threads
            .into_iter()
            .map(|t| Ok(t.join().expect("a reading panicked")?))
            .collect()
    })
}

fn compare(sox_program: &str, ffmpeg_program: &str, folder: &Path) -> Res<bool> {
    println!("audioproof {}", env!("CARGO_PKG_VERSION"));
    let version = first_line(sox_program, "--version")?;
    println!("{}", version.rsplit(": ").next().unwrap_or("").trim());
    println!("{}\n", first_line(ffmpeg_program, "-version")?);
    let (known, chain) = (known_files(folder)?, chain_files(folder)?);
    let mut too_far = vec![];
    println!("| File | Reading | Known answer, dB | audioproof | SoX | ffmpeg |");
    println!("|---|---|---:|---:|---:|---:|");
    for (c, all) in known
        .iter()
        .zip(read_all(&known, sox_program, ffmpeg_program)?)
    {
        for (&(what, want), readings) in c.readings.iter().zip(all) {
            let want = want.ok_or("a file without an answer")?;
            if !row(&[c.name, what.name()], want, &readings, c.limit) {
                too_far.push(format!("{}, {}", c.name, what.name()));
            }
        }
    }
    println!("\n| File | Reading | audioproof, dB | SoX | ffmpeg |");
    println!("|---|---|---:|---:|---:|");
    for (c, all) in chain
        .iter()
        .zip(read_all(&chain, sox_program, ffmpeg_program)?)
    {
        for (&(what, _), [ours, theirs @ ..]) in c.readings.iter().zip(all) {
            if !row(&[c.name, what.name()], ours, &theirs, c.limit) {
                too_far.push(format!("{}, {}", c.name, what.name()));
            }
        }
    }
    println!("\n| File | THD+N by SoX, 5.9 s, dB | lowest of 8 records | highest |");
    println!("|---|---:|---:|---:|");
    for c in known
        .iter()
        .filter(|c| c.path.ends_with("tone-noise.wav"))
        .chain(&chain)
    {
        let whole = sox(sox_program, &c.path, Reading::Thdn)?;
        let (low, high) = records(&c.path)?;
        if !row(&[c.name], whole, &[low, high], LIMIT_RECORD) {
            too_far.push(format!("{}, one record", c.name));
        }
    }
    too_far.extend(loudness(ffmpeg_program, folder)?);
    println!();
    for t in &too_far {
        println!("FAIL: a difference above its limit: {t}");
    }
    if too_far.is_empty() {
        println!(
            "Every difference is within its limit: {LIMIT_SINES} dB for sines, {LIMIT_NOISE} dB with white noise, {LIMIT_CHAIN} dB for the chain, {LIMIT_RECORD} dB for one record, {LIMIT_LOUDNESS} LU for loudness, {LIMIT_RANGE} LU for its range, {LIMIT_PEAK} dB for true peak."
        );
    }
    Ok(too_far.is_empty())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (sox, ffmpeg, folder) = match args.as_slice() {
        [s, f] => (s, f, None),
        [s, f, d] => (s, f, Some(PathBuf::from(d))),
        _ => {
            eprintln!("usage: compare_tools SOX FFMPEG [FOLDER]");
            return ExitCode::from(2);
        }
    };
    let done = || -> Res<bool> {
        let scratch = tempfile::tempdir()?;
        let folder = folder.as_deref().unwrap_or(scratch.path());
        std::fs::create_dir_all(folder)?;
        compare(sox, ffmpeg, folder)
    };
    match done() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

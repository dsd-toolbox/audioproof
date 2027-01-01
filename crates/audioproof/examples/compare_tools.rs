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
use audioproof::filtered;
use audioproof::pcm::PcmStream;
use audioproof::resampler::crosstalk_db;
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
/// CCIR-RMS: ffmpeg gets the curve as the table of ITU-R BS.468-4, which is rounded to 0.1 dB.
const LIMIT_WEIGHTED: f64 = 0.1;
/// The noise of the chain lies in a narrower band, and audioproof's window counts the middle of the stretch more than its ends.
const LIMIT_CHAIN: f64 = 0.1;
/// One record as short as in a report, against the whole stretch.
const LIMIT_RECORD: f64 = 0.6;
/// Loudness: half of what EBU Tech 3341 allows.
const LIMIT_LOUDNESS: f64 = 0.05;
/// White noise behind a filter has the power of this much of its band, Hz: a low-pass that falls from 20 to 24 kHz (a Kaiser window
/// for 100 dB), with the notch at `TONE_HZ` with a Q of 2, the CCIR-RMS weighting, and that with the notch. Sums over the formulas
/// of the filters.
const LOW_PASS_WIDTH: f64 = 21_653.1;
const NOTCH_WIDTH: f64 = LOW_PASS_WIDTH - 769.8;
const CCIR_WIDTH: f64 = 29_564.5;
const CCIR_NOTCH_WIDTH: f64 = 29_042.7;
/// ITU-R BS.468-4, table 1: frequency and response in dB. CCIR-RMS is 5.6 dB lower.
const BS468: [(f64, f64); 21] = [
    (31.5, -29.9),
    (63.0, -23.9),
    (100.0, -19.8),
    (200.0, -13.8),
    (400.0, -7.8),
    (800.0, -1.9),
    (1000.0, 0.0),
    (2000.0, 5.6),
    (3150.0, 9.0),
    (4000.0, 10.5),
    (5000.0, 11.7),
    (6300.0, 12.2),
    (7100.0, 12.0),
    (8000.0, 11.4),
    (9000.0, 10.1),
    (10_000.0, 8.1),
    (12_500.0, 0.0),
    (14_000.0, -5.3),
    (16_000.0, -11.7),
    (20_000.0, -22.2),
    (31_500.0, -42.7),
];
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
    /// What a low-pass and a notch with a Q of 2 leave, against the level behind the low-pass, dB.
    NotchThdn,
    /// Noise with CCIR-RMS weighting, dBFS.
    Ccir,
    /// The same beside the tone, which the notch takes out.
    CcirBesideTone,
    /// 2 and 16 kHz together against 18 kHz, dB.
    Difference,
    /// 7952 and 8034 Hz together against 7993 Hz, dB.
    Modulation,
    /// 997 Hz in the second channel against the first one, dB.
    Crosstalk,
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
            Self::NotchThdn => "THD+N, notch",
            Self::Ccir => "noise, CCIR-RMS",
            Self::CcirBesideTone => "noise beside the tone, CCIR-RMS",
            Self::Difference => "difference-frequency distortion",
            Self::Modulation => "modulation distortion",
            Self::Crosstalk => "crosstalk",
            Self::Offset => "offset",
        }
    }

    /// How many samples are read. The two sidebands beat 82 times a second, and only whole beats have their mean power: 5 s.
    fn len(self) -> usize {
        match self {
            Self::Modulation => 5 * FS as usize,
            _ => LEN,
        }
    }

    /// The largest difference allowed in a file whose other readings have `limit`.
    fn limit(self, limit: f64) -> f64 {
        match self {
            Self::Ccir | Self::CcirBesideTone => limit.max(LIMIT_WEIGHTED),
            _ => limit,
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

/// A sum of sines at whole numbers of Hz, each with its amplitude.
fn tones(all: &[(usize, f64)]) -> Vec<f64> {
    let fs = FS as usize;
    (0..TOTAL)
        .map(|k| {
            let one = |&(hz, a): &(usize, f64)| {
                a * (2.0 * PI * ((hz * k) % fs) as f64 / fs as f64 + 0.3).sin()
            };
            all.iter().map(one).sum()
        })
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

/// The gain of a notch at the tone, Q of 2, for its harmonic `order`.
fn through_notch(order: usize) -> f64 {
    let at = |hz: f64| 2.0 * PI * hz / FS as f64;
    let (zero, hz) = (at(TONE_HZ), at(TONE_HZ * order as f64));
    let off = hz.cos() - zero.cos();
    off.abs() / off.hypot((zero / 4.0).tan() * hz.sin())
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
        let notch = db((h2 * through_notch(2)).hypot(h3 * through_notch(3)) / a);
        case(
            name,
            file,
            LIMIT_SINES,
            x,
            vec![
                (Reading::Level, Some(level)),
                (Reading::Thdn, Some(thdn)),
                (Reading::NotchThdn, Some(notch)),
            ],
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
        vec![
            (Reading::Level, Some(-6.0)),
            (Reading::Thdn, Some(thdn)),
            (
                Reading::NotchThdn,
                Some(dbfs(rms) + share(NOTCH_WIDTH) + 6.0),
            ),
        ],
    )?;
    let rms = 1e-5;
    let mut x = sine(amp(-60.0), 1, 0.0, REPORT, TOTAL);
    add(&mut x, &white(rms, 0x4567_89AB_CDEF_1234));
    case(
        "tone -60 dBFS and white noise",
        "quiet-tone-noise.wav",
        LIMIT_NOISE,
        x,
        vec![(
            Reading::CcirBesideTone,
            Some(dbfs(rms) + share(CCIR_NOTCH_WIDTH)),
        )],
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
                (Reading::Ccir, Some(dbfs(rms) + share(CCIR_WIDTH))),
            ],
        )?;
    }
    for (name, file, below) in [
        (
            "18 and 20 kHz, products -80 and -86 dB",
            "difference-80.wav",
            -80.0,
        ),
        (
            "18 and 20 kHz, products -110 and -116 dB",
            "difference-110.wav",
            -110.0,
        ),
    ] {
        let (a, p, q) = (0.25, amp(below), amp(below - 6.0));
        case(
            name,
            file,
            LIMIT_SINES,
            tones(&[(18_000, a), (20_000, a), (2000, a * p), (16_000, a * q)]),
            vec![(Reading::Difference, Some(db(p.hypot(q))))],
        )?;
    }
    for (name, file, below) in [
        (
            "41 and 7993 Hz, sidebands -80 and -86 dB",
            "modulation-80.wav",
            -80.0,
        ),
        (
            "41 and 7993 Hz, sidebands -110 and -116 dB",
            "modulation-110.wav",
            -110.0,
        ),
    ] {
        let (a, p, q) = (0.1, amp(below), amp(below - 6.0));
        case(
            name,
            file,
            LIMIT_SINES,
            tones(&[(41, 4.0 * a), (7993, a), (7952, a * p), (8034, a * q)]),
            vec![(Reading::Modulation, Some(db(p.hypot(q))))],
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
    let path = folder.join("crosstalk.wav");
    let channels = [tones(&[(997, 0.1)]), tones(&[(997, 1e-6)])];
    write_wav(&path, &channels, FS, Subtype::Float64)?;
    cases.push(Case {
        name: "997 Hz, -100 dB of it in the other channel",
        path,
        limit: LIMIT_SINES,
        readings: vec![(Reading::Crosstalk, Some(-100.0))],
    });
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
    if matches!(what, Reading::Crosstalk) {
        let [driven, other] = [0, 1].map(|c| &x[c][START..START + LEN]);
        return crosstalk_db(driven, other, 997.0, fs).ok_or_else(|| "a silent channel".into());
    }
    let (x, fs) = (&x[0][START..START + what.len()], fs as f64);
    let tone = || an::tone_metrics(x, fs, TONE_HZ, LEN, (20.0, 20_000.0), 9, None);
    // up to eight spectra, averaged, as in a report
    let noise = |lo, hi| an::noise_floor(x, fs, 2 * REPORT, 8, &[(lo, hi)]).0;
    match what {
        Reading::Level => number(&tone()["fundamental_dbfs"]),
        Reading::Thdn => number(&tone()["thdn_db"]),
        Reading::Noise => number(&noise(20.0, 20_000.0)["bands"]["20-20000"]),
        Reading::Ultrasonic => number(&noise(20_000.0, 40_000.0)["bands"]["20000-40000"]),
        Reading::Whole => number(&noise(0.0, 44_100.0)["bands"]["0-44100"]),
        Reading::NotchThdn => Ok(filtered::thdn(x, fs, TONE_HZ)?.ratio_db()),
        Reading::Ccir => Ok(filtered::noise(x, fs, None)?.ccir_rms_dbfs),
        Reading::CcirBesideTone => Ok(filtered::noise(x, fs, Some(TONE_HZ))?.ccir_rms_dbfs),
        Reading::Difference => Ok(filtered::difference_frequency(x, fs)?.sum_db()),
        Reading::Modulation => Ok(filtered::modulation(x, fs)?.sum_db()),
        Reading::Crosstalk => Err("crosstalk needs two channels".into()),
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

/// SoX: `sinc` filters and `stat`. The scale makes `stat` write billionths, as it has six decimals only. It has no CCIR-RMS
/// weighting.
fn sox(program: &str, path: &Path, what: Reading) -> Res<Option<f64>> {
    let meter = |label: &str, filters: &str| -> Res<f64> {
        let len = what.len();
        let effects = format!("{filters} trim {START}s {len}s stat -s 2.147483648");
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
    let wide = "sinc -a 160 -t 4000 -22000";
    let value = match what {
        Reading::Level | Reading::Noise => rms(band)?,
        Reading::Thdn => rms(&format!("{band} {notch}"))? - rms(band)?,
        Reading::NotchThdn => rms(&format!("{wide} bandreject {TONE_HZ:.9} 2q"))? - rms(wide)?,
        Reading::Ultrasonic => rms("sinc -a 160 -t 150 20000-40000")?,
        Reading::Whole => rms("")?,
        Reading::Offset => db(meter("Mean    amplitude:", "")?),
        // nothing but the two products lies below 17 kHz
        Reading::Difference => {
            rms("sinc -a 160 -t 150 1000-17000")? - rms("sinc -a 160 -t 150 17000-19000")?
        }
        Reading::Modulation => {
            let band = "sinc -a 140 -t 40 7900-8086";
            rms(&format!("{band} bandreject 7993 1h"))? - rms(band)?
        }
        Reading::Crosstalk => {
            let band = "sinc -a 160 -t 150 800-1200";
            rms(&format!("remix 2 {band}"))? - rms(&format!("remix 1 {band}"))?
        }
        Reading::Ccir | Reading::CcirBesideTone => return Ok(None),
    };
    Ok(Some(value))
}

/// ffmpeg: a notch, a Butterworth high-pass, a linear-phase FIR filter and `astats`. Its low-pass `asupercut` is not steep enough: from
/// a decoded DSD file it lets so much noise above 20 kHz through that THD+N reads 3.4 dB too high.
fn ffmpeg(program: &str, path: &Path, what: Reading) -> Res<f64> {
    let meter = |label: &str, filters: &str| -> Res<f64> {
        let end = START + what.len();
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
    let wide_notch = format!("bandreject=f={TONE_HZ}:t=q:w=2:r=f64,");
    // the table over octaves, with a smooth curve between its points
    let points: Vec<String> = BS468
        .iter()
        .map(|(hz, gain)| format!("entry({:.6},{:.1})", (hz / 20.0).log2(), gain - 5.6))
        .collect();
    let ccir = format!(
        "firequalizer=gain='cubic_interpolate(log(f/20)/log(2))':gain_entry='{}':delay=0.05:zero_phase=on,",
        points.join(";")
    );
    match what {
        Reading::Level | Reading::Noise => rms(&band),
        Reading::Thdn => Ok(rms(&format!("{notch}{band}"))? - rms(&band)?),
        Reading::NotchThdn => {
            // steep, so it ends where it lets the same noise through
            let wide = pass(0, LOW_PASS_WIDTH as u32);
            Ok(rms(&format!("{wide_notch}{wide}"))? - rms(&wide)?)
        }
        Reading::Ccir => rms(&ccir),
        Reading::CcirBesideTone => rms(&format!("{wide_notch}{ccir}")),
        Reading::Ultrasonic => rms(&pass(20_000, 40_000)),
        Reading::Difference => {
            let rest = "bandreject=f=18000:t=h:w=20:r=f64,bandreject=f=20000:t=h:w=20:r=f64,";
            Ok(rms(&format!("{rest}{}", pass(1000, 17_000)))? - rms(&pass(17_000, 19_000))?)
        }
        Reading::Modulation => {
            // firequalizer calculates with 32 bits, so the loud low tone goes first
            let band = format!("bandreject=f=41:t=h:w=20:r=f64,{}", pass(7700, 8286));
            Ok(rms(&format!("bandreject=f=7993:t=h:w=1:r=f64,{band}"))? - rms(&band)?)
        }
        Reading::Crosstalk => {
            let of = |c: u32| rms(&format!("pan=mono|c0=c{c},{}", pass(800, 1200)));
            Ok(of(1)? - of(0)?)
        }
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
        if !row(&[name, what], answer, &[Some(ours), Some(theirs)], limit) {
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

/// One line of a table, and whether every difference is within the limit; NaN is not. `None`: the program does not read this.
fn row(cells: &[&str], base: f64, readings: &[Option<f64>], limit: f64) -> bool {
    let mut line = format!("| {} | {base:.3} |", cells.join(" | "));
    for v in readings {
        match v {
            Some(v) => line += &format!(" {:+.3} |", v - base),
            None => line += " - |",
        }
    }
    println!("{line}");
    let mut read = readings.iter().flatten();
    read.all(|v| (v - base).abs() <= limit)
}

/// What audioproof, SoX and ffmpeg read from a file.
type Three = [Option<f64>; 3];

/// What the three read from each file, in the order of its readings; the files are read at the same time.
fn read_all(cases: &[Case], sox_program: &str, ffmpeg_program: &str) -> Res<Vec<Vec<Three>>> {
    let read = &|c: &Case| -> Res<Vec<Three>> {
        let one = |&(what, _): &(Reading, Option<f64>)| {
            Ok([
                Some(audioproof(&c.path, what)?),
                sox(sox_program, &c.path, what)?,
                Some(ffmpeg(ffmpeg_program, &c.path, what)?),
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
            if !row(&[c.name, what.name()], want, &readings, what.limit(c.limit)) {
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
            let ours = ours.ok_or("audioproof gives no figure")?;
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
        let whole = sox(sox_program, &c.path, Reading::Thdn)?.ok_or("SoX gives no figure")?;
        let (low, high) = records(&c.path)?;
        if !row(&[c.name], whole, &[Some(low), Some(high)], LIMIT_RECORD) {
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
            "Every difference is within its limit: {LIMIT_SINES} dB for sines, {LIMIT_NOISE} dB with white noise, {LIMIT_WEIGHTED} dB with weighting, {LIMIT_CHAIN} dB for the chain, {LIMIT_RECORD} dB for one record, {LIMIT_LOUDNESS} LU for loudness, {LIMIT_RANGE} LU for its range, {LIMIT_PEAK} dB for true peak."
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

//! `audio-verify --encoder`: a right encoder passes, and each encoder with a planted fault fails.
//!
//! The encoder is in this file. It shares no code with the reader that judges it, and it runs as a program of its own: this test
//! program, started again with the name of the one test that encodes a file, the fault, and the two paths.

use audioproof::control::NoControl;
use audioproof::verify_encoder::{self, EncoderOptions};
use md5::{Digest, Md5};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const ME: &str = env!("CARGO_BIN_EXE_audioproof");
const BLOCK: usize = 4096;

// ------------------------------------------------------------------------------------------------ the encoder

struct Wav {
    rate: u32,
    bits: usize,
    /// `data[channel][sample]`, with `bits` bits.
    data: Vec<Vec<i64>>,
    title: Option<String>,
}

/// `None`: not a form this encoder takes.
fn read_wav(b: &[u8], fault: &str) -> Option<Wav> {
    let u16_at = |b: &[u8], i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |b: &[u8], i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut p, mut fmt, mut audio, mut title) = (12, None, None, None);
    while p + 8 <= b.len() {
        let size = u32_at(b, p + 4)? as usize;
        let body = b.get(p + 8..(p + 8).checked_add(size)?)?;
        match &b[p..p + 4] {
            b"fmt " => fmt = Some(body),
            b"data" => audio = Some(body),
            // the title is the first entry of the list
            b"LIST" if body.get(4..8) == Some(b"INAM") => {
                let n = u32_at(body, 8)? as usize;
                let t = body.get(12..12usize.checked_add(n)?)?;
                title = Some(String::from_utf8(t.to_vec()).ok()?.replace('\0', ""));
            }
            _ => {}
        }
        p += 8 + size + size % 2;
    }
    let (fmt, audio) = (fmt?, audio?);
    let (channels, rate) = (u16_at(fmt, 2)? as usize, u32_at(fmt, 4)?);
    let width = u16_at(fmt, 14)? as usize;
    let (tag, bits) = match u16_at(fmt, 0)? {
        0xFFFE => (u16_at(fmt, 24)?, u16_at(fmt, 18)? as usize),
        tag => (tag, width),
    };
    let known = tag == 1 || (fault == "takes-anything" && tag == 3);
    let known =
        known && [8, 16, 24, 32].contains(&width) && [8, 12, 16, 20, 24, 32].contains(&bits);
    let most = if fault == "takes-anything" {
        1 << 20
    } else {
        (1 << 20) - 1
    };
    if !known || bits > width || !(1..=8).contains(&channels) || !(1..=most).contains(&rate) {
        return None;
    }
    let bytes = width / 8;
    let mut data = vec![vec![]; channels];
    for frame in audio.chunks_exact(bytes * channels) {
        for (c, s) in frame.chunks_exact(bytes).enumerate() {
            let v = s.iter().rev().fold(0i64, |v, x| v << 8 | *x as i64);
            // an offset at 8 bits, two's complement at the others
            let v = if width == 8 {
                v - 128
            } else {
                v << (64 - width) >> (64 - width)
            };
            data[c].push(v >> (width - bits));
        }
    }
    Some(Wav {
        rate,
        bits,
        data,
        title,
    })
}

/// A checksum bit by bit, `n` bits long.
fn crc(b: &[u8], n: u32, polynomial: u32) -> u32 {
    b.iter().fold(0, |c, x| {
        (0..8).fold(c ^ (*x as u32) << (n - 8), |c, _| {
            let c = c << 1;
            if c >> n != 0 {
                c ^ (1 << n | polynomial)
            } else {
                c
            }
        })
    })
}

/// Samples as they are, without a prediction. `None`: refused.
fn encode(wav: &[u8], fault: &str) -> Option<Vec<u8>> {
    let mut w = read_wav(wav, fault)?;
    let n = w.data[0].len();
    if fault == "refuses-32-bits" && w.bits == 32 {
        return None;
    }
    let change_last = |data: &mut Vec<Vec<i64>>| {
        if let Some(v) = data.last_mut().unwrap().last_mut() {
            *v ^= 1;
        }
    };
    match fault {
        // the MD5 is then the one of the wrong samples
        "last-sample" => change_last(&mut w.data),
        "swapped-channels" => w.data.reverse(),
        "lost-short-block" if n > BLOCK => {
            let whole = n - n % BLOCK;
            w.data.iter_mut().for_each(|c| c.truncate(whole));
        }
        "24-bits-cut-to-16" if w.bits == 24 => {
            w.bits = 16;
            w.data.iter_mut().flatten().for_each(|v| *v >>= 8);
        }
        "wrong-rate" => w.rate = w.rate % 1_000_000 + 1,
        _ => {}
    }
    let (n, channels, bytes) = (w.data[0].len(), w.data.len(), w.bits.div_ceil(8));
    let mut sum = Md5::new();
    for i in 0..n {
        for c in &w.data {
            sum.update(&c[i].to_le_bytes()[..bytes]);
        }
    }
    let mut sum: [u8; 16] = sum.finalize().into();
    match fault {
        "wrong-md5" => sum[15] ^= 1,
        "no-md5" => sum = [0; 16],
        "last-sample-md5-of-the-input" => change_last(&mut w.data),
        _ => {}
    }

    let (mut audio, mut points) = (vec![], vec![]);
    let (mut shortest, mut longest) = (usize::MAX, 0);
    for (k, start) in (0..n).step_by(BLOCK).enumerate() {
        let block = BLOCK.min(n - start);
        let size_code = match w.bits {
            8 => 1u8,
            12 => 2,
            16 => 4,
            20 => 5,
            24 => 6,
            _ => 7,
        };
        let whole_hz = w.rate <= 0xFFFF;
        let number = k as u8 + (fault == "wrong-frame-number" && k == 1) as u8;
        assert!(number < 0x80, "one byte holds the number");
        let mut f = vec![0xFF, 0xF8, 0x70 | if whole_hz { 13 } else { 0 }];
        f.extend([(channels as u8 - 1) << 4 | size_code << 1, number]);
        f.extend((block as u16 - 1).to_be_bytes());
        if whole_hz {
            f.extend((w.rate as u16).to_be_bytes());
        }
        f.push(crc(&f, 8, 0x07) as u8);
        let (mut waiting, mut have) = (0u64, 0);
        for c in &w.data {
            // the header of a subframe with plain samples, then the samples
            let mask = (1u64 << w.bits) - 1;
            let plain = c[start..start + block]
                .iter()
                .map(|v| (*v as u64 & mask, w.bits));
            for (v, bits) in std::iter::once((0x02, 8)).chain(plain) {
                waiting = waiting << bits | v;
                have += bits;
                while have >= 8 {
                    have -= 8;
                    f.push((waiting >> have) as u8);
                }
                waiting &= (1 << have) - 1;
            }
        }
        if have > 0 {
            f.push((waiting << (8 - have)) as u8);
        }
        let end = crc(&f, 16, 0x8005) as u16 ^ (fault == "wrong-checksum" && k == 1) as u16;
        f.extend(end.to_be_bytes());
        let wrong = (fault == "wrong-seek-point" && k == 1) as u64;
        points.extend((start as u64).to_be_bytes());
        points.extend((audio.len() as u64 + wrong).to_be_bytes());
        points.extend((block as u16).to_be_bytes());
        shortest = shortest.min(f.len());
        longest = longest.max(f.len());
        audio.extend(f);
    }

    let mut info = vec![];
    info.extend((BLOCK as u16).to_be_bytes());
    info.extend((BLOCK as u16).to_be_bytes());
    info.extend(&(if n == 0 { 0 } else { shortest as u32 }).to_be_bytes()[1..]);
    info.extend(&(longest as u32).to_be_bytes()[1..]);
    let total = n as u64 + (fault == "wrong-length") as u64;
    let fields = (w.rate as u64) << 44 | (channels as u64 - 1) << 41 | (w.bits as u64 - 1) << 36;
    info.extend((fields | total).to_be_bytes());
    info.extend(sum);
    let mut tags = vec![];
    let mut text = |t: &str| {
        tags.extend((t.len() as u32).to_le_bytes());
        tags.extend(t.as_bytes());
    };
    text("test encoder");
    let title = w.title.map(|t| {
        let cut = (fault == "cut-tag") as usize;
        format!("TITLE={}", &t[..t.len() - cut])
    });
    // the number of fields stands between the two texts
    let mut fields = (title.is_some() as u32).to_le_bytes().to_vec();
    if let Some(t) = title {
        fields.extend((t.len() as u32).to_le_bytes());
        fields.extend(t.as_bytes());
    }
    tags.extend(fields);
    let mut out = b"fLaC".to_vec();
    for (kind, block) in [(0u8, info), (3, points), (0x84, tags)] {
        out.push(kind);
        out.extend(&(block.len() as u32).to_be_bytes()[1..]);
        out.extend(block);
    }
    out.extend(audio);
    Some(out)
}

/// Not a test: the encoder, when this program is started by [`check`].
#[test]
#[ignore = "started by the other tests"]
fn encoder() {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a.starts_with("fault="));
    let Some([fault, input, output]) = at.and_then(|i| args.get(i..i + 3)) else {
        return; // `cargo test -- --ignored`
    };
    let fault = &fault["fault=".len()..];
    let wav = std::fs::read(input).unwrap();
    // one file only: 44 bytes and one sample of 8 bits
    let one_sample = wav.len() == 46 && wav[34] == 8;
    match fault {
        "crash" if one_sample => std::process::abort(),
        "hang" if one_sample => std::thread::sleep(Duration::from_secs(600)),
        "writes-nothing" if one_sample => std::process::exit(0),
        "refuses-everything" => std::process::exit(1),
        _ => {}
    }
    match encode(&wav, fault) {
        Some(b) => std::fs::write(output, b).unwrap(),
        None => std::process::exit(1),
    }
}

// ------------------------------------------------------------------------------------------------ the tests

fn command(fault: &str) -> String {
    let me = std::env::current_exe().unwrap();
    let me = me.display();
    format!("'{me}' --exact encoder --ignored fault={fault} {{input}} {{output}}")
}

fn options(out: &Path, fault: &str) -> EncoderOptions {
    EncoderOptions {
        command: command(fault),
        out: out.to_path_buf(),
        corpus: None,
        fuzz: 0,
        seed: 0,
        corrupt_per_file: 0,
        timeout: Duration::from_secs(60),
        flac: None,
        level: 5,
    }
}

fn check(fault: &str) -> Value {
    let d = tempfile::tempdir().unwrap();
    verify_encoder::run(&options(d.path(), fault), &NoControl).unwrap()
}

/// The names of the failed cases and the kinds of their faults.
fn failed(r: &Value) -> (BTreeSet<&str>, BTreeSet<&str>) {
    let all = |k: &str| {
        let list = r["failures"].as_array().unwrap();
        list.iter().map(|f| f[k].as_str().unwrap()).collect()
    };
    (all("case"), all("kind"))
}

/// The check fails with this kind of fault alone; the names of the cases.
fn fails(fault: &str, kind: &str) -> BTreeSet<String> {
    let r = check(fault);
    assert_eq!(r["result"], "fail", "{fault}: {r}");
    let (cases, kinds) = failed(&r);
    assert_eq!(kinds, BTreeSet::from([kind]), "{fault}: {r}");
    cases.into_iter().map(String::from).collect()
}

#[test]
fn a_right_encoder_passes() {
    let d = tempfile::tempdir().unwrap();
    let mut opts = options(d.path(), "none");
    (opts.fuzz, opts.corrupt_per_file) = (40, 8);
    let r = verify_encoder::run(&opts, &NoControl).unwrap();
    assert_eq!(r["result"], "pass", "{r}");
    assert_eq!((&r["failed"], &r["refused"]), (&0.into(), &0.into()), "{r}");
    assert_eq!(r["passed"], r["cases"]);
    // three files cannot be held by FLAC, and all the others are right
    let files = verify_encoder::inputs().len();
    assert_eq!(r["files_right"], files - 3);
    let count = |k: &str| r[k].as_u64().unwrap() as usize;
    let damaged = 40 + 4 * (8 + 6);
    assert_eq!(count("damaged_encoded") + count("damaged_refused"), damaged);
    assert_eq!(count("cases"), files + damaged);
    assert!(count("damaged_refused") > 20, "{r}");
    // the seek table is empty for no samples and for them alone; every file has tags or a tag block without a field
    assert_eq!(count("with_seek_points"), files - 3 - 6);
    assert_eq!(count("with_tags"), 3);
    // the encoder leaves rates above 65535 Hz to the file header
    let rules = r["streamable_subset"]["rules_not_kept"]
        .as_object()
        .unwrap();
    let names: Vec<&String> = rules.keys().collect();
    assert_eq!(names, ["a frame does not state the sample rate"]);
    let text = verify_encoder::table(&r);
    assert!(text.contains("audio-verify: pass:"), "{text}");
    assert!(d.path().join("report.json").is_file());
}

#[test]
fn a_wrong_sample_in_the_last_block_is_found() {
    let cases = fails("last-sample", "samples");
    // every file with a sample in it has a wrong one
    let files = verify_encoder::inputs().len();
    assert!(cases.len() == (files - 3 - 6).min(100), "{cases:?}");
    let d = tempfile::tempdir().unwrap();
    let opts = options(d.path(), "last-sample");
    let r = verify_encoder::run(&opts, &NoControl).unwrap();
    let detail = r["failures"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("channel 0, sample 10006: got"), "{detail}");
    assert!(detail.contains("(1 samples differ)"), "{detail}");
    // the input and what the encoder made of it are kept
    for k in ["input", "output"] {
        let name = r["failures"][0][k].as_str().unwrap();
        assert!(d.path().join(name).is_file(), "{name}");
    }
}

#[test]
fn a_wrong_sample_beside_the_right_md5_is_found_twice() {
    let r = check("last-sample-md5-of-the-input");
    let f = &r["failures"][0];
    assert_eq!(f["kind"], "samples");
    let detail = f["detail"].as_str().unwrap();
    assert!(detail.contains("the MD5 in the header is not"), "{detail}");
}

#[test]
fn a_wrong_or_missing_md5_is_found() {
    for fault in ["wrong-md5", "no-md5"] {
        assert_eq!(fails(fault, "md5").len(), 100);
    }
}

#[test]
fn swapped_channels_are_found() {
    let cases = fails("swapped-channels", "samples");
    for name in [
        "stereo-16bit-tones",
        "stereo-32bit-opposite-extremes",
        "7-channels-24bit",
    ] {
        assert!(cases.contains(name), "{name}");
    }
    // nothing to see where there is one channel, or two equal ones
    let same = |c: &String| c.starts_with("mono") || c.contains("equal-channels");
    assert!(!cases.iter().any(same), "{cases:?}");
}

#[test]
fn a_lost_short_block_is_found() {
    let cases = fails("lost-short-block", "samples");
    assert!(cases.contains("mono-8bit-silence"), "{cases:?}");
    assert!(cases.contains("mono-16bit-4097-samples"));
    assert!(!cases.contains("mono-16bit-65536-samples"));
}

#[test]
fn samples_cut_to_16_bits_are_found() {
    let r = check("24-bits-cut-to-16");
    let (cases, _) = failed(&r);
    assert_eq!(r["result"], "fail");
    assert!(cases.iter().all(|c| c.contains("24bit")), "{cases:?}");
    // silence too: the header is not true
    let expected = verify_encoder::inputs();
    let expected = expected.iter().filter(|i| i.name.contains("24bit")).count();
    assert_eq!(cases.len(), expected);
}

#[test]
fn an_untrue_header_and_broken_frames_are_found() {
    fails("wrong-rate", "header");
    fails("wrong-length", "header");
    fails("wrong-frame-number", "frames");
    fails("wrong-checksum", "unreadable");
}

#[test]
fn wrong_seek_points_and_tags_are_found() {
    let cases = fails("wrong-seek-point", "seek-points");
    assert!(cases.contains("mono-16bit-4097-samples"), "{cases:?}");
    assert!(!cases.contains("mono-16bit-4096-samples"), "{cases:?}");
    assert_eq!(fails("cut-tag", "tags").len(), 3);
}

#[test]
fn what_flac_cannot_hold_has_to_be_refused() {
    let cases = fails("takes-anything", "not-refused");
    let expected = ["float-samples", "rate-1048576"].map(String::from);
    assert_eq!(cases, BTreeSet::from(expected));
}

#[test]
fn a_crash_a_hang_and_a_missing_file_are_found() {
    let one = BTreeSet::from(["mono-8bit-one-sample".to_string()]);
    assert_eq!(fails("crash", "crash"), one);
    assert_eq!(fails("writes-nothing", "no-output"), one);
    let d = tempfile::tempdir().unwrap();
    let mut opts = options(d.path(), "hang");
    opts.timeout = Duration::from_secs(10);
    let r = verify_encoder::run(&opts, &NoControl).unwrap();
    let detail = r["failures"][0]["detail"].as_str().unwrap();
    assert!(detail.contains("no result within"), "{r}");
    assert_eq!(r["failed"], 1);
}

#[test]
fn refusing_is_counted_and_allowed_but_not_for_everything() {
    let r = check("refuses-32-bits");
    assert_eq!(
        (&r["result"], &r["failed"]),
        (&"pass".into(), &0.into()),
        "{r}"
    );
    assert_eq!(r["refused"], 15);
    let text = verify_encoder::table(&r);
    assert!(
        text.contains("Refused, which is allowed: mono-32bit-tone,"),
        "{text}"
    );
    let r = check("refuses-everything");
    assert_eq!(
        (&r["result"], &r["files_right"]),
        (&"fail".into(), &0.into()),
        "{r}"
    );
}

#[test]
fn the_files_of_a_folder_are_checked_too() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path().join("corpus");
    std::fs::create_dir(&folder).unwrap();
    let mut opts = options(&d.path().join("out"), "none");
    opts.corpus = Some(folder.clone());
    let none = verify_encoder::run(&opts, &NoControl).unwrap_err();
    assert!(none.to_string().contains("no .wav file"), "{none}");
    let files = verify_encoder::inputs();
    std::fs::write(folder.join("one.wav"), &files[0].wav).unwrap();
    let r = verify_encoder::run(&opts, &NoControl).unwrap();
    assert_eq!(r["files_right"], files.len() - 3 + 1);
    // without the official program there is nothing to compare with
    assert_eq!(r["comparison"].is_null(), r["second_reader"].is_null());
    // a file that is no WAV file is a fault of the folder: nothing is judged
    std::fs::write(folder.join("two.wav"), b"no sound").unwrap();
    let e = verify_encoder::run(&opts, &NoControl).unwrap_err();
    assert!(
        e.to_string()
            .contains("two.wav: the file is not a WAV file"),
        "{e}"
    );
}

#[test]
fn the_command_line_ends_with_the_status_of_the_check() {
    let d = tempfile::tempdir().unwrap();
    let run = |command: &str, more: &[&str]| {
        let o = Command::new(ME)
            .args(["audio-verify", "--encoder", "--command", command])
            .args(["--fuzz", "4", "--corrupt-per-file", "1", "-o"])
            .arg(d.path())
            .args(more)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        (o.status.code(), text)
    };
    let (code, text) = run(&command("none"), &[]);
    assert_eq!(code, Some(0), "{text}");
    let (code, text) = run(&command("cut-tag"), &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("FAIL tags: tags-before-the-audio: TITLE is"),
        "{text}"
    );
    assert_eq!(run("encoder {input}", &[]).0, Some(2));
    assert_eq!(run("/nonexistent/encoder {input} {output}", &[]).0, Some(2));
    // a second reader that was asked for has to be the official program
    let none = run(&command("none"), &["--flac", "/nonexistent/flac"]);
    assert_eq!(none.0, Some(2));
    assert_eq!(run(&command("none"), &["--level", "9"]).0, Some(2));
}

/// The second reader is asked, and its word counts. A shell script stands in for the official program.
#[cfg(unix)]
#[test]
fn the_second_reader_has_a_say() {
    let d = tempfile::tempdir().unwrap();
    let check = |name: &str, version: &str, decode: &str| {
        let script = d.path().join(name);
        let version = format!("if [ \"$1\" = --version ]; then echo '{version}'; exit; fi");
        std::fs::write(&script, format!("{version}\n{decode}\n")).unwrap();
        let mut opts = options(&d.path().join("out"), "none");
        opts.flac = Some(format!("sh '{}'", script.display()));
        verify_encoder::run(&opts, &NoControl)
    };
    let r = check("refuses", "flac 1.5.0", "exit 1").unwrap();
    assert_eq!(r["second_reader"], "flac 1.5.0");
    assert_eq!(failed(&r).1, BTreeSet::from(["second-reader"]), "{r}");
    // arguments: -d -s -f -o OUTPUT INPUT. The built-in reader refuses a file without samples, and reads all others.
    let good = format!("'{ME}' flac-decode \"$6\" \"$5\"");
    let r = check("reads", "flac 1.4.0", &good).unwrap();
    assert_eq!(r["failed"], 6, "{r}");
    assert!(
        failed(&r).0.iter().all(|c| c.ends_with("zero-samples")),
        "{r}"
    );
    // one wrong byte at the end of what it reads
    let wrong =
        format!("{good} && printf '\\125' | dd of=\"$5\" bs=1 seek=44 conv=notrunc 2>/dev/null");
    let r = check("reads-wrongly", "flac 1.4.0", &wrong).unwrap();
    assert!(r["failed"].as_u64().unwrap() > 90, "{r}");
    for (version, what) in [("flac 1.3.4", "too old"), ("cat 9.1", "not the official")] {
        let e = check("version", version, "exit 1").unwrap_err().to_string();
        assert!(e.contains(what), "{e}");
    }
}

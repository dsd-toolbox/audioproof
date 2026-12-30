//! Bad converters through every command that takes one. The rule: a converter that does its work wrongly never ends with status 0,
//! and never crashes the program. A new command, or a new way to pass a converter in, belongs into this table.
//!
//! The converter is this test program itself: started with the name of [`bad_converter`] it reads and writes the files it is given.
//! So it needs no shell and runs on every system.
#![cfg(feature = "cli")]

use audioproof::control::NoControl;
use audioproof::device::{Device, DsdOut, ReferenceDevice, Work};
use audioproof::dsd::{DsdFile, Kind};
use audioproof::pcm::PcmStream;
use audioproof::wav::{write_wav, Subtype};
use std::path::Path;
use std::process::Command;

/// `good` first: it proves that the rest fails for its fault and not for the way it is called.
const KINDS: [&str; 10] = [
    "good",
    "delayed",
    "silent",
    "half",
    "quieter",
    "wrongrate",
    "mono",
    "short",
    "crashing",
    "hanging",
];

/// What the fault does to the PCM on its way: `None` when it writes nothing at all.
fn spoil(kind: &str, mut x: Vec<Vec<f64>>, rate: u32, float: bool) -> Option<Vec<Vec<f64>>> {
    match kind {
        "silent" => x.iter_mut().for_each(|c| c.fill(0.0)),
        "half" => x.iter_mut().flatten().for_each(|v| *v *= 0.5),
        // noise of its own at -100 dBFS, and then all of it turned down by 12 dB, so that the noise looks 12 dB better
        "quieter" => {
            let mut rng = audioproof::rng::Pcg64::seed(17);
            x.iter_mut()
                .flatten()
                .for_each(|v| *v = 0.25 * (*v + (rng.random() - 0.5) * 3.5e-5));
        }
        // the second channel is lost; a mono file is lost altogether
        "mono" => x.truncate(x.len() / 2),
        "short" => x.iter_mut().for_each(|c| c.truncate(c.len() / 20)),
        // 5 ms: a legitimate converter does that
        "delayed" => x.iter_mut().for_each(|c| {
            c.splice(0..0, vec![0.0; rate as usize / 200]);
        }),
        // no fault: a converter that reads whole numbers only
        "nofloat" if float => std::process::exit(5),
        // no fault: a converter that refuses one channel
        "stereoonly" if x.len() == 1 => std::process::exit(4),
        // no fault: a converter that reads the format of a CD only
        "cdonly" if x.len() != 2 || rate != 44_100 => std::process::exit(4),
        "crashing" => std::process::exit(3),
        // the status a shell or a container gives for a program the kernel killed
        "killed" => std::process::exit(137),
        // killed after logging its input, so tests can prove it is not started again with other inputs
        "killed_counted" => {
            use std::io::Write;
            let log = std::env::var("BAD_CONVERTER_LOG").unwrap();
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .unwrap();
            writeln!(f, "{} channel(s)", x.len()).unwrap();
            std::process::exit(137)
        }
        // hangs, and leaves a line in the file it is told about, so that its runs can be counted
        "counted" => {
            use std::io::Write;
            let log = std::env::var("BAD_CONVERTER_LOG").unwrap();
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .unwrap();
            writeln!(f, "{} channel(s)", x.len()).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(600))
        }
        "hanging" => std::thread::sleep(std::time::Duration::from_secs(600)),
        _ => {}
    }
    (!x.is_empty()).then_some(x)
}

/// The converter. Its arguments: `bad_converter FAULT INPUT OUTPUT RATE`; as a plain test it does nothing.
#[test]
fn bad_converter() {
    let a: Vec<String> = std::env::args()
        .skip_while(|v| v != "bad_converter")
        .collect();
    let [_, kind, input, output, rate] = &a[..] else {
        return;
    };
    let (input, output) = (Path::new(input), Path::new(output));
    let rate: u32 = rate.parse().unwrap();
    let mut work = Work::new(None).unwrap();
    let (x, fs) = if input.extension().is_some_and(|e| e == "wav") {
        PcmStream::open(input).unwrap().read_all().unwrap()
    } else {
        let d = DsdOut::borrow(DsdFile::open(input).unwrap());
        let x = (0..d.channels())
            .map(|c| d.decode(c, 88_200, 20_000.0, &NoControl).unwrap())
            .collect();
        (x, 88_200)
    };
    // the format field of a WAV header: 3 is floating point
    let float = std::fs::read(input).unwrap().get(20) == Some(&3);
    let Some(mut x) = spoil(kind, x, fs, float) else {
        return;
    };
    if kind == "at48" {
        // no fault: a decoder with 48 kHz output
        let y: Vec<_> = x
            .iter()
            .map(|c| audioproof::decode::to_rate(c, fs, 48_000, 20_000.0).unwrap())
            .collect();
        write_wav(output, &y, 48_000, Subtype::Float64).unwrap();
    } else if output.extension().is_some_and(|e| e == "wav") {
        // a rate converter is told the rate to write; a decoder is not
        let (x, fs) = match rate {
            0 => (x, fs),
            r => (
                x.iter()
                    .map(|c| audioproof::decode::to_rate(c, fs, r, 20_000.0).unwrap())
                    .collect(),
                r,
            ),
        };
        // for PCM the wrong rate is a wrong header
        let fs = if kind == "wrongrate" { fs / 2 } else { fs };
        write_wav(output, &x, fs, Subtype::Float64).unwrap();
    } else {
        // The built-in modulator does not recover from a full-scale burst; a real one has a limiter for that, and so has this one.
        // It turns everything within 1 ms of a peak down: cutting the peaks alone left edges that kept the modulator overloaded
        // for some inputs, depending on their last digit.
        let near = fs as usize / 1000;
        let mut first = None;
        for c in x.iter_mut() {
            let peaks: Vec<usize> = (0..c.len()).filter(|&i| c[i].abs() > 0.72).collect();
            first = first.or(peaks.first().copied());
            let mut done = 0;
            for i in peaks {
                let end = (i + near + 1).min(c.len());
                for v in &mut c[i.saturating_sub(near).max(done)..end] {
                    *v *= 0.1;
                }
                done = end;
            }
        }
        let rate = if kind == "wrongrate" { rate / 2 } else { rate };
        let d = ReferenceDevice::new(rate)
            .pcm_to_dsd(&x, fs, "o", &mut work, &NoControl)
            .unwrap();
        if let (Some(first), "latching") = (first, kind.as_str()) {
            // from the first loud sample on it stands still at full output
            let from = first * (rate / fs) as usize;
            let mut bits = d.bits(0, 0, d.samples()).unwrap();
            bits[from..].fill(1);
            audioproof::dsd::write_file(output, Kind::Dsf, &[bits], rate).unwrap();
            return;
        }
        d.write_to(output, Kind::Dsf, &NoControl).unwrap();
    }
}

fn converter(kind: &str, rate: &str) -> String {
    let me = std::env::current_exe().unwrap();
    // single quotes: backslashes of Windows stay as they are
    format!(
        "'{}' --exact bad_converter {kind} {{input}} {{output}} {rate}",
        me.display()
    )
}

fn run(args: &[String]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .args(args)
        .output()
        .unwrap();
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// Every command with every converter; `argv` makes the arguments from the converter's command line and a folder for results.
fn table(
    name: &str,
    rate: &str,
    passes: &[&str],
    argv: &(dyn Fn(&str, &Path) -> Vec<String> + Sync),
) {
    let one = |kind: &str| -> Option<String> {
        let dir = tempfile::tempdir().unwrap();
        let mut args = argv(&converter(kind, rate), dir.path());
        let limit = if kind == "hanging" { "2" } else { "600" };
        args.extend(["--timeout".into(), limit.into()]);
        let (code, err) = run(&args);
        let text: Vec<char> = err.trim().chars().collect();
        let tail: String = text[text.len().saturating_sub(300)..].iter().collect();
        println!("{name}, {kind}: {code:?}: {tail}");
        let want = if passes.contains(&kind) { 0 } else { 1 };
        (code != Some(want) || err.contains("panicked"))
            .then(|| format!("{name}, {kind}: status {code:?}, {want} expected: {tail}"))
    };
    let mut wrong = vec![];
    // three at a time: all ten at once would need much memory, one by one takes long
    for some in KINDS.chunks(3) {
        std::thread::scope(|s| {
            let jobs: Vec<_> = some.iter().map(|kind| s.spawn(|| one(kind))).collect();
            wrong.extend(jobs.into_iter().filter_map(|j| j.join().unwrap()));
        });
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| s.to_string()).collect()
}

/// `measure` and `quick` describe a device, so a lower level is a figure there and no fault: `gate` and `modcheck` judge it.
const DESCRIBED: [&str; 4] = ["good", "delayed", "half", "quieter"];

#[test]
fn measure_class_a() {
    table("measure A", "0", &DESCRIBED, &|cmd, dir| {
        let out = dir.join("r.json");
        let a = [
            "measure",
            "--device",
            cmd,
            "--class",
            "A",
            "--profile",
            "tiny",
            "--only",
            "levels,noise,crosstalk,polarity,overload",
            "--out",
        ];
        [words(&a), words(&[out.to_str().unwrap()])].concat()
    });
}

#[test]
fn quick() {
    table("quick", "0", &DESCRIBED, &|cmd, dir| {
        let a = [
            "quick",
            "x",
            "--command",
            cmd,
            "--profile",
            "tiny",
            "--out",
            dir.to_str().unwrap(),
        ];
        words(&a)
    });
}

#[test]
fn measure_class_b() {
    table("measure B", "{rate}", &DESCRIBED, &|cmd, dir| {
        let out = dir.join("r.json");
        let a = [
            "measure",
            "--device",
            cmd,
            "--class",
            "B",
            "--profile",
            "tiny",
            "--only",
            "levels,noise,crosstalk,polarity,overload",
            "--rate",
            "5644800",
            "--out",
        ];
        [words(&a), words(&[out.to_str().unwrap()])].concat()
    });
}

#[test]
fn measure_class_c() {
    table("measure C", "{rate}", &DESCRIBED, &|cmd, dir| {
        let out = dir.join("r.json");
        let a = [
            "measure",
            "--device",
            cmd,
            "--class",
            "C",
            "--target-rate",
            "5644800",
            "--profile",
            "tiny",
            "--only",
            "levels,noise,crosstalk",
            "--out",
        ];
        [words(&a), words(&[out.to_str().unwrap()])].concat()
    });
}

#[test]
fn run_a_suite() {
    table("run", "{rate}", &DESCRIBED, &|cmd, dir| {
        let suite = dir.join("s.toml");
        let text = format!("[suite]\nprofile = 'tiny'\n[[device]]\nname = 'x'\nclass = 'B'\ndsd_rate = 5644800\ncommand = '''{cmd}'''\n");
        std::fs::write(&suite, text).unwrap();
        let a = [
            "run",
            suite.to_str().unwrap(),
            "--only",
            "levels,noise,crosstalk",
            "--out",
            dir.to_str().unwrap(),
        ];
        words(&a)
    });
}

/// The delayed one fails nothing here: `modcheck` reads the delay and allows up to 0.3 s.
#[test]
fn modcheck() {
    table("modcheck", "{rate}", &["good", "delayed"], &|cmd, dir| {
        let a = [
            "modcheck",
            "--command",
            cmd,
            "--rates",
            "512",
            "--no-floor",
            "--out",
            dir.to_str().unwrap(),
        ];
        words(&a)
    });
}

/// The multitone cannot be measured at 48 kHz. Asked for by name, that is status 1, also when another test of the list did run;
/// in a whole profile it is named in the result and no fault.
#[test]
fn a_test_asked_for_by_name_has_to_run() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("r.json");
    let measure = |more: &[&str]| {
        let cmd = converter("at48", "0");
        let args = [
            "measure",
            "--device",
            &cmd,
            "--class",
            "A",
            "--profile",
            "tiny",
            "--out",
            out.to_str().unwrap(),
        ];
        run(&[words(&args), words(more)].concat())
    };
    let (code, err) = measure(&["--only", "levels,multitone"]);
    assert!(
        code == Some(1) && err.contains("not on the 44.1 kHz grid"),
        "{code:?} {err}"
    );
    let (code, err) = measure(&["--only", "levels"]);
    assert_eq!(code, Some(0), "{err}");
    let (code, err) = measure(&[]);
    assert_eq!(code, Some(0), "{err}");
}

/// A modulator that latches at full scale: status 1, and the fault in the first line and at the top of the file. One that reads no
/// floating point has no fault: the signals above full scale are named as not measured.
#[test]
fn the_stress_test_names_a_modulator_that_latches() {
    let dir = tempfile::tempdir().unwrap();
    let measure = |kind: &str| {
        let out = dir.path().join(format!("{kind}.json"));
        let args = [
            "measure",
            "--device",
            &converter(kind, "{rate}"),
            "--class",
            "B",
            "--profile",
            "tiny",
            "--json",
            "--only",
            "stress",
            "--out",
            out.to_str().unwrap(),
        ];
        let (code, err) = run(&words(&args));
        let said: Vec<String> = err
            .lines()
            .filter(|l| !l.starts_with('{'))
            .map(String::from)
            .collect();
        (code, said, std::fs::read_to_string(&out).unwrap())
    };
    let (code, said, file) = measure("latching");
    assert_eq!(code, Some(1), "{said:?}");
    assert!(
        said[0].starts_with("FAIL ") && said[0].contains("stands still"),
        "{said:?}"
    );
    assert!(said.iter().any(|l| l.contains("does not come back")));
    assert!(file.starts_with("{\n  \"FAIL\": ["), "{}", &file[..80]);
    let (code, said, _) = measure("good");
    assert!(code == Some(0) && said.is_empty(), "{code:?} {said:?}");
    let (code, said, file) = measure("nofloat");
    assert!(code == Some(0) && said.is_empty(), "{code:?} {said:?}");
    let r: serde_json::Value = serde_json::from_str(&file).unwrap();
    let s = &r["metrics"]["stress"];
    assert_eq!(s["rows"].as_array().unwrap().len(), 6);
    let why = s["not_measured"][0]["why"].as_str().unwrap();
    assert!(why.contains("floating-point"), "{why}");
}

/// The matrix describes a device as `measure` does: half the level is a figure in the table. The other tools are left out here.
#[test]
fn matrix() {
    for (option, rate) in [("--decoder", "0"), ("--modulator", "2822400")] {
        table(&format!("matrix {option}"), rate, &DESCRIBED, &|cmd, _| {
            words(&[
                "matrix",
                option,
                &format!("x={cmd}"),
                "--without",
                "sox,ffmpeg",
            ])
        });
    }
}

/// A converter that refuses the input of the matrix is told from a broken one, and the options that are named measure it.
#[test]
fn matrix_with_the_input_a_converter_takes() {
    let dir = tempfile::tempdir().unwrap();
    let json = dir.path().join("m.json");
    let go = |option: &str, kind: &str, rate: &str, more: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(["matrix", option, &format!("x={}", converter(kind, rate))])
            .args(["--without", "sox,ffmpeg", "--out"])
            .arg(&json)
            .args(more)
            .output()
            .unwrap();
        let text = String::from_utf8(o.stdout).unwrap();
        println!("{text}{}", String::from_utf8_lossy(&o.stderr));
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
        (o.status.code(), text, v)
    };
    for (option, kind, rate, said, more) in [
        (
            "--modulator",
            "cdonly",
            "2822400",
            "does not take mono PCM at 88200 Hz, but it takes stereo PCM at 44100 Hz: measure it with --in-rate 44100 --channels 2.",
            &["--in-rate", "44100", "--channels", "2"][..],
        ),
        (
            "--decoder",
            "stereoonly",
            "0",
            "does not take mono DSD, but it takes stereo DSD: measure it with --channels 2.",
            &["--channels", "2"][..],
        ),
    ] {
        let (code, text, _) = go(option, kind, rate, &[]);
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains(said), "{text}");
        let (code, text, v) = go(option, kind, rate, more);
        assert_eq!(code, Some(0), "{text}");
        assert_eq!(v["input"]["channels"], 2);
        let rows = v["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["device"] == "x"), "{v}");
        for r in rows {
            // the converters here do nothing to the level
            assert!(r["gain_db"].as_f64().unwrap().abs() < 0.01, "{r}");
            assert!(r["sinad_db"].as_f64().unwrap() > 90.0, "{r}");
        }
    }
    let (code, text, _) = go("--modulator", "crashing", "2822400", &[]);
    assert_eq!(code, Some(1));
    let said = "fails with mono PCM at 88200 Hz, and no other input that was tried works";
    assert!(text.contains(said), "{text}");
}

/// A PCM rate converter is described as well: half the level is its gain, and a delay is its delay.
#[test]
fn resampler() {
    table("resampler", "{rate}", &DESCRIBED, &|cmd, _| {
        words(&[
            "resampler",
            "--command",
            cmd,
            "--pairs",
            "96000:48000",
            "44100:88200",
        ])
    });
}

/// Half the level on purpose is no fault, when the command line says so.
#[test]
fn modcheck_with_the_gain_of_the_converter() {
    let dir = tempfile::tempdir().unwrap();
    let args = [
        "modcheck",
        "--command",
        &converter("half", "{rate}"),
        "--rates",
        "512",
        "--no-floor",
        "--gain-db",
        "6.0206",
        "--out",
        dir.path().to_str().unwrap(),
    ];
    let (code, err) = run(&words(&args));
    assert_eq!(code, Some(0), "{err}");
}

/// Known answer for the level at the loop. A converter that halves the level and gets signals 6.0206 dB louder gives its modulator what
/// a converter without attenuation gives it, so it reads the same. With the gain at the output its loop works 6.02 dB lower, and the
/// noise reads 6.02 dB higher.
///
/// The gain is a factor of exactly 2 and both read 64-bit float, so the two modulators get the same samples and have to write the same
/// bits. With 6.0206 dB the samples differ in their last digits. The delay read from the impulse then differs too, and where it rounds to
/// another sample, even digital silence is measured from there: 0.000002 dB, on some processors and not on others.
#[test]
fn modcheck_at_the_loop_reads_like_a_converter_without_attenuation() {
    const TWICE: &str = "6.020599913279624";
    let factor = audioproof::levels::db_to_amp(TWICE.parse().unwrap());
    assert_eq!(factor, 2.0, "the gain of this test has to be exact");
    let measured = |kind: &str, more: &[&str]| -> serde_json::Value {
        let dir = tempfile::tempdir().unwrap();
        let command = converter(kind, "{rate}");
        let mut args = vec!["modcheck", "--command", &command];
        args.extend(["--rates", "64", "--no-floor", "--out"]);
        args.push(dir.path().to_str().unwrap());
        args.extend(more);
        // status 1: no rate that is judged
        let (_, err) = run(&words(&args));
        println!("{kind} {more:?}: {err}");
        let text = std::fs::read_to_string(dir.path().join("modcheck.json")).unwrap();
        let r: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(r["rates"][0]["errors"], serde_json::json!([]));
        r
    };
    let whole = measured("good", &["--input-format", "float64"]);
    let output = measured("half", &["--gain-db", TWICE]);
    let input = measured("half", &["--gain-db", TWICE, "--at-loop"]);
    let signals = whole["rates"][0]["hashes"].as_object().unwrap();
    assert_eq!(signals.len(), 10);
    let bits = |r: &serde_json::Value, tag: &str| -> String {
        let hash = &r["rates"][0]["hashes"][tag]["output"];
        hash.as_str().unwrap().to_string()
    };
    for tag in signals.keys() {
        assert_eq!(bits(&whole, tag), bits(&input, tag), "{tag}");
    }
    let read = |r: &serde_json::Value, key: &str, what: &str| -> f64 {
        let rows = r["rates"][0]["verdict"].as_array().unwrap();
        let row = rows.iter().find(|row| row["key"] == key).unwrap();
        row[what].as_f64().unwrap()
    };
    for (key, level) in [
        ("thdn_0_db", 0.0),
        ("thdn_m20_db", -20.0),
        ("dr_20k_db", -60.0),
        ("thdn_peak_db", 3.0984),
        ("tiny_line_20k_dbfs", -100.0),
    ] {
        for (r, want) in [(&whole, level), (&input, level), (&output, level - 6.0206)] {
            let at = read(r, key, "loop_input_db_sacd");
            assert!((at - want).abs() < 0.01, "{key}: {at} {want}");
        }
    }
    for key in [
        "gain_db",
        "thdn_0_db",
        "thdn_m20_db",
        "dr_20k_db",
        "noise_20k_dbfs",
    ] {
        let (a, b) = (read(&whole, key, "value"), read(&input, key, "value"));
        println!("{key}: {a} {b}, {}", read(&output, key, "value"));
        assert_eq!(a, b, "{key}");
    }
    let lost = |key: &str| read(&output, key, "value") - read(&whole, key, "value");
    // half of nothing is nothing: the same bits, read 6.02 dB higher, but maybe from the next sample on
    assert_eq!(bits(&whole, "silence"), bits(&output, "silence"));
    assert!((lost("noise_20k_dbfs") - 6.0206).abs() < 1e-4);
    assert!(lost("thdn_0_db") > 3.0, "{}", lost("thdn_0_db"));
}

/// The new version of a converter against the built-in decoder's copy of the same file: `--gate` is for two that do the same.
#[test]
fn null_gate() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("s.dsf");
    let mut rng = audioproof::rng::Pcg64::seed(3);
    let x: Vec<Vec<f64>> = (0..2)
        .map(|_| {
            (0..6 * 88_200)
                .map(|_| 0.2 * (rng.random() - 0.5))
                .collect()
        })
        .collect();
    let mut work = Work::new(None).unwrap();
    ReferenceDevice::new(2_822_400)
        .pcm_to_dsd(&x, 88_200, "s", &mut work, &NoControl)
        .unwrap()
        .write_to(&source, Kind::Dsf, &NoControl)
        .unwrap();
    let good = format!("old={}", converter("good", "0"));
    table("null --gate", "0", &["good"], &|cmd, dir| {
        let new = format!("new={cmd}");
        let a = [
            "null",
            source.to_str().unwrap(),
            &good,
            &new,
            "--gate",
            "--max-delay",
            "0.05",
            "--out",
            dir.to_str().unwrap(),
        ];
        words(&a)
    });
}

/// `compare` over eight runs of every converter against the good one.
#[test]
fn compare_judges_what_measure_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let result = |kind: &str, name: &str| {
        let out = dir.path().join(format!("{name}.json"));
        let cmd = converter(kind, "0");
        let limit = if kind == "hanging" { "2" } else { "600" };
        let args = [
            "measure",
            "--device",
            &cmd,
            "--class",
            "A",
            "--profile",
            "tiny",
            "--only",
            "levels",
            "--repeat",
            "8",
            "--timeout",
            limit,
            "--out",
            out.to_str().unwrap(),
        ];
        run(&words(&args));
        out.to_str().unwrap().to_string()
    };
    let old = result("good", "old");
    for some in KINDS.chunks(3) {
        std::thread::scope(|s| {
            for kind in some {
                let (old, result) = (&old, &result);
                s.spawn(move || {
                    let (code, err) = run(&words(&["compare", old, &result(kind, kind)]));
                    let want = if ["good", "delayed"].contains(kind) {
                        0
                    } else {
                        1
                    };
                    assert_eq!(code, Some(want), "{kind}: {err}");
                });
            }
        });
    }
}

/// What `measure` only describes, `gate` judges: the result of every bad converter against the good one.
#[test]
fn gate_judges_what_measure_describes() {
    let dir = tempfile::tempdir().unwrap();
    let result = |kind: &str| {
        let out = dir.path().join(format!("{kind}.json"));
        let args = words(&[
            "measure",
            "--device",
            &converter(kind, "0"),
            "--class",
            "A",
            "--profile",
            "tiny",
            "--timeout",
            if kind == "hanging" { "2" } else { "600" },
            "--out",
            out.to_str().unwrap(),
        ]);
        run(&args);
        out.to_str().unwrap().to_string()
    };
    let good = result("good");
    for kind in KINDS {
        let (code, err) = run(&words(&["gate", &good, &result(kind)]));
        let want = if ["good", "delayed"].contains(&kind) {
            0
        } else {
            1
        };
        assert_eq!(code, Some(want), "{kind}: {err}");
    }
}

/// A PCM to PCM stage that keeps the rate is described as well: half the level is its gain, a delay is its delay. The
/// converter is told no rate, so it does not resample.
#[test]
fn pcm_stage() {
    table("pcm-stage", "0", &DESCRIBED, &|cmd, _| {
        words(&["pcm-stage", "--command", cmd, "--rates", "44100"])
    });
}

/// The status of a program that was killed is explained: it is how a lack of memory ends.
#[test]
fn a_killed_converter_is_said_to_be_out_of_memory() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("r.json");
    for (jobs, hint) in [("1", false), ("2", true)] {
        let args = ["measure", "--class", "A", "--profile", "tiny", "--only"];
        let more = ["levels,noise", "--jobs", jobs, "--device"];
        let cmd = converter("killed", "0");
        let last = [&cmd, "--out", out.to_str().unwrap()];
        let (code, err) = run(&words(&[&args[..], &more[..], &last[..]].concat()));
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains("out of memory"), "{err}");
        assert_eq!(err.contains("--jobs 1"), hint, "{err}");
        let r = std::fs::read_to_string(&out).unwrap();
        assert!(r.contains("out of memory"), "{r}");
    }
}

/// A converter that was killed for lack of memory is run once, not tried again with other inputs or stereo.
#[test]
fn a_killed_converter_is_not_retried_with_other_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log");
    let cmd = converter("killed_counted", "0");
    let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .env("BAD_CONVERTER_LOG", &log)
        .args(["matrix", "--without", "sox,ffmpeg"])
        .args(["--modulator", &format!("x={cmd}")])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("out of memory"), "{text}");
    assert!(
        !text.contains("no other input that was tried works"),
        "{text}"
    );
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "1 channel(s)\n");
    std::fs::remove_file(&log).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .env("BAD_CONVERTER_LOG", &log)
        .args(["measure", "--class", "A", "--profile", "tiny"])
        .args(["--only", "levels,noise", "--device", &cmd])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("out of memory"), "{err}");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "1 channel(s)\n");
}

/// A converter that hangs is stopped once, and not started again: not by the other tests, and not with two channels. Every further
/// run would wait for the time limit.
#[test]
fn a_hanging_converter_is_run_once() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log");
    let cmd = converter("counted", "0");
    let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .env("BAD_CONVERTER_LOG", &log)
        .args(["measure", "--class", "A", "--profile", "tiny"])
        .args(["--only", "levels,noise", "--timeout", "4"])
        .args(["--device", &cmd])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("--timeout"), "{err}");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "1 channel(s)\n");
    std::fs::remove_file(&log).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
        .env("BAD_CONVERTER_LOG", &log)
        .args(["matrix", "--without", "sox,ffmpeg", "--timeout", "4"])
        .args(["--modulator", &format!("x={}", converter("counted", "0"))])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("--timeout"), "{text}");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "1 channel(s)\n");
}

/// A converter that takes stereo only: one sentence with one channel, all figures with two. In a suite the other devices are
/// measured all the same.
#[test]
fn a_converter_for_stereo_only() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("r.json");
    let cmd = converter("stereoonly", "0");
    let go = |channels: &str| {
        let a = [
            "measure",
            "--device",
            &cmd,
            "--class",
            "A",
            "--profile",
            "tiny",
            "--only",
            "levels,noise,polarity",
            "--channels",
            channels,
            "--out",
            out.to_str().unwrap(),
        ];
        run(&words(&a))
    };
    let (code, err) = go("1");
    assert_eq!(code, Some(1), "{err}");
    assert_eq!(err.matches("--channels 2").count(), 1, "{err}");
    assert!(!out.exists() && !err.contains("noise: failed"), "{err}");
    let (code, err) = go("2");
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains("less good"), "{err}");
    let suite = dir.path().join("s.toml");
    let text = format!(
        "[suite]\nprofile = 'tiny'\n[[device]]\nname = 'one'\ncommand = '''{cmd}'''\n[[device]]\nname = 'two'\nchannels = 2\ncommand = '''{cmd}'''\n"
    );
    std::fs::write(&suite, text).unwrap();
    // the result of an earlier run does not stay as if it were of this one
    let old = dir.path().join("one/results.json");
    std::fs::create_dir(dir.path().join("one")).unwrap();
    std::fs::write(&old, "{}").unwrap();
    let a = ["run", suite.to_str().unwrap(), "--only", "levels", "--out"];
    let (code, err) = run(&[words(&a), words(&[dir.path().to_str().unwrap()])].concat());
    assert_eq!(code, Some(1), "{err}");
    assert!(!old.exists(), "{err}");
    assert!(dir.path().join("two/results.json").exists(), "{err}");
}

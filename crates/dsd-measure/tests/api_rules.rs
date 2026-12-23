//! The shell-independent API rules of M2 (#269): progress with monotonic values and stage names,
//! cancellation honoured within a second, typed errors instead of panics on bad input, a bounded
//! thread count, and `--json` progress (one JSON object per line) on the command line.
use dsd_measure::content;
use dsd_measure::control::{Control, Flag, NoControl};
use dsd_measure::dsd::{write_file, Kind};
use dsd_measure::encodefile::encode_to_file;
use dsd_measure::error::Error;
use dsd_measure::fileanalysis::analyse_file;
use dsd_measure::wav::{write_wav, Subtype};
use serde_json::Value;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// A fresh, empty directory per test.
fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dsdm-api-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sine_source(n: usize, fs: u32) -> impl Fn() -> Box<dyn Iterator<Item = Vec<f64>>> {
    move || {
        Box::new((0..n).step_by(1 << 16).map(move |s| {
            (s..(s + (1 << 16)).min(n))
                .map(|k| 0.3 * (2.0 * std::f64::consts::PI * 1000.0 * k as f64 / fs as f64).sin())
                .collect()
        }))
    }
}

type Log = Arc<Mutex<Vec<(f64, String)>>>;

fn recording_flag() -> (Flag, Log) {
    let log: Log = Arc::new(Mutex::new(vec![]));
    let l2 = log.clone();
    let mut f = Flag::new();
    f.on_progress = Some(Box::new(move |frac, text| {
        l2.lock().unwrap().push((frac, text.to_string()))
    }));
    (f, log)
}

fn check_monotonic(log: &Log, what: &str) {
    let v = log.lock().unwrap();
    assert!(
        v.len() >= 2,
        "{what}: expected several progress calls, got {}",
        v.len()
    );
    let mut prev = 0.0;
    for (f, stage) in v.iter() {
        assert!(
            f.is_finite() && (0.0..=1.0).contains(f),
            "{what}: progress {f} outside 0..1 at stage {stage:?}"
        );
        assert!(
            *f >= prev,
            "{what}: progress went back from {prev} to {f} at stage {stage:?}"
        );
        assert!(!stage.trim().is_empty(), "{what}: empty stage name");
        prev = *f;
    }
    assert!(
        (v.last().unwrap().0 - 1.0).abs() < 1e-9,
        "{what}: last progress is {}, not 1.0",
        v.last().unwrap().0
    );
}

#[test]
fn progress_is_monotonic_with_stage_names() {
    let dir = tmp("progress");
    // a DSD file analysed
    let (ctl, log) = recording_flag();
    analyse_file(&data("file.dsf"), &ctl, true, Some("t")).unwrap();
    check_monotonic(&log, "analyse_file");
    let stages: std::collections::BTreeSet<String> =
        log.lock().unwrap().iter().map(|x| x.1.clone()).collect();
    assert!(stages.len() >= 2, "stages: {stages:?}");

    // a PCM file analysed
    let wav = dir.join("a.wav");
    let x: Vec<f64> = (0..44100 * 5)
        .map(|k| 0.3 * (k as f64 * 0.1).sin())
        .collect();
    write_wav(&wav, &[x], 44100, Subtype::Pcm16).unwrap();
    let (ctl, log) = recording_flag();
    content::analyse(&wav, &ctl).unwrap();
    check_monotonic(&log, "content::analyse");

    // a modulator run
    let (ctl, log) = recording_flag();
    let n = 44100 * 2;
    let source = sine_source(n, 44100);
    encode_to_file(
        &|| source(),
        n,
        44100,
        2_822_400,
        Kind::Dsf,
        &dir.join("o.dsf"),
        &ctl,
    )
    .unwrap();
    check_monotonic(&log, "encode_to_file");
    std::fs::remove_dir_all(&dir).ok();
}

/// Cancels itself at the `at`-th question and counts what still happens after that answer.
struct StopAt {
    at: usize,
    asked: AtomicUsize,
    progress_after: AtomicUsize,
}

impl StopAt {
    fn new(at: usize) -> Self {
        StopAt {
            at,
            asked: AtomicUsize::new(0),
            progress_after: AtomicUsize::new(0),
        }
    }
    fn stopped(&self) -> bool {
        self.asked.load(Ordering::SeqCst) >= self.at
    }
}

impl Control for StopAt {
    fn progress(&self, _: f64, _: &str) {
        if self.stopped() {
            self.progress_after.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn cancelled(&self) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst) + 1 >= self.at
    }
}

/// Cancelling is measured in work, not in seconds: a clock measures how busy the machine is. After the first "yes"
/// no piece of input is read, no progress is reported and the run returns; and the question comes often.
#[test]
fn a_cancel_stops_the_work_at_the_next_question() {
    let dir = tmp("cancel");
    let wav = dir.join("long.wav");
    let x: Vec<f64> = (0..44100 * 60)
        .map(|k| 0.3 * (k as f64 * 0.1).sin())
        .collect();
    write_wav(&wav, &[x], 44100, Subtype::Pcm16).unwrap();
    for at in [1, 2, 5] {
        let c = StopAt::new(at);
        let r = content::analyse(&wav, &c);
        assert!(matches!(r, Err(Error::Cancelled)), "analyse, stop at {at}");
        assert_eq!(c.progress_after.load(Ordering::SeqCst), 0);
        assert_eq!(
            c.asked.load(Ordering::SeqCst),
            at,
            "analyse went on after {at}"
        );
    }

    // the modulator: 24 s at 44.1 kHz is one piece of 2^20 samples and a bit, five stages of interpolation
    let n = 44100 * 24;
    let out = dir.join("o.dsf");
    let run = |c: &StopAt| {
        let read_after = AtomicUsize::new(0);
        let source = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
            Box::new((0..n).step_by(1 << 16).map(|s| {
                if c.stopped() {
                    read_after.fetch_add(1, Ordering::SeqCst);
                }
                vec![0.1; (n - s).min(1 << 16)]
            }))
        };
        let r = encode_to_file(&source, n, 44100, 2_822_400, Kind::Dsf, &out, c);
        (r.map(|_| ()), read_after.load(Ordering::SeqCst))
    };
    let whole = StopAt::new(usize::MAX);
    assert!(run(&whole).0.is_ok());
    let questions = whole.asked.load(Ordering::SeqCst);
    // every 2^16 of the 2^25 bits, and before every convolution: no stretch of work is longer than one of those
    assert!(
        questions >= (n * 64) >> 16,
        "only {questions} questions in the whole run"
    );
    for at in [1, 7, questions / 2, questions] {
        let c = StopAt::new(at);
        let (r, read_after) = run(&c);
        assert!(
            matches!(r, Err(Error::Cancelled)),
            "encode, stop at {at} of {questions}"
        );
        assert_eq!(read_after, 0, "input read after the stop at {at}");
        assert_eq!(c.progress_after.load(Ordering::SeqCst), 0);
        // each of the five stages, the loop and the final check may ask once more on the way out
        let more = c.asked.load(Ordering::SeqCst) - at;
        assert!(more <= 8, "{more} more questions after the stop at {at}");
    }

    // set before the start: nothing is analysed
    let c = StopAt::new(1);
    assert!(matches!(
        analyse_file(&data("file.dsf"), &c, true, None),
        Err(Error::Cancelled)
    ));
    assert_eq!(c.progress_after.load(Ordering::SeqCst), 0);
    std::fs::remove_dir_all(&dir).ok();
}

/// A DSD file analysis stops in each of its phases: decoding (one question per channel of a chunk), hashing (one per
/// 4 MiB) and the spectrum (one per segment). The file is one chunk of two channels and one piece to hash.
#[test]
fn a_cancel_stops_a_dsd_file_analysis_in_every_phase() {
    let dir = tmp("cancel-dsd");
    let path = dir.join("stereo.dsf");
    let idle: Vec<i8> = (0..1 << 21)
        .map(|k| if k % 2 == 0 { 1 } else { -1 })
        .collect();
    write_file(&path, Kind::Dsf, &[idle.clone(), idle], 2_822_400).unwrap();
    let questions = |with_spectrum: bool| {
        let c = StopAt::new(usize::MAX);
        analyse_file(&path, &c, with_spectrum, None).unwrap();
        c.asked.load(Ordering::SeqCst)
    };
    assert_eq!(
        questions(false),
        3,
        "two channels decoded, one piece hashed"
    );
    let all = questions(true);
    assert!(all > 5, "only {all} questions with the spectrum");
    for at in [1, 2, 3, 4, all / 2, all] {
        let c = StopAt::new(at);
        let r = analyse_file(&path, &c, true, None);
        assert!(matches!(r, Err(Error::Cancelled)), "stop at {at} of {all}");
        assert_eq!(c.asked.load(Ordering::SeqCst), at, "went on after {at}");
        assert_eq!(c.progress_after.load(Ordering::SeqCst), 0);
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// Run `f`; a panic fails the test with the name of the input.
fn no_panic<T>(what: &str, f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(e) => {
            let m = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            panic!("{what}: panicked: {m}");
        }
    }
}

#[test]
fn bad_input_gives_errors_not_panics() {
    let dir = tmp("bad");
    // zero-length files of every kind
    for name in ["zero.wav", "zero.aiff", "zero.dsf", "zero.dff"] {
        let p = dir.join(name);
        std::fs::write(&p, b"").unwrap();
        let r = no_panic(name, || content::analyse(&p, &NoControl));
        assert!(
            r.is_err(),
            "{name}: content::analyse accepted an empty file"
        );
        if name.ends_with("dsf") || name.ends_with("dff") {
            let r = no_panic(name, || analyse_file(&p, &NoControl, true, None));
            assert!(r.is_err(), "{name}: analyse_file accepted an empty file");
        }
    }
    // a file that is not what its name says
    let p = dir.join("junk.wav");
    std::fs::write(&p, vec![0xA5u8; 4096]).unwrap();
    assert!(no_panic("junk.wav", || content::analyse(&p, &NoControl)).is_err());

    // truncated files: cut at several points, from inside the header to the middle of the audio
    let wav = dir.join("full.wav");
    let x: Vec<f64> = (0..44100).map(|k| 0.3 * (k as f64 * 0.1).sin()).collect();
    write_wav(&wav, &[x], 44100, Subtype::Pcm16).unwrap();
    let full = std::fs::read(&wav).unwrap();
    for cut in [10, 30, 44, 100, full.len() / 2, full.len() - 1] {
        let p = dir.join(format!("cut{cut}.wav"));
        std::fs::write(&p, &full[..cut]).unwrap();
        let _ = no_panic(&format!("wav cut at {cut}"), || {
            content::analyse(&p, &NoControl)
        });
    }
    let dsf = std::fs::read(data("file.dsf")).unwrap();
    for cut in [10, 40, 92, 100, dsf.len() / 2, dsf.len() - 1] {
        let p = dir.join(format!("cut{cut}.dsf"));
        std::fs::write(&p, &dsf[..cut]).unwrap();
        let _ = no_panic(&format!("dsf cut at {cut}"), || {
            analyse_file(&p, &NoControl, true, None)
        });
        let _ = no_panic(&format!("dsf cut at {cut} (content)"), || {
            content::analyse(&p, &NoControl)
        });
    }
    // a WAV cut in half is read as far as it goes, as the Python tool does (a streaming writer leaves a wrong size)
    let p = dir.join(format!("cut{}.wav", full.len() / 2));
    assert!(content::analyse(&p, &NoControl).is_ok());

    // NaN and infinite samples, in a float WAV and in the modulator input
    let nan: Vec<f64> = (0..44100)
        .map(|k| {
            if k % 1000 == 0 {
                f64::NAN
            } else {
                0.3 * (k as f64 * 0.1).sin()
            }
        })
        .collect();
    let p = dir.join("nan.wav");
    write_wav(&p, &[nan], 44100, Subtype::Float32).unwrap();
    let _ = no_panic("nan.wav", || content::analyse(&p, &NoControl));
    let n = 44100;
    let src = move || -> Box<dyn Iterator<Item = Vec<f64>>> {
        Box::new(std::iter::once(
            (0..n)
                .map(|k| {
                    if k % 997 == 0 {
                        f64::NAN
                    } else if k % 1999 == 0 {
                        f64::INFINITY
                    } else {
                        0.1
                    }
                })
                .collect(),
        ))
    };
    let _ = no_panic("modulator with NaN", || {
        encode_to_file(
            &src,
            n,
            44100,
            2_822_400,
            Kind::Dsf,
            &dir.join("nan.dsf"),
            &NoControl,
        )
    });
    std::fs::remove_dir_all(&dir).ok();
}

fn exe() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dsd-measure"))
}

/// Read from /proc, so on Linux only.
#[cfg(target_os = "linux")]
fn threads_of(pid: u32) -> Option<usize> {
    std::fs::read_dir(format!("/proc/{pid}/task"))
        .ok()
        .map(|d| d.count())
}

/// The library runs on the caller's thread and starts no workers; the command line is one thread.
#[cfg(target_os = "linux")]
const THREAD_CAP: usize = 1;

#[cfg(target_os = "linux")]
#[test]
fn thread_count_stays_at_the_cap() {
    use std::process::Stdio;
    use std::time::Duration;
    let dir = tmp("threads");
    let out = dir.join("s.dsf");
    let child = exe()
        .args([
            "stimulus",
            "--seconds",
            "20",
            "--rate",
            "2822400",
            "--json",
            "--out",
        ])
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    let sampler = std::thread::spawn(move || {
        let (mut max, mut samples) = (0usize, 0usize);
        while let Some(n) = threads_of(pid) {
            max = max.max(n);
            samples += 1;
            std::thread::sleep(Duration::from_millis(2));
        }
        (max, samples)
    });
    let status = child.wait_with_output().unwrap().status;
    assert!(status.success());
    let (max, samples) = sampler.join().unwrap();
    assert!(
        samples >= 3,
        "the run was too short to sample ({samples} samples)"
    );
    assert!(max <= THREAD_CAP, "saw {max} threads, cap is {THREAD_CAP}");
    std::fs::remove_dir_all(&dir).ok();
}

fn check_json_lines(stderr: &[u8], what: &str) {
    let text = String::from_utf8(stderr.to_vec()).unwrap();
    let mut prev = 0.0;
    let mut n = 0;
    for line in text.lines() {
        let v: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("{what}: stderr line is not JSON ({e}): {line:?}"));
        let o = v
            .as_object()
            .unwrap_or_else(|| panic!("{what}: not an object: {line:?}"));
        let p = o
            .get("progress")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("{what}: no numeric progress: {line:?}"));
        assert!(
            o.get("stage")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            "{what}: no stage: {line:?}"
        );
        assert!(
            (0.0..=1.0).contains(&p) && p >= prev,
            "{what}: progress {p} after {prev}"
        );
        prev = p;
        n += 1;
    }
    assert!(n >= 2, "{what}: only {n} progress lines: {text:?}");
}

#[test]
fn json_flag_prints_one_object_per_progress_line() {
    let dir = tmp("json");
    let o = exe()
        .args(["file", "--json"])
        .arg(data("file.dsf"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    check_json_lines(&o.stderr, "file --json");
    // the result stays on stdout, alone
    let v: Value = serde_json::from_slice(&o.stdout).expect("stdout is one JSON document");
    assert!(v.get("levels").is_some());

    let out = dir.join("s.dsf");
    let o = exe()
        .args(["stimulus", "--seconds", "2", "--json", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    check_json_lines(&o.stderr, "stimulus --json");

    // without --json the progress is the human line, not JSON
    let o = exe().args(["file"]).arg(data("file.dsf")).output().unwrap();
    assert!(String::from_utf8_lossy(&o.stderr).contains('%'));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn command_line_errors_exit_nonzero_without_panic() {
    let dir = tmp("cli");
    let z = dir.join("zero.dsf");
    std::fs::write(&z, b"").unwrap();
    // a file that cannot be read is a failure (1); a path that does not exist is a usage error (2, clap's own message)
    for (args, code) in [
        (vec!["file".to_string(), z.display().to_string()], 1),
        (vec!["dr".into(), z.display().to_string()], 1),
        (vec!["file".into(), "/nonexistent/x.dsf".into()], 2),
    ] {
        let o = exe().args(&args).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(code), "{args:?}: {err}");
        assert!(
            err.contains(if code == 1 { "dsd-measure:" } else { "error:" })
                && !err.contains("panicked"),
            "{args:?}: {err}"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

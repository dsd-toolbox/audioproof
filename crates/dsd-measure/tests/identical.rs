//! The `identical` command: equal audio passes in every container, and each planted fault is found where it was put.
#![cfg(feature = "cli")]

use dsd_measure::control::NoControl;
use dsd_measure::identical::compare;
use dsd_measure::rng::Pcg64;
use dsd_measure::verify;
use dsd_measure::wav::{write_wav, Subtype};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 8000;
/// One step of a 16-bit file.
const STEP: f64 = 1.0 / 32768.0;

/// Two channels of 16-bit noise without a silent frame.
fn noise(n: usize) -> Vec<Vec<f64>> {
    let mut rng = Pcg64::seed(7);
    let mut one = || {
        (0..n)
            .map(|_| ((rng.random() * 20000.0) as i32 + 1) as f64 * STEP)
            .collect()
    };
    vec![one(), one()]
}

struct Files(tempfile::TempDir);

impl Files {
    fn new() -> Self {
        Files(tempfile::tempdir().unwrap())
    }
    fn wav(&self, name: &str, x: &[Vec<f64>], kind: Subtype) -> PathBuf {
        let p = self.0.path().join(name);
        write_wav(&p, x, RATE, kind).unwrap();
        p
    }
    /// The comparison of two signals as 24-bit files.
    fn check(&self, a: &[Vec<f64>], b: &[Vec<f64>]) -> Value {
        let a = self.wav("a.wav", a, Subtype::Pcm24);
        let b = self.wav("b.wav", b, Subtype::Pcm24);
        compare(&a, &b, 1.0, &NoControl).unwrap()
    }
}

fn each(x: &[Vec<f64>], f: impl Fn(&[f64]) -> Vec<f64>) -> Vec<Vec<f64>> {
    x.iter().map(|c| f(c)).collect()
}

/// `n` silent frames, then `x`.
fn late(x: &[f64], n: usize) -> Vec<f64> {
    [vec![0.0; n], x.to_vec()].concat()
}

#[test]
fn the_same_audio_is_identical_in_every_word_length() {
    let (f, x) = (Files::new(), noise(100_000));
    let a = f.wav("a.wav", &x, Subtype::Pcm16);
    for (name, kind) in [("24.wav", Subtype::Pcm24), ("f.wav", Subtype::Float32)] {
        let r = compare(&a, &f.wav(name, &x, kind), 1.0, &NoControl).unwrap();
        assert_eq!(r["result"], "identical", "{name}: {r}");
        assert_eq!(r["compared"], 100_000);
    }
}

#[test]
fn every_flac_file_of_the_corpus_is_identical_to_its_wav_file() {
    let f = Files::new();
    let (flac, wav) = (f.0.path().join("a.flac"), f.0.path().join("a.wav"));
    let corpus = verify::corpus();
    let mut compared = 0;
    for (name, bytes) in corpus {
        std::fs::write(&flac, bytes).unwrap();
        verify::decode_to_wav(&flac, &wav).unwrap();
        let sound = verify::read_wav_ints(&wav)
            .unwrap()
            .iter()
            .flatten()
            .any(|&v| v != 0);
        // the WAV reader refuses 8-bit files; that has to be an error, never a verdict
        let eight = name.contains("8bit");
        match compare(&flac, &wav, 1.0, &NoControl) {
            Ok(r) => {
                assert!(sound && !eight, "{name}: {r}");
                assert_eq!(r["result"], "identical", "{name}: {r}");
                compared += 1;
            }
            Err(e) => assert!(!sound || eight, "{name}: {e}"),
        }
    }
    assert!(compared > 5, "only {compared} files were compared");
}

#[test]
fn one_wrong_sample_is_found_where_it_is() {
    let (f, x) = (Files::new(), noise(100_000));
    let mut y = x.clone();
    y[1][70_001] += STEP;
    let r = f.check(&x, &y);
    assert_eq!(r["result"], "different", "{r}");
    assert_eq!((&r["differing"], &r["shift"]), (&1.into(), &0.into()));
    assert_eq!(r["first_difference"]["frame"], 70_001);
    assert_eq!(r["first_difference"]["channel"], 1);
    assert_eq!(r["largest_difference"], STEP);
}

#[test]
fn a_shift_is_found_and_only_silence_counts_as_harmless() {
    let (f, x) = (Files::new(), noise(20_000));
    // silence in front
    let r = f.check(&x, &each(&x, |c| late(c, 777)));
    assert_eq!(
        (&r["result"], &r["shift"]),
        (&"shifted".into(), &777.into())
    );
    assert_eq!(
        (&r["added"]["start"], &r["missing"]["start"]),
        (&777.into(), &0.into())
    );
    assert_eq!(r["only_silence_moved"], true, "{r}");
    // the first 5 frames of sound are gone
    let r = f.check(&x, &each(&x, |c| c[5..].to_vec()));
    assert_eq!(
        (&r["result"], &r["shift"]),
        (&"shifted".into(), &(-5).into())
    );
    assert_eq!(r["missing"]["not_silent"], 5);
    assert_eq!(r["only_silence_moved"], false, "{r}");
    // the last frame is gone
    let r = f.check(&x, &each(&x, |c| c[..19_999].to_vec()));
    assert_eq!((&r["result"], &r["shift"]), (&"shifted".into(), &0.into()));
    assert_eq!(
        (&r["missing"]["end"], &r["only_silence_moved"]),
        (&1.into(), &false.into())
    );
}

#[test]
fn a_wrong_sample_in_a_shifted_file_is_still_found() {
    let (f, x) = (Files::new(), noise(20_000));
    // the start of the reference, where the search begins, is damaged as well
    let mut y = x.clone();
    y[0][3] += STEP;
    y[0][15_000] += STEP;
    let r = f.check(&x, &each(&y, |c| late(c, 300)));
    assert_eq!(
        (&r["result"], &r["shift"]),
        (&"different".into(), &300.into()),
        "{r}"
    );
    assert_eq!(
        (&r["differing"], &r["first_difference"]["frame"]),
        (&2.into(), &3.into())
    );
}

#[test]
fn a_repeating_signal_is_not_matched_one_period_off() {
    let f = Files::new();
    let tone = |k: usize| ((k % 8) as f64 - 3.5) * 0.125;
    let x = vec![(0..20_000).map(tone).collect::<Vec<_>>()];
    let r = f.check(&x, &each(&x, |c| late(c, 1000)));
    assert_eq!(
        (&r["result"], &r["shift"]),
        (&"shifted".into(), &1000.into()),
        "{r}"
    );
}

#[test]
fn a_shift_beyond_the_limit_is_a_difference() {
    let (f, x) = (Files::new(), noise(20_000));
    let r = f.check(&x, &each(&x, |c| late(c, RATE as usize + 1)));
    assert_eq!(r["result"], "different", "{r}");
}

#[test]
fn the_status_of_the_command() {
    let (f, x) = (Files::new(), noise(20_000));
    let a = f.wav("a.wav", &x, Subtype::Pcm16);
    let same = f.wav("same.wav", &x, Subtype::Pcm24);
    let padded = f.wav("late.wav", &each(&x, |c| late(c, 9)), Subtype::Pcm16);
    let cut = f.wav("cut.wav", &each(&x, |c| c[9..].to_vec()), Subtype::Pcm16);
    let mono = f.wav("mono.wav", &x[..1], Subtype::Pcm16);
    let quiet = f.wav(
        "quiet.wav",
        &each(&x, |c| vec![0.0; c.len()]),
        Subtype::Pcm16,
    );
    let empty = f.0.path().join("empty.wav");
    std::fs::write(&empty, b"").unwrap();
    let json = f.0.path().join("r.json");
    let run = |a: &Path, b: &Path, more: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_dsd-measure"))
            .arg("identical")
            .args([a, b])
            .args(more)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(!err.contains("panicked"), "{err}");
        o.status.code().unwrap()
    };
    assert_eq!(run(&a, &same, &["--json", json.to_str().unwrap()]), 0);
    let r: Value = serde_json::from_slice(&std::fs::read(&json).unwrap()).unwrap();
    assert_eq!(
        (&r["result"], &r["pass"]),
        (&"identical".into(), &true.into())
    );
    assert_eq!(run(&a, &padded, &[]), 1);
    assert_eq!(run(&a, &padded, &["--allow-silence"]), 0);
    assert_eq!(run(&a, &cut, &["--allow-silence"]), 1);
    assert_eq!(run(&a, &mono, &[]), 1);
    assert_eq!(run(&a, &quiet, &["--allow-silence"]), 1);
    // nothing was compared: never a pass
    assert_eq!(run(&quiet, &quiet, &[]), 2);
    assert_eq!(run(&a, &empty, &[]), 2);
    assert_eq!(run(&a, &same, &["--max-shift", "-1"]), 2);
}

//! `listener`: the scores beside the measurement, what is refused, and how the program of the 2f model is started. The scores
//! themselves are checked in the crate `audioproof-visqol` and, with the published files, by `scripts/listener-scores.sh`.
#![cfg(feature = "cli")]

use audioproof::rng::Pcg64;
use audioproof::wav::{write_wav, Subtype};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 48_000;

/// Six seconds of two channels: notes with overtones and a little noise.
fn music(rate: u32) -> Vec<Vec<f64>> {
    let mut rng = Pcg64::seed(3);
    let mut one = |low: f64| -> Vec<f64> {
        (0..6 * rate)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let (hz, at) = (
                    low * (1.0 + ((t * 2.0) as u32 * 5 % 7) as f64 / 7.0),
                    t % 0.5,
                );
                let part = |k: f64| {
                    (std::f64::consts::TAU * k * hz * at).sin() * (-at * 3.0 * k).exp() / k
                };
                0.2 * (1..16).map(|k| part(k as f64)).sum::<f64>() + 0.004 * (rng.random() - 0.5)
            })
            .collect()
    };
    vec![one(220.0), one(330.0)]
}

struct Files(tempfile::TempDir);

impl Files {
    fn new() -> Self {
        Files(tempfile::tempdir().unwrap())
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn wav(&self, name: &str, x: &[Vec<f64>], rate: u32) -> PathBuf {
        let p = self.path(name);
        write_wav(&p, x, rate, Subtype::Float32).unwrap();
        p
    }
    /// Status, terminal and result.
    fn run(&self, a: &Path, b: &Path, more: &[&str]) -> (i32, String, Value) {
        let json = self.path("result.json");
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .arg("listener")
            .args([a, b, Path::new("--json"), &json])
            .args(more)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
        let v = std::fs::read(&json).map_or(Value::Null, |b| serde_json::from_slice(&b).unwrap());
        (o.status.code().unwrap(), text, v)
    }
}

fn each(x: &[Vec<f64>], f: impl Fn(&[f64]) -> Vec<f64>) -> Vec<Vec<f64>> {
    x.iter().map(|c| f(c)).collect()
}

/// Leaves out one of `n` pieces of 5 ms: faster at the same pitch.
fn faster(c: &[f64], n: usize) -> Vec<f64> {
    c.chunks(240)
        .enumerate()
        .filter(|(i, _)| i % n != n - 1)
        .flat_map(|(_, p)| p.to_vec())
        .collect()
}

#[test]
fn the_report_has_the_measurement_and_says_what_the_scores_are_not() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let b = f.wav(
        "b.wav",
        &each(&x, |c| c.iter().map(|v| v * 0.5).collect()),
        RATE,
    );
    let (status, text, r) = f.run(&a, &b, &[]);
    assert!(text.contains("do not replace a measurement"), "{text}");
    assert!(
        (r["measured"]["gain_db"].as_f64().unwrap().abs() - 6.0206).abs() < 0.001,
        "{r}"
    );
    assert!(r["measured"]["null_depth_db"].as_f64().unwrap() > 100.0);
    if cfg!(feature = "visqol") {
        assert_eq!(status, 0, "{text}");
        assert!(
            (r["visqol"]["score"].as_f64().unwrap() - 4.732).abs() < 0.002,
            "{r}"
        );
        assert!(text.contains("4.73 of 4.73"), "{text}");
    } else {
        // nothing was scored
        assert_eq!(status, 2, "{text}");
        let why = r["visqol"]["reason"].as_str().unwrap();
        assert!(why.contains("--features visqol"), "{why}");
    }
}

#[cfg(feature = "visqol")]
#[test]
fn another_speed_gets_no_score_and_a_cut_file_does() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let (status, text, r) = f.run(&a, &f.wav("b.wav", &each(&x, |c| faster(c, 26)), RATE), &[]);
    assert_eq!(status, 2, "{text}");
    assert!(text.contains("4.0 % faster than the original"), "{text}");
    assert!(r["visqol"]["score"].is_null());
    let (status, text, _) = f.run(&a, &f.wav("b.wav", &each(&x, |c| faster(c, 51)), RATE), &[]);
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("runs 2.0 % faster, which costs"), "{text}");
    let short = f.wav(
        "c.wav",
        &each(&x, |c| c[..4 * RATE as usize].to_vec()),
        RATE,
    );
    let (status, text, _) = f.run(&short, &a, &[]);
    assert_eq!(status, 0, "{text}");
    let (status, text, r) = f.run(&a, &short, &[]);
    assert_eq!(status, 0, "{text}");
    assert!(!text.contains("runs"), "{text}");
    assert!(r["visqol"]["patches_left_out"].as_u64().unwrap() > 0, "{r}");
}

#[cfg(feature = "visqol")]
#[test]
fn files_at_44100_hz_are_brought_to_48000_hz() {
    let (f, x) = (Files::new(), music(44_100));
    let a = f.wav("a.wav", &x, 44_100);
    let (status, text, r) = f.run(&a, &a, &[]);
    assert_eq!(status, 0, "{text}");
    assert!(
        (r["visqol"]["score"].as_f64().unwrap() - 4.732).abs() < 0.002,
        "{r}"
    );
    assert_eq!(r["reference"]["rate"], 44_100);
}

#[test]
fn a_program_for_the_2f_model_that_is_not_there_is_named() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let (_, text, r) = f.run(&a, &a, &["--seabass", "no-such-seabass"]);
    let why = r["two_f"]["reason"].as_str().unwrap();
    assert!(
        why.starts_with("no-such-seabass cannot be started"),
        "{why}"
    );
    assert!(text.contains("2f model:  none: no-such-seabass"), "{text}");
}

/// A stand-in for Seabass that keeps the files it gets.
#[cfg(unix)]
#[test]
fn the_2f_model_gets_files_without_the_delay() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let late = each(&x, |c| [&[0.0; 480][..], &c[..c.len() - 480]].concat());
    let b = f.wav("b.wav", &late, RATE);
    let keep = f.path("kept.wav");
    let stand_in = format!(
        r#"sh -c 'test "$1 $3 $5" = "--test-path --ref-path --output-path" && cp "$2" {} && echo "{{\"estimated_mean_mushra_score\": 42.5}}" > "$6"' x"#,
        keep.display()
    );
    let (status, text, r) = f.run(&a, &b, &["--seabass", &stand_in]);
    assert_eq!(status, 0, "{text}");
    assert_eq!(
        (&r["two_f"]["score"], &r["two_f"]["delay_removed"]),
        (&42.5.into(), &true.into())
    );
    assert!(text.contains("2f model:  42.5 of 100"), "{text}");
    let (got, _) = audioproof::pcm::PcmStream::open(&keep)
        .unwrap()
        .read_all()
        .unwrap();
    assert_eq!(got[0].len(), x[0].len());
    let (want, _) = audioproof::pcm::PcmStream::open(&a)
        .unwrap()
        .read_all()
        .unwrap();
    let n = x[0].len() - 480;
    assert!(got[0][..n] == want[0][..n] && got[1][..n] == want[1][..n]);

    // another length: not compared, and the program is not started
    std::fs::remove_file(&keep).unwrap();
    let b = f.wav("c.wav", &each(&x, |c| faster(c, 26)), RATE);
    let (_, text, r) = f.run(&a, &b, &["--seabass", &stand_in]);
    let why = r["two_f"]["reason"].as_str().unwrap();
    assert!(why.contains("same length and the same speed"), "{why}");
    assert!(!keep.exists(), "{text}");
}

#[test]
fn what_cannot_be_read_or_is_silent_ends_with_status_2() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let silent = f.wav("s.wav", &each(&x, |c| vec![0.0; c.len()]), RATE);
    let (status, text, _) = f.run(&silent, &a, &[]);
    assert_eq!(status, 2);
    assert!(text.contains("the original is silent"), "{text}");
    let junk = f.path("junk.wav");
    std::fs::write(&junk, b"no sound").unwrap();
    let (status, text, _) = f.run(&a, &junk, &[]);
    assert_eq!(status, 2);
    assert!(text.contains("nothing was scored"), "{text}");
}

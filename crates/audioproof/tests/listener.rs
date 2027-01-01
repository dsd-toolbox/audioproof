//! `listener`: the scores beside the measurement, what is refused, and how the program of the 2f model is started. The scores
//! themselves are checked in the crate `audioproof-visqol` and, with the published files, by `scripts/listener-scores.sh`.
#![cfg(feature = "cli")]

use audioproof::rng::Pcg64;
use audioproof::wav::{write_wav, Subtype};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 48_000;
/// In a report without a score of the 2f model.
const NOT_ALONE: &str = "ViSQOL does not notice music that is left in";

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
        let v = std::fs::read(&json).map_or(Value::Null, |b| {
            serde_json::from_slice::<Value>(&b).unwrap()["sounds"][0].take()
        });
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
    assert!(text.contains(NOT_ALONE), "{text}");
    assert!(
        (r["measured"]["gain_db"].as_f64().unwrap().abs() - 6.0206).abs() < 0.001,
        "{r}"
    );
    assert!(r["measured"]["null_depth_db"].as_f64().unwrap() > 100.0);
    // half the level: nothing was added, and 6.02 dB are missing everywhere
    assert!(r["split"]["bleedless"].as_f64().unwrap() > 99.9, "{r}");
    let full = r["split"]["fullness"].as_f64().unwrap();
    assert!((full - 100.0 / 7.0206).abs() < 0.01, "{r}");
    assert!(text.contains("Fullness:  14.2 of 100"), "{text}");
    if cfg!(feature = "visqol") {
        assert_eq!(status, 0, "{text}");
        assert!(
            (r["visqol"]["score"].as_f64().unwrap() - 4.732).abs() < 0.002,
            "{r}"
        );
        assert!(text.contains("4.73 of 4.73"), "{text}");
    } else {
        // Bleedless and Fullness are in every program
        assert_eq!(status, 0, "{text}");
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
fn bleedless_and_fullness_take_the_delay_away_and_name_the_place() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let late = each(&x, |c| [&[0.0; 4800][..], &c[..c.len() - 4800]].concat());
    let (status, text, r) = f.run(&a, &f.wav("b.wav", &late, RATE), &[]);
    assert_eq!(status, 0, "{text}");
    let s = &r["split"];
    assert_eq!(s["delay_removed"], true, "{r}");
    // the last 0.1 s is not in the late file, and is not counted
    assert!(s["bleedless"].as_f64().unwrap() > 99.9, "{r}");
    assert!(s["fullness"].as_f64().unwrap() > 99.9, "{r}");
    let early = each(&x, |c| [&c[4800..], &[0.0; 4800][..]].concat());
    let (_, _, r) = f.run(&a, &f.wav("e.wav", &early, RATE), &[]);
    assert!(r["split"]["fullness"].as_f64().unwrap() > 99.9, "{r}");

    let mut rng = Pcg64::seed(8);
    let mut noisy = x.clone();
    for v in noisy.iter_mut().flat_map(|c| &mut c[3 * RATE as usize..]) {
        *v += 0.05 * (rng.random() - 0.5);
    }
    let (_, text, r) = f.run(&a, &f.wav("c.wav", &noisy, RATE), &[]);
    assert!(r["split"]["bleedless"].as_f64().unwrap() < 20.0, "{r}");
    assert!(r["split"]["most_added_at_s"].as_f64().unwrap() > 2.5);
    assert!(
        text.contains("the most is added in the second from"),
        "{text}"
    );

    // another length: no score, and the reason
    let (status, text, r) = f.run(&a, &f.wav("d.wav", &each(&x, |c| faster(c, 26)), RATE), &[]);
    assert_eq!(status, 2, "{text}");
    let why = r["split"]["reason"].as_str().unwrap();
    assert!(
        why.starts_with("Bleedless and Fullness need files"),
        "{why}"
    );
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
    assert!(!text.contains(NOT_ALONE), "{text}");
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

/// A stand-in for Seabass that gives 10 points at its first start, then 90, then 50.
#[cfg(unix)]
#[test]
fn several_sounds_are_ranked_and_held_against_limits() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let names = ["bad.wav", "good.wav", "middle|2.wav"];
    let paths = names.map(|n| f.wav(n, &x, RATE));
    let count = f.path("count");
    let stand_in = format!(
        r#"sh -c 'echo x >> {0}; case $(grep -c x {0}) in 1) n=10;; 2) n=90;; *) n=50;; esac; echo "{{\"estimated_mean_mushra_score\": $n}}" > "$6"' x"#,
        count.display()
    );
    let run = |more: &[&str]| {
        let _ = std::fs::remove_file(&count);
        let json = f.path("all.json");
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .arg("listener")
            .arg(&a)
            .args(&paths)
            .args(["--jobs", "1", "--seabass", &stand_in, "--json"])
            .arg(&json)
            .args(more)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
        let v: Value =
            serde_json::from_slice(&std::fs::read(&json).unwrap_or(b"null".to_vec())).unwrap();
        (o.status.code().unwrap(), text, v)
    };
    let (status, text, r) = run(&[]);
    assert_eq!(status, 0, "{text}");
    let scores: Vec<_> = r["sounds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["two_f"]["score"].as_f64().unwrap())
        .collect();
    assert_eq!(scores, [90.0, 50.0, 10.0]);
    assert!(r["sounds"][0]["file"]
        .as_str()
        .unwrap()
        .ends_with("good.wav"));
    assert!(r["pass"].is_null() && r["sounds"][0]["pass"].is_null());
    assert!(text.contains("middle\\|2.wav |"), "{text}");

    let (status, text, r) = run(&["--min-2f", "10"]);
    assert_eq!((status, &r["pass"]), (0, &true.into()), "{text}");
    let (status, text, r) = run(&["--min-2f", "50.5"]);
    assert_eq!((status, &r["pass"]), (1, &false.into()), "{text}");
    let passed: Vec<_> = (0..3).map(|i| r["sounds"][i]["pass"] == true).collect();
    assert_eq!(passed, [true, false, false]);
    assert!(
        text.contains("bad.wav: the 2f model gives 10.000, at least 50.5"),
        "{text}"
    );
    // a limit without a score is missed, never passed
    if !cfg!(feature = "visqol") {
        let (status, text, _) = run(&["--min-visqol", "1"]);
        assert_eq!(status, 1, "{text}");
        assert!(text.contains("ViSQOL gives no score"), "{text}");
    }
    let (status, text, _) = run(&["--min-visqol", "4.9"]);
    assert_eq!(status, 2, "{text}");
    let (status, _, _) = run(&["--min-2f", "nan"]);
    assert_eq!(status, 2);
}

/// A stand-in for Seabass that ends only when a second one runs, and gives 90 points to a file that is the original, else 10.
/// The second one starts only with about 1.5 GB of free memory; with less, `jobs` in the message of a failure says so.
#[cfg(unix)]
#[test]
fn seabass_runs_side_by_side_and_each_sound_keeps_its_score() {
    use audioproof::listener::{rank, Limits};
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let quiet = each(&x, |c| c.iter().map(|v| v * 0.5).collect());
    let b = f.wav("b.wav", &quiet, RATE);
    let here = f.path("here");
    std::fs::create_dir(&here).unwrap();
    let stand_in = format!(
        r#"sh -c 'touch {0}/$$; i=0; while [ $(ls {0} | wc -l) -lt 2 ]; do i=$((i+1)); [ $i -lt 600 ] || exit 1; sleep 0.1; done; n=10; [ "$(cksum < "$2")" = "$(cksum < "$4")" ] && n=90; echo "{{\"estimated_mean_mushra_score\": $n}}" > "$6"' x"#,
        here.display()
    );
    let ctl = audioproof::control::NoControl;
    let r = rank(&a, &[&b, &a], Some(&stand_in), &Limits::default(), 2, &ctl).unwrap();
    let got = [0, 1].map(|i| {
        let s = &r["sounds"][i];
        let file = Path::new(s["file"].as_str().unwrap()).to_path_buf();
        (file, s["two_f"]["score"].as_f64())
    });
    assert_eq!(got, [(a, Some(90.0)), (b, Some(10.0))], "{r}");
}

/// The other sounds are not waited for: this stand-in would take a minute.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_stops_the_others_and_is_named() {
    use audioproof::listener::{rank, Limits};
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let junk = f.path("junk.wav");
    std::fs::write(&junk, b"no sound").unwrap();
    let ctl = audioproof::control::NoControl;
    let slow = Some("sh -c 'exec sleep 60' x");
    let t0 = std::time::Instant::now();
    let e = rank(&a, &[&a, &junk], slow, &Limits::default(), 2, &ctl).unwrap_err();
    assert!(e.to_string().contains("junk.wav: "), "{e}");
    assert!(t0.elapsed().as_secs() < 50, "{:?}", t0.elapsed());
}

#[test]
fn a_limit_for_the_2f_model_needs_its_program() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let (status, text, _) = f.run(&a, &a, &["--min-2f", "50"]);
    assert_eq!(status, 2);
    assert!(text.contains("--seabass"), "{text}");
}

#[cfg(feature = "visqol")]
#[test]
fn a_visqol_limit_decides_the_status() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let dull = each(&x, |c| {
        let mut z = 0.0;
        c.iter()
            .map(|v| {
                z += 0.1 * (v - z);
                z
            })
            .collect()
    });
    let b = f.wav("b.wav", &dull, RATE);
    assert_eq!(f.run(&a, &a, &["--min-visqol", "4.73"]).0, 0);
    let (status, text, r) = f.run(&a, &b, &["--min-visqol", "4.73"]);
    assert_eq!((status, &r["pass"]), (1, &false.into()), "{text}");
    assert!(text.contains("FAIL"), "{text}");
}

#[test]
fn a_rate_that_no_sound_has_is_refused() {
    let f = Files::new();
    let x = [vec![0.25; 4800]];
    let good = f.wav("good.wav", &x, RATE);
    for rate in [1u32, 7_999, 768_001, 100_000_007, u32::MAX] {
        let mut bytes = std::fs::read(&good).unwrap();
        assert_eq!(bytes[24..28], RATE.to_le_bytes());
        bytes[24..28].copy_from_slice(&rate.to_le_bytes());
        let bad = f.path("bad.wav");
        std::fs::write(&bad, bytes).unwrap();
        for (a, b) in [(&good, &bad), (&bad, &good)] {
            let (status, text, _) = f.run(a, b, &[]);
            assert_eq!(status, 2, "{text}");
            let why = format!("bad.wav: the sample rate is {rate} Hz");
            assert!(text.contains(&why), "{text}");
        }
    }
}

/// A stand-in for Seabass that gives 42.5 points and keeps the changed file it gets.
#[cfg(unix)]
fn keeping(keep: &Path) -> String {
    format!(
        r#"sh -c 'cp "$2" {} && echo "{{\"estimated_mean_mushra_score\": 42.5}}" > "$6"' x"#,
        keep.display()
    )
}

#[cfg(unix)]
#[test]
fn the_delay_is_measured_between_two_rates_as_well() {
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let late = each(&music(44_100), |c| {
        [&[0.0; 441][..], &c[..c.len() - 441]].concat()
    });
    let b = f.wav("b.wav", &late, 44_100);
    let keep = f.path("kept.wav");
    let (status, text, r) = f.run(&a, &b, &["--seabass", &keeping(&keep)]);
    assert_eq!(status, 0, "{text}");
    let delay = r["measured"]["delay_us"].as_f64().unwrap();
    assert!((delay - 10_000.0).abs() < 5.0, "{r}");
    assert_eq!(r["two_f"]["delay_removed"], true);
    assert!(!text.contains("delay is not known"), "{text}");
    let (got, _) = audioproof::pcm::PcmStream::open(&keep)
        .unwrap()
        .read_all()
        .unwrap();
    // the start of the original, but for the conversion and the noise, which is another one at each rate
    let power = |v: &[f64]| v.iter().map(|d| d * d).sum::<f64>();
    for (g, w) in got.iter().zip(&x) {
        let w = &w[..RATE as usize];
        let off: Vec<f64> = g.iter().zip(w).map(|(g, w)| g - w).collect();
        assert!(
            power(&off) < 0.01 * power(w),
            "{} {}",
            power(&off),
            power(w)
        );
    }
}

#[cfg(unix)]
#[test]
fn a_2f_score_without_a_known_delay_says_so() {
    use audioproof::listener::{rank, table, Limits};
    let (f, x) = (Files::new(), music(RATE));
    let a = f.wav("a.wav", &x, RATE);
    let mut rng = Pcg64::seed(9);
    let mut noise = || -> Vec<f64> {
        (0..x[0].len())
            .map(|_| 0.2 * (rng.random() - 0.5))
            .collect()
    };
    let other: Vec<Vec<f64>> = vec![noise(), noise()];
    let b = f.wav("b.wav", &other, RATE);
    let stand_in = keeping(&f.path("kept.wav"));
    let note = "the delay is not known and was not taken away";
    let (status, text, r) = f.run(&a, &b, &["--seabass", &stand_in]);
    assert_eq!(status, 0, "{text}");
    assert_eq!(r["two_f"]["delay_removed"], false, "{r}");
    assert!(r["measured"]["reason"].is_string(), "{r}");
    assert!(
        text.contains(&format!("42.5 of 100 (0 is bad); {note}")),
        "{text}"
    );
    // in the table, only for the sound it is about
    let score = |command: &str| {
        let ctl = audioproof::control::NoControl;
        rank(&a, &[&a, &b], Some(command), &Limits::default(), 1, &ctl).unwrap()
    };
    let text = table(&score(&stand_in));
    assert!(text.contains(&format!("b.wav: 2f model: {note}")), "{text}");
    assert_eq!(text.matches(note).count(), 1, "{text}");
    // the library can get a command without a word in it
    let why = score(" ")["sounds"][0]["two_f"]["reason"].take();
    assert_eq!(why, "the command for Seabass is empty");
}

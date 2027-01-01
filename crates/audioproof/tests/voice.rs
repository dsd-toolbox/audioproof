//! `voice`: a clean voice gives no finding, each fault that is put in is found at its place, and more of it is never less found.
//! The voice is made here: four sung notes with an "s" in each.
#![cfg(feature = "cli")]

use audioproof::control::NoControl;
use audioproof::rng::Pcg64;
use audioproof::voice::{check, Files};
use audioproof::wav::{write_wav, Subtype};
use serde_json::Value;
use std::f64::consts::TAU;
use std::path::PathBuf;
use std::process::Command;

const RATE: usize = 48_000;
/// Each note is 1.3 s long, and 0.5 s of silence follow it.
const NOTES: [f64; 4] = [0.3, 2.1, 3.9, 5.7];
const NOTE_S: f64 = 1.3;
/// The "s" after the start of its note, and its length.
const S: (f64, f64) = (0.55, 0.09);

fn at(s: f64, rate: usize) -> usize {
    (s * rate as f64) as usize
}

/// Without the noise of a room: the sung part, and the "s" sounds.
fn parts(rate: usize) -> (Vec<f64>, Vec<f64>) {
    let n = 8 * rate;
    let (mut sung, mut s) = (vec![0.0; n], vec![0.0; n]);
    let mut rng = Pcg64::seed(5);
    let white: Vec<f64> = (0..n + 2).map(|_| rng.random() - 0.5).collect();
    for (k, from) in NOTES.iter().enumerate() {
        let hz = 180.0 + 30.0 * k as f64;
        for i in 0..at(NOTE_S, rate) {
            let t = i as f64 / rate as f64;
            let phase = TAU * hz * (t + 0.004 * (TAU * 5.0 * t).sin());
            let tone: f64 = (1..20)
                .map(|h| (h as f64 * phase).sin() / (h as f64).powf(1.2))
                .sum();
            let edge = (t / 0.04).min((NOTE_S - t) / 0.15).min(1.0);
            let swell = (edge * TAU / 4.0).sin().powi(2) * (0.8 + 0.2 * (TAU * 3.0 * t).sin());
            // the note makes room for the "s"
            let in_s = (t - S.0) / S.1;
            let room = if (0.0..1.0).contains(&in_s) {
                (in_s * TAU / 2.0).sin()
            } else {
                0.0
            };
            let j = at(*from, rate) + i;
            sung[j] = 0.15 * tone * swell * (1.0 - room);
            s[j] = 0.13 * room * (white[j] - 2.0 * white[j + 1] + white[j + 2]);
        }
    }
    (sung, s)
}

fn with_room(x: &[f64]) -> Vec<f64> {
    let mut rng = Pcg64::seed(6);
    x.iter().map(|v| v + 2e-5 * (rng.random() - 0.5)).collect()
}

/// The voice with its "s" sounds at `gain`.
fn voice(gain: f64) -> Vec<f64> {
    let (a, b) = parts(RATE);
    with_room(
        &a.iter()
            .zip(&b)
            .map(|(a, b)| a + gain * b)
            .collect::<Vec<_>>(),
    )
}

fn scaled(x: &[f64], from: f64, to: f64, db: f64) -> Vec<f64> {
    let (inside, gain) = (at(from, RATE)..at(to, RATE), 10f64.powf(db / 20.0));
    let new = |(i, &v)| if inside.contains(&i) { v * gain } else { v };
    x.iter().enumerate().map(new).collect()
}

/// A steady chord.
fn bed(level: f64) -> Vec<f64> {
    (0..8 * RATE)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let all: f64 = [220.0, 277.2, 329.6, 1318.5]
                .iter()
                .map(|hz| (TAU * hz * t).sin())
                .sum();
            level * all
        })
        .collect()
}

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Folder(tempfile::tempdir().unwrap())
    }
    fn wav_at(&self, name: &str, x: &[f64], rate: usize) -> PathBuf {
        let p = self.0.path().join(name);
        write_wav(&p, &[x.to_vec()], rate as u32, Subtype::Float32).unwrap();
        p
    }
    fn wav(&self, name: &str, x: &[f64]) -> PathBuf {
        self.wav_at(name, x, RATE)
    }
    /// The voice, with the voice and the bed of its own song and another bed where they are given.
    fn check(
        &self,
        x: &[f64],
        own: Option<&[f64]>,
        bed: Option<&[f64]>,
        own_bed: Option<&[f64]>,
    ) -> Value {
        let v = self.wav("voice.wav", x);
        let o = own.map(|x| self.wav("own.wav", x));
        let b = bed.map(|x| self.wav("bed.wav", x));
        let ob = own_bed.map(|x| self.wav("own-bed.wav", x));
        let files = Files {
            voice: &v,
            own_voice: o.as_deref(),
            bed: b.as_deref(),
            own_bed: ob.as_deref(),
        };
        check(&files, &NoControl).unwrap()
    }
}

fn found<'a>(v: &'a Value, kind: &str) -> Vec<&'a Value> {
    let all = v["findings"].as_array().unwrap();
    all.iter().filter(|f| f["kind"] == kind).collect()
}

fn kinds(v: &Value) -> Vec<&str> {
    let all = v["findings"].as_array().unwrap();
    let mut k: Vec<_> = all.iter().map(|f| f["kind"].as_str().unwrap()).collect();
    k.dedup();
    k
}

fn near(v: &Value, want: f64, off: f64) {
    let got = v.as_f64().unwrap();
    assert!((got - want).abs() <= off, "{got}, not {want}");
}

#[test]
fn a_clean_voice_gives_no_finding() {
    let (f, x) = (Folder::new(), voice(1.0));
    let none: [&str; 0] = [];
    let r = f.check(&x, None, None, None);
    assert_eq!(kinds(&r), none, "{r}");
    assert!(r["breaks"].is_null() && r["over_bed"].is_null());
    // the share of the four "s" is that of their time
    let share = r["sharpness"]["share"].as_f64().unwrap();
    assert!((0.03..0.08).contains(&share), "{share}");
    let b = bed(0.02);
    let r = f.check(&x, Some(&x), Some(&b), Some(&b));
    assert_eq!(kinds(&r), none, "{r}");
    assert_eq!(r["breaks"].as_array().unwrap().len(), 0);
    // another level is no fault when the file stands alone
    let quiet = scaled(&x, 0.0, 8.0, -30.0);
    assert_eq!(kinds(&f.check(&quiet, None, None, None)), none);
}

#[test]
fn a_clean_voice_gives_no_finding_at_other_rates() {
    let f = Folder::new();
    for rate in [22_050, 44_100, 96_000] {
        let (a, b) = parts(rate);
        let x = with_room(&a.iter().zip(&b).map(|(a, b)| a + b).collect::<Vec<_>>());
        let p = f.wav_at("v.wav", &x, rate);
        let files = Files {
            voice: &p,
            bed: None,
            own_voice: None,
            own_bed: None,
        };
        // "s" sounds made from noise get louder above 5 kHz with the rate, so only the other checks are held to it
        let r = check(&files, &NoControl).unwrap();
        for kind in ["cut_start", "cut_end", "left_over", "quiet"] {
            assert!(found(&r, kind).is_empty(), "{rate}: {r}");
        }
    }
}

#[test]
fn a_cut_is_found_at_the_start_and_at_the_end_and_a_short_fade_does_not_hide_it() {
    let (f, x) = (Folder::new(), voice(1.0));
    let (from, to) = (at(0.8, RATE), at(6.4, RATE));
    let cut = x[from..to].to_vec();
    let r = f.check(&cut, None, None, None);
    assert_eq!(kinds(&r), ["cut_start", "cut_end"], "{r}");
    near(&found(&r, "cut_start")[0]["from_s"], 0.0, 0.01);
    near(&found(&r, "cut_end")[0]["from_s"], 5.6, 0.01);

    let n = at(0.01, RATE);
    let faded: Vec<f64> = (0..cut.len())
        .map(|i| cut[i] * (i.min(cut.len() - 1 - i) as f64 / n as f64).min(1.0))
        .collect();
    let r = f.check(&faded, None, None, None);
    assert_eq!(kinds(&r), ["cut_start", "cut_end"], "{r}");

    // silence around it: the place is that of the sound
    let pad = vec![0.0; RATE];
    let r = f.check(&[&pad[..], &cut, &pad].concat(), None, None, None);
    assert_eq!(kinds(&r), ["cut_start", "cut_end"], "{r}");
    near(&found(&r, "cut_start")[0]["from_s"], 1.0, 0.01);
    near(&found(&r, "cut_end")[0]["from_s"], 6.6, 0.01);

    // cut in the gaps between the notes
    let r = f.check(&x[at(1.8, RATE)..at(7.2, RATE)], None, None, None);
    assert_eq!(r["findings"].as_array().unwrap().len(), 0, "{r}");
}

#[test]
fn a_left_over_after_the_last_word_is_found() {
    let (f, x) = (Folder::new(), voice(1.0));
    // the next note begins, and is gone after 0.18 s
    let end = at(3.9 + 0.18, RATE);
    let r = f.check(&x[..end], None, None, None);
    let l = found(&r, "left_over");
    assert_eq!(l.len(), 1, "{r}");
    near(&l[0]["from_s"], 3.9, 0.02);
    near(&l[0]["to_s"], 4.08, 0.02);
    // with silence after it, too
    let r = f.check(&[&x[..end], &vec![0.0; RATE]].concat(), None, None, None);
    assert_eq!(found(&r, "left_over").len(), 1, "{r}");
    // a whole word is none
    let r = f.check(&x[..at(5.4, RATE)], None, None, None);
    assert!(found(&r, "left_over").is_empty(), "{r}");
}

#[test]
fn sharp_sounds_are_found_at_their_places_and_more_is_never_less() {
    let (f, x) = (Folder::new(), voice(1.0));
    let mut before = (0, f64::NEG_INFINITY);
    for (gain, alone, beside_own) in [(1.3, 0, 0), (2.0, 4, 4), (3.0, 4, 4), (6.0, 4, 4)] {
        let y = voice(gain);
        let r = f.check(&y, None, None, None);
        let s = found(&r, "sharp");
        assert_eq!(s.len(), alone, "{gain}: {r}");
        for (s, note) in s.iter().zip(NOTES) {
            let middle = (s["from_s"].as_f64().unwrap() + s["to_s"].as_f64().unwrap()) / 2.0;
            assert!((middle - note - S.0 - S.1 / 2.0).abs() < 0.02, "{s}");
        }
        let loudest = r["sharpness"]["loudest_db"].as_f64().unwrap();
        assert!(s.len() >= before.0 && loudest > before.1, "{gain}: {r}");
        before = (s.len(), loudest);
        let r = f.check(&y, Some(&x), None, None);
        assert_eq!(found(&r, "sharp").len(), beside_own, "{gain}: {r}");
    }
    // one of the four only
    let one = [
        &x[..at(3.0, RATE)],
        &voice(3.0)[at(3.0, RATE)..at(5.5, RATE)],
        &x[at(5.5, RATE)..],
    ];
    let r = f.check(&one.concat(), Some(&x), None, None);
    let s = found(&r, "sharp");
    assert_eq!(s.len(), 1, "{r}");
    near(&s[0]["from_s"], 3.9 + S.0, 0.04);
}

#[test]
fn a_voice_that_is_sharp_for_longer_than_in_its_own_song_is_found() {
    let (f, x) = (Folder::new(), voice(1.0));
    // hiss takes the place of the end of a note, no louder than the "s" sounds
    let mut rng = Pcg64::seed(9);
    let white: Vec<f64> = (0..x.len() + 2).map(|_| rng.random() - 0.5).collect();
    let (from, to) = (at(4.7, RATE), at(5.0, RATE));
    let mut y = x.clone();
    for i in from..to {
        y[i] = 0.06 * (white[i] - 2.0 * white[i + 1] + white[i + 2]);
    }
    let r = f.check(&y, Some(&x), None, None);
    assert_eq!(kinds(&r), ["sharper"], "{r}");
    near(&found(&r, "sharper")[0]["from_s"], 4.7, 0.02);
    near(&found(&r, "sharper")[0]["to_s"], 5.0, 0.02);
}

#[test]
fn a_voice_that_is_too_quiet_is_found_at_its_place() {
    let (f, x) = (Folder::new(), voice(1.0));
    let mut lowest = 0.0;
    for (db, count) in [(-6.0, 0), (-20.0, 1), (-25.0, 1), (-30.0, 1)] {
        let y = scaled(&x, 2.1, 3.4, db);
        let r = f.check(&y, Some(&x), None, None);
        let q = found(&r, "quiet");
        assert_eq!(q.len(), count, "{db}: {r}");
        for q in q {
            near(&q["from_s"], 2.1, 0.2);
            near(&q["to_s"], 3.4, 0.2);
        }
        // the softest second is in that note, and is as far down as it was put
        let low = r["softest"]["db"].as_f64().unwrap();
        assert!(low < lowest, "{db}: {low} after {lowest}");
        assert!((low - db).abs() < 4.0, "{db}: {low}");
        // a window of 0.3 s touches the note from 1.8 s on, and a second of it starts at 2.4 s at the latest
        near(&r["softest"]["from_s"], 2.1, 0.31);
        lowest = low;
    }
    // all of it, over a silent bed: only its own song tells
    let y = scaled(&x, 0.0, 8.0, -30.0);
    let silence = vec![0.0; 8 * RATE];
    let r = f.check(&y, Some(&x), Some(&silence), None);
    assert_eq!(kinds(&r), ["quiet"], "{r}");
    assert_eq!(found(&r, "quiet").len(), NOTES.len());
    assert_eq!(r["over_bed"]["reason"], "the bed is silent");
}

#[test]
fn a_voice_that_goes_under_in_its_bed_is_found_at_its_place() {
    let (f, x) = (Folder::new(), voice(1.0));
    let soft = bed(0.02);
    let mut before = f64::INFINITY;
    // the bed gets louder during the second note
    for (db, count) in [(0.0, 0), (10.0, 0), (30.0, 1), (36.0, 1)] {
        let b = scaled(&soft, 1.8, 3.7, db);
        for own in [None, Some(&x[..])] {
            let r = f.check(&x, own, Some(&b), own.map(|_| &soft[..]));
            let u = found(&r, "under_bed");
            assert_eq!(u.len(), count, "{db}: {r}");
            for u in u {
                near(&u["from_s"], 2.1, 0.25);
                near(&u["to_s"], 3.4, 0.25);
            }
            let low = r["over_bed"]["lowest_db"].as_f64().unwrap();
            assert!(low <= before, "{db}: {low} after {before}");
            if own.is_some() {
                before = low;
            }
        }
    }
}

#[test]
fn breaks_are_places_where_the_music_stops_and_the_voice_goes_on() {
    let (f, x) = (Folder::new(), voice(1.0));
    for (db, count) in [(-10.0, 0), (-26.0, 1), (-200.0, 1)] {
        let b = scaled(&bed(0.02), 3.8, 5.3, db);
        let r = f.check(&x, None, Some(&b), None);
        let p = r["breaks"].as_array().unwrap();
        assert_eq!(p.len(), count, "{db}: {r}");
        for p in p {
            near(&p["from_s"], 3.85, 0.25);
            near(&p["to_s"], 5.2, 0.25);
        }
        // a good place is no fault
        assert!(kinds(&r).is_empty(), "{r}");
    }
    // the music stops in a gap of the voice
    let b = scaled(&bed(0.02), 1.7, 2.05, -60.0);
    let r = f.check(&x, None, Some(&b), None);
    assert_eq!(r["breaks"].as_array().unwrap().len(), 0, "{r}");
}

#[test]
fn the_command_names_each_finding_with_its_time_and_gives_a_status() {
    let (f, x) = (Folder::new(), voice(1.0));
    let json = f.0.path().join("r.json");
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .arg("voice")
            .args(args)
            .arg("--json")
            .arg(&json)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
        (o.status.code().unwrap(), text)
    };
    let clean = f.wav("clean.wav", &x);
    let clean = clean.to_str().unwrap();
    let (status, text) = run(&[clean]);
    assert_eq!(status, 0, "{text}");
    assert!(text.contains("Nothing found."), "{text}");

    let bad = f.wav("bad.wav", &voice(3.0)[at(0.5, RATE)..]);
    let b = f.wav("b.wav", &scaled(&bed(0.02), 3.3, 4.8, -60.0));
    let (bad, b) = (bad.to_str().unwrap(), b.to_str().unwrap());
    let (status, text) = run(&[bad, "--own-voice", clean, "--bed", b, "--own-bed", b]);
    assert_eq!(status, 1, "{text}");
    for part in [
        "FOUND at 0.00 s: the voice begins in the middle of a sound",
        "a sharp sound",
        "in its own song",
        "Break:      3.",
        "first guesses",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let r: Value = serde_json::from_slice(&std::fs::read(&json).unwrap()).unwrap();
    assert!(r["findings"].as_array().unwrap().len() >= 5);

    let silent = f.wav("silent.wav", &vec![0.0; RATE]);
    let short = f.wav("short.wav", &x[..1000]);
    for (args, why) in [
        (&[silent.to_str().unwrap()][..], "the voice is silent"),
        (&[short.to_str().unwrap()][..], "too short"),
        (&[clean, "--own-bed", clean][..], "--own-voice"),
        (&[clean, "--bed", "no-such-file.wav"][..], "no such file"),
    ] {
        let (status, text) = run(args);
        assert_eq!(status, 2, "{text}");
        assert!(text.contains(why), "{text}");
    }
}

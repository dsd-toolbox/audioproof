use super::*;

fn never() -> bool {
    false
}

/// Four seconds of notes with a sharp start and overtones, and a little noise.
fn music(seed: u64) -> Vec<f64> {
    let mut s = seed;
    let mut noise = move || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (s >> 32) as f64 / (1u64 << 31) as f64 - 1.0
    };
    let notes = [220.0, 330.0, 277.2, 440.0, 392.0, 246.9, 523.3, 293.7];
    (0..4 * RATE as usize)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let (n, at) = ((t * 2.0) as usize, t % 0.5);
            let one = |k: f64| (2.0 * PI * k * notes[n] * at).sin() * (-at * 4.0 * k).exp() / k;
            0.2 * (1..20).map(|k| one(k as f64)).sum::<f64>() + 0.001 * noise()
        })
        .collect()
}

fn low_pass(x: &[f64], hz: f64) -> Vec<f64> {
    let k = 1.0 - (-2.0 * PI * hz / RATE as f64).exp();
    let mut y = x.to_vec();
    for _ in 0..4 {
        let mut z = 0.0;
        for v in y.iter_mut() {
            z += k * (*v - z);
            *v = z;
        }
    }
    y
}

fn mos(a: &[f64], b: &[f64]) -> f64 {
    score(a, b, &never).unwrap().mos
}

/// The case in Google's own test of the model (`tests/svr_model_training_test.cc`).
#[test]
fn the_model_gives_the_published_answer() {
    let bands = [
        0.853862, 0.680331, 0.535649, 0.639760, 0.029999, 0.058591, 0.077462, 0.012432, 0.192035,
        0.389230, 0.479403, 0.419914, 0.521414, 0.858340, 0.884218, 0.864682, 0.868514, 0.845271,
        0.850559, 0.877882, 0.903985, 0.887572, 0.920558, 0.920375, 0.954934, 0.945048, 0.952716,
        0.986600, 0.987345, 0.936462, 0.856010, 0.829761,
    ];
    let got = predict(&bands);
    assert!((got - 4.30533).abs() < 1e-5, "{got}");
}

/// Git on Windows can write the model file with other line ends.
#[test]
fn the_line_ends_of_the_model_do_not_count() {
    let unix = MODEL.replace("\r\n", "\n");
    let windows = unix.replace('\n', "\r\n");
    let bands = [0.9; BANDS];
    assert_eq!(predict_by(&windows, &bands), predict_by(&unix, &bands));
}

/// Google's `kConformanceCastanetsIdentity`: the score of every file against itself.
#[test]
fn the_same_sound_gets_the_best_score() {
    let got = predict(&[1.0; BANDS]);
    assert!((got - 4.732101253042348).abs() < 1e-4, "{got}");
    let x = music(1);
    let s = score(&x, &x, &never).unwrap();
    assert!((s.similarity - 1.0).abs() < 1e-9, "{s:?}");
    assert!((s.mos - BEST).abs() < 1e-3, "{s:?}");
    // 197 frames, the first patch at 14 and then one every 30
    assert_eq!((s.patches, s.left_out), (6, 0));
}

/// From the test of the similarity in the original: one column with a single 1 against zeros.
#[test]
fn the_similarity_of_one_column() {
    let mut one = [0.0; BANDS];
    one[0] = 1.0;
    let got = Patch::new(&[one]).like(&Patch::new(&[[0.0; BANDS]]));
    for (g, w) in got.iter().zip([0.000125225, 0.00875062, 1.0, 1.0]) {
        assert!((g - w).abs() < 1e-7, "{g} {w}");
    }
}

#[test]
fn more_damage_never_scores_better() {
    let x = music(2);
    let noisy = |level: f64| -> Vec<f64> {
        let n = music(3).into_iter().rev().zip(music(4));
        x.iter()
            .zip(n)
            .map(|(v, (a, b))| v + level * a * b)
            .collect()
    };
    let steps = [
        [22000.0, 16000.0, 12000.0, 8000.0, 5000.0].map(|hz| low_pass(&x, hz)),
        [0.1, 1.0, 10.0, 100.0, 1000.0].map(noisy),
    ];
    for damaged in steps {
        let got: Vec<f64> = damaged.iter().map(|y| mos(&x, y)).collect();
        println!("{got:?}");
        assert!(got[0] <= BEST + 1e-3 && got[4] < 3.5, "{got:?}");
        assert!(got.windows(2).all(|w| w[1] < w[0]), "{got:?}");
    }
}

/// The level and a delay are taken away before the comparison.
#[test]
fn level_and_delay_do_not_count() {
    let x = music(5);
    let quieter: Vec<f64> = x.iter().map(|v| v * 0.1).collect();
    assert!((mos(&x, &quieter) - BEST).abs() < 1e-3);
    let mut late = vec![0.0; 12_345];
    late.extend(&x);
    let got = mos(&x, &late);
    assert!(got > 4.6, "{got}");
}

/// 6 % faster, by leaving out 1 of about 18 pieces of 5 ms; and with a second cut out of the middle at the same speed.
#[test]
fn the_speed_is_found() {
    let mut x = music(8);
    x.extend(music(9).iter().rev());
    let piece = 240;
    let faster: Vec<f64> = (0..(x.len() as f64 / 1.06) as usize / piece)
        .flat_map(|i| {
            let from = (i as f64 * piece as f64 * 1.06) as usize;
            x[from..from + piece].to_vec()
        })
        .collect();
    let speed = |y: &[f64]| score(&x, y, &never).unwrap().speed.unwrap();
    let got = speed(&faster);
    assert!((got - 1.06).abs() < 0.015, "{got}");
    assert_eq!(speed(&x), 1.0);
    let half = x.len() / 2;
    let cut = [&x[..half], &x[half + RATE as usize..]].concat();
    let got = speed(&cut);
    assert!((got - 1.0).abs() < 0.01, "{got}");
}

#[test]
fn another_sound_scores_low() {
    let x = music(6);
    let noise: Vec<f64> = x
        .iter()
        .scan(1u32, |s, _| {
            *s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            Some(*s as f64 / u32::MAX as f64 - 0.5)
        })
        .collect();
    let got = mos(&x, &noise);
    assert!(got < 2.5, "{got}");
}

#[test]
fn what_cannot_be_scored_says_so() {
    let x = music(7);
    let fault = |a: &[f64], b: &[f64]| score(a, b, &never).unwrap_err();
    assert_eq!(fault(&x[..46_079], &x), Fault::TooShort);
    assert!(score(&x[..46_080], &x, &never).is_ok());
    assert_eq!(fault(&x, &x[..100]), Fault::TooShort);
    assert_eq!(fault(&vec![0.0; x.len()], &x), Fault::Silent);
    let mut bad = x.clone();
    bad[5] = f64::NAN;
    assert_eq!(fault(&x, &bad), Fault::NotFinite);
    assert_eq!(score(&x, &x, &|| true).unwrap_err(), Fault::Cancelled);
    // silence instead of the sound is the worst, not a fault
    assert_eq!(mos(&x, &vec![0.0; x.len()]), 1.0);
}

//! The figures of the `dr` command against answers that are known before the measurement: the signals of EBU Tech 3341 and 3342, the
//! filter table of ITU-R BS.1770, and signals calculated here. `content.rs` holds the same figures against the Python version.

mod ebu;

use audioproof::content::{k_filters, Acc, FULL_SCALE};
use serde_json::{Map, Value};
use std::f64::consts::PI;

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

/// The result for `x[channel]`, fed in pieces of an odd length.
fn read(x: &[&[f64]], fs: u32) -> Value {
    let (n, piece) = (x[0].len(), 100_003);
    let mut acc = Acc::new(x.len(), fs).unwrap();
    for from in (0..n).step_by(piece) {
        let to = (from + piece).min(n);
        let part: Vec<Vec<f64>> = x.iter().map(|c| c[from..to].to_vec()).collect();
        acc.update(&part, to == n);
    }
    acc.finish("signal", Map::new()).unwrap()
}

fn near(what: &str, r: &Value, key: &str, want: f64, below: f64, above: f64) {
    let got = r[key]
        .as_f64()
        .unwrap_or_else(|| panic!("{what}: no {key} in {r}"));
    assert!(
        got >= want - below - 1e-9 && got <= want + above + 1e-9,
        "{what}, {key}: reads {got}, is {want}, allowed -{below} +{above}"
    );
}

fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

#[test]
fn the_signals_of_the_ebu() {
    for fs in RATES {
        for c in &ebu::CASES {
            let x = c.samples(fs);
            let r = read(&[&x, &x], fs);
            println!("{} at {fs} Hz: {} is {}", c.name, r[c.key], c.answer);
            let what = format!("{} at {fs} Hz", c.name);
            near(&what, &r, c.key, c.answer, c.allowed.0, c.allowed.1);
            // what these signals allow without the tolerance of the document, which is made for simple meters
            let within = if c.key == "integrated_lufs" {
                0.05
            } else {
                0.03
            };
            near(&what, &r, c.key, c.answer, within, within);
        }
    }
}

/// Gain in dB of second-order sections (b0 b1 b2 a0 a1 a2) at `hz`.
fn gain(sections: &[[f64; 6]], hz: f64, fs: f64) -> f64 {
    let w = 2.0 * PI * hz / fs;
    let size = |c: &[f64]| {
        let re = c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos();
        let im = c[1] * w.sin() + c[2] * (2.0 * w).sin();
        re.hypot(im)
    };
    sections
        .iter()
        .map(|s| db(size(&s[..3]) / size(&s[3..])))
        .sum()
}

/// Tables 1 and 2 of ITU-R BS.1770-5, for 48 kHz.
const TABLE: [[f64; 6]; 2] = [
    [
        1.53512485958697,
        -2.69169618940638,
        1.19839281085285,
        1.0,
        -1.69065929318241,
        0.73248077421585,
    ],
    [1.0, -2.0, 1.0, 1.0, -1.99004745483398, 0.99007225036621],
];

/// At other rates the filter has to have the response that the table gives at 48 kHz.
#[test]
fn the_k_filter_is_that_of_the_recommendation() {
    for (got, want) in k_filters(48_000.0).iter().zip(&TABLE) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-12, "{got:?} is {want:?}");
        }
    }
    for fs in [32_000.0, 44_100.0, 88_200.0, 96_000.0, 176_400.0, 192_000.0] {
        for hz in [
            20.0, 40.0, 100.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 14_000.0, 20_000.0,
        ] {
            if hz < 0.46 * fs {
                let (got, want) = (gain(&k_filters(fs), hz, fs), gain(&TABLE, hz, 48_000.0));
                assert!(
                    (got - want).abs() < 0.05,
                    "{hz} Hz at {fs}: {got} dB, is {want}"
                );
            }
        }
    }
}

/// A 997 Hz sine at full scale in one channel is -3.01 LUFS, by the text of the recommendation; in both it is 3.01 dB more.
#[test]
fn one_channel_and_two() {
    let fs = 48_000;
    let x: Vec<f64> = (0..5 * fs)
        .map(|k| (2.0 * PI * 997.0 * k as f64 / fs as f64).sin())
        .collect();
    let quiet = vec![0.0; x.len()];
    let key = "integrated_lufs";
    near("mono", &read(&[&x], fs), key, -3.01, 0.01, 0.01);
    near("left", &read(&[&x, &quiet], fs), key, -3.01, 0.01, 0.01);
    near("both", &read(&[&x, &x], fs), key, 0.0, 0.01, 0.01);
}

/// Ten blocks of 3 s, two of them 10 dB louder. DR is the second highest peak of a block over the level of the loudest fifth, which are
/// those two; the peaks are single samples in quiet blocks.
#[test]
fn dynamic_range_peak_and_crest() {
    let fs = 48_000;
    let block = 3 * fs as usize;
    let loud = [2, 7];
    let sine = |level: f64, k: usize| amp(level) * (2.0 * PI * (k % 48) as f64 / 48.0).sin();
    let mut x: Vec<f64> = (0..10 * block)
        .map(|k| {
            let level = if loud.contains(&(k / block)) {
                -20.0
            } else {
                -30.0
            };
            sine(level, k)
        })
        .collect();
    let (highest, second) = (0.9, -0.5);
    x[4 * block + 1000] = highest;
    x[5 * block + 2000] = second;
    let r = read(&[&x], fs);
    let dr = db(-second) + 20.0;
    let got = r["dr_channels_db"][0].as_f64().unwrap();
    assert!((got - dr).abs() <= 0.0051, "{got} is {dr}");
    assert_eq!(r["dr"], dr.round() as i64);
    near("peak", &r, "sample_peak_dbfs", db(highest), 0.0051, 0.0051);
    // the power of the sines, 2 blocks of 10 at one level and 8 at the other, and of the two samples
    let power = (0.2 * amp(-20.0).powi(2) + 0.8 * amp(-30.0).powi(2)) / 2.0
        + (highest * highest + second * second) / x.len() as f64;
    let crest = db(highest) - 10.0 * power.log10();
    near("crest", &r, "crest_factor_db", crest, 0.0051, 0.0051);
    let sum = r["true_peak_dbtp"].as_f64().unwrap() - r["integrated_lufs"].as_f64().unwrap();
    near("peak to loudness", &r, "plr_db", sum, 0.0101, 0.0101);
}

/// Three samples in a row at full scale are a clipped run, two are not. One run lies across two pieces, one ends the file.
#[test]
fn clipped_runs() {
    let mut left = vec![0.1; 200_006];
    let mut right = left.clone();
    left[500..502].fill(1.0);
    left[1000..1003].fill(1.0);
    left[2000..2050].fill(-1.0);
    left[3000..3009].fill(FULL_SCALE - 1e-6);
    left[100_002..100_005].fill(1.0);
    right[1000..1003].fill(-1.0);
    right[200_003..].fill(1.0);
    assert_eq!(read(&[&left, &right], 48_000)["clipped_runs"], 5);
}

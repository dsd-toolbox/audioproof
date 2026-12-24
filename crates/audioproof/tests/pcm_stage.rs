//! The `pcm-stage` command: the built-in stage that changes nothing is clean, each planted fault reads back as its calculation
//! says, and a stage that does nothing useful is an error and never a figure.

use audioproof::analyse::a_weight_db;
use audioproof::control::NoControl;
use audioproof::device::Work;
use audioproof::error::Result;
use audioproof::pcm::PcmStream;
use audioproof::pcm_stage::{measure_rate, run, table, Target};
use audioproof::rng::Pcg64;
use audioproof::wav::{write_wav, Subtype};
use dsd_signal::Complex64;
use serde_json::{json, Value};
use std::f64::consts::PI;
use std::path::Path;

const LEVELS: [f64; 14] = [
    -1.0, -3.0, -6.0, -10.0, -20.0, -30.0, -40.0, -50.0, -60.0, -70.0, -80.0, -90.0, -95.0, -100.0,
];
const RATE: u32 = 44_100;

/// Measures a stage that reads the signal, changes it with `fault` and writes it in `kind`.
fn measured(
    rate: u32,
    kind: Subtype,
    target: Option<&Target>,
    fault: impl Fn(Vec<f64>) -> Vec<f64>,
) -> Result<Value> {
    let stage = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        write_wav(o, &[fault(x[0].clone())], rate, kind)
    };
    measure_rate(&stage, rate, target, &NoControl)
}

fn stage(kind: Subtype, fault: impl Fn(Vec<f64>) -> Vec<f64>) -> Value {
    measured(RATE, kind, None, fault).unwrap()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn near(got: &Value, want: f64, within: f64, what: &str) {
    let got = num(got);
    assert!((got - want).abs() <= within, "{what}: {got}, not {want}");
}

fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

/// A level error is read within the uncertainty that the floor gives it, which is the rounding of the 32-bit input at the lowest levels.
fn level_error_is(r: &Value, i: usize, want: f64, what: &str) {
    let l = &r["levels"][i];
    let within = num(&l["uncertainty_db"]) + 1e-6;
    near(
        &l["error_db"],
        want,
        within,
        &format!("{what}, level {}", l["input_dbfs"]),
    );
}

/// Peak amplitude of the bin `k` of `x`, whose length is the number of bins in a period of the rate.
fn bin(x: &[f64], k: usize) -> f64 {
    let n = x.len();
    let z: Complex64 = x
        .iter()
        .enumerate()
        .map(|(i, v)| Complex64::from_polar(*v, -2.0 * PI * ((k * i) % n) as f64 / n as f64))
        .sum();
    2.0 * z.norm() / n as f64
}

fn tone(level: f64) -> Vec<f64> {
    (0..RATE as usize)
        .map(|i| {
            10f64.powf(level / 20.0)
                * (2.0 * PI * ((1000 * i) % RATE as usize) as f64 / RATE as f64).cos()
        })
        .collect()
}

#[test]
fn the_stage_that_changes_nothing_is_clean_and_states_its_floor() {
    let r = run(None, &[RATE, 96_000], None, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["errors"]);
    assert_eq!(r["class"], "E");
    for p in r["rates"].as_array().unwrap() {
        near(&p["gain"]["gain_db"], 0.0, 1e-6, "gain");
        assert_eq!(p["gain"]["polarity_inverted"], false);
        assert_eq!(p["delay"]["samples"], 0);
        for i in 0..LEVELS.len() {
            level_error_is(p, i, 0.0, "reference");
            // a floor is stated for every level
            assert!(
                num(&p["levels"][i]["floor_db"]) < -150.0,
                "{}",
                p["levels"][i]
            );
        }
        assert!(p["linearity"]["falls_behind_above_dbfs"].is_null());
        assert!(p["linearity"]["falls_behind_below_dbfs"].is_null());
        for h in p["harmonics"].as_array().unwrap() {
            // nothing is there, and what is said is an upper limit
            assert_eq!(h["sum"]["at_floor"], true, "{h}");
            assert!(h["strongest_above_floor"].is_null(), "{h}");
            assert_eq!(h["orders"].as_array().unwrap().len(), 8);
        }
        let n = &p["noise"];
        assert_eq!(n["silent_input"]["exactly_zero"], true);
        assert_eq!(n["silent_input"]["dither_or_noise_present"], false);
        assert!(n["silent_input"]["statement"]
            .as_str()
            .unwrap()
            .contains("exactly zero"));
        // the 32-bit input of the test is the floor of a stage with a float output, -194 dBFS
        assert_eq!(n["next_to_tone"]["at_floor"], true, "{}", n["next_to_tone"]);
        // rounding of the 32-bit input, 1/12 step squared, in 19980 bins of the band: -194.85 dBFS at 44100 Hz
        let want = 10.0 * (4.0 * 2f64.powi(-62) / 12.0 / num(&p["rate_hz"]) * 19_980.0).log10();
        near(
            &n["next_to_tone"]["floor_db"],
            want,
            0.01,
            "floor of the 32-bit input",
        );
        let points = p["response"]["points"].as_array().unwrap();
        assert_eq!(points.len(), 31);
        for q in points {
            near(&q["db"], 0.0, 1e-5, "response");
        }
        assert!(num(&p["proof"]["largest_error_dbfs"]) < -180.0);
    }
    let text = table(&r);
    assert!(
        text.contains("44100 Hz") && text.contains("silent input"),
        "{text}"
    );
}

#[test]
fn a_gain_of_minus_6_db_is_found_everywhere() {
    let r = stage(Subtype::Float64, |y| y.iter().map(|v| v * 0.5).collect());
    near(&r["gain"]["gain_db"], -6.0206, 1e-4, "gain");
    near(&r["response"]["highest_db"], 0.0, 1e-5, "response");
    assert_eq!(r["gain"]["polarity_inverted"], false);
    // the output is half of the input: the level error is that of the gain, so none
    for i in 0..LEVELS.len() {
        level_error_is(&r, i, 0.0, "gain");
    }
    // the output at -100 dBFS is at -106 dBFS
    near(
        &r["levels"][13]["level_dbfs"],
        -100.0 - 6.0206,
        1e-4,
        "-100 dBFS",
    );
}

#[test]
fn inverted_polarity_and_a_delay_are_found() {
    let r = stage(Subtype::Float64, |y| {
        let mut z = vec![0.0; 100];
        z.extend(y[..y.len() - 100].iter().map(|v| -v));
        z
    });
    assert_eq!(r["gain"]["polarity_inverted"], true);
    near(
        &json!(num(&r["gain"]["phase_deg_at_1_khz"]).abs()),
        180.0,
        1e-3,
        "phase",
    );
    assert_eq!(r["delay"]["samples"], 100);
    near(
        &r["delay"]["ms"],
        100.0 * 1000.0 / RATE as f64,
        1e-9,
        "delay",
    );
    near(&r["gain"]["gain_db"], 0.0, 1e-5, "gain");
    // the same without inversion
    let r = stage(Subtype::Float64, |y| {
        let mut z = vec![0.0; 100];
        z.extend(&y[..y.len() - 100]);
        z
    });
    assert_eq!(r["gain"]["polarity_inverted"], false);
    assert_eq!(r["delay"]["samples"], 100);
}

/// y = x + a x^2 + b x^3: for a tone of amplitude A the 2nd harmonic is a A^2 / 2, the 3rd b A^3 / 4, the tone A + 3 b A^3 / 4.
#[test]
fn a_polynomial_reads_as_its_formula() {
    let (a, b) = (0.01, 0.02);
    let r = stage(Subtype::Float64, |y| {
        y.iter().map(|x| x + a * x * x + b * x * x * x).collect()
    });
    let gain = |amp: f64| 1.0 + 3.0 * b * amp * amp / 4.0;
    let reference = gain(0.1);
    for (i, l) in LEVELS.iter().enumerate() {
        let amp = 10f64.powf(l / 20.0);
        level_error_is(&r, i, db(gain(amp) / reference), "polynomial");
    }
    near(&r["gain"]["gain_db"], db(reference), 1e-5, "gain");
    for h in r["harmonics"].as_array().unwrap() {
        let amp = 10f64.powf(num(&h["input_dbfs"]) / 20.0);
        let want = |m: usize| match m {
            2 => a * amp * amp / 2.0,
            3 => b * amp.powi(3) / 4.0,
            _ => 0.0,
        };
        for o in h["orders"].as_array().unwrap() {
            let m = o["order"].as_u64().unwrap() as usize;
            if m <= 3 {
                // the level, as far as it is above its floor
                let level = db(want(m));
                if level > num(&o["floor_db"]) + 12.0 {
                    // the 32-bit input is rounded at -186 dBFS, and its error has lines of 3e-11 at most
                    let got =
                        10f64.powf((num(&o["level_dbfs"]) + num(&r["gain"]["gain_db"])) / 20.0);
                    assert!(
                        (got - want(m)).abs() < 3e-11 + 1e-6 * want(m),
                        "order {m} at {}: {got}, not {}",
                        h["input_dbfs"],
                        want(m)
                    );
                    assert_eq!(o["at_floor"], false);
                }
            } else {
                assert_eq!(o["at_floor"], true, "{o}");
                assert!(num(&o["level_dbfs"]) < -190.0, "{o}");
            }
        }
    }
    // at -1 dBFS the lines are far above the floor and the sum is their root of squares
    let top = &r["harmonics"][0];
    let amp = 10f64.powf(-1.0 / 20.0);
    near(
        &top["sum"]["level_dbfs"],
        db((0.5 * a * amp * amp).hypot(0.25 * b * amp.powi(3))) - num(&r["gain"]["gain_db"]),
        1e-3,
        "sum",
    );
    assert_eq!(top["strongest_above_floor"], 2);
    // nothing falls behind: the polynomial only lifts the level
    assert!(r["linearity"]["falls_behind_above_dbfs"].is_null());
}

/// A peaking equaliser (Audio EQ Cookbook): its response at each tone is the magnitude of its transfer function.
fn peaking(fs: f64, f0: f64, gain_db: f64, q: f64) -> ([f64; 3], [f64; 3]) {
    let big_a = 10f64.powf(gain_db / 40.0);
    let w0 = 2.0 * PI * f0 / fs;
    let alpha = w0.sin() / (2.0 * q);
    let a0 = 1.0 + alpha / big_a;
    (
        [
            (1.0 + alpha * big_a) / a0,
            -2.0 * w0.cos() / a0,
            (1.0 - alpha * big_a) / a0,
        ],
        [1.0, -2.0 * w0.cos() / a0, (1.0 - alpha / big_a) / a0],
    )
}

fn magnitude(b: &[f64; 3], a: &[f64; 3], fs: f64, hz: f64) -> f64 {
    let z = |k: f64| Complex64::from_polar(1.0, -2.0 * PI * hz / fs * k);
    let top = b[0] + b[1] * z(1.0) + b[2] * z(2.0);
    let bottom = a[0] + a[1] * z(1.0) + a[2] * z(2.0);
    (top / bottom).norm()
}

fn filter(b: &[f64; 3], a: &[f64; 3], x: &[f64]) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = b[0] * v + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}

fn equaliser() -> impl Fn(Vec<f64>) -> Vec<f64> {
    let (b, a) = peaking(RATE as f64, 3000.0, 6.0, 1.0);
    move |y| filter(&b, &a, &y)
}

/// The response in dB relative to 1 kHz that the formula gives at `hz`.
fn formula(hz: f64) -> f64 {
    let (b, a) = peaking(RATE as f64, 3000.0, 6.0, 1.0);
    db(magnitude(&b, &a, RATE as f64, hz) / magnitude(&b, &a, RATE as f64, 1000.0))
}

#[test]
fn an_equaliser_reads_as_its_formula() {
    let r = stage(Subtype::Float64, equaliser());
    let points = r["response"]["points"].as_array().unwrap();
    assert_eq!(points.len(), 31);
    assert!(num(&points[0]["hz"]) <= 20.0 && num(&points[30]["hz"]) >= 19_800.0);
    for q in points {
        let hz = num(&q["hz"]);
        near(&q["db"], formula(hz), 2e-4, &format!("response at {hz}"));
        assert!(num(&q["uncertainty_db"]) < 1e-6);
    }
    // the peak is +6 dB at 3 kHz, less the response at 1 kHz
    assert!(num(&r["response"]["highest_db"]) > 3.0);
    // a gain at 1 kHz is that of the formula, in dB; the stage is linear
    near(
        &r["gain"]["gain_db"],
        db(magnitude(
            &peaking(44_100.0, 3000.0, 6.0, 1.0).0,
            &peaking(44_100.0, 3000.0, 6.0, 1.0).1,
            44_100.0,
            1000.0,
        )),
        1e-4,
        "gain",
    );
    for i in 0..LEVELS.len() {
        level_error_is(&r, i, 0.0, "equaliser");
    }
}

fn target_of(f: impl Fn(f64) -> f64) -> Target {
    let text: String = [
        20.0, 40.0, 80.0, 160.0, 320.0, 640.0, 1000.0, 1500.0, 2000.0, 2500.0, 3000.0, 3500.0,
        4000.0, 5000.0, 6500.0, 8000.0, 10000.0, 13000.0, 16000.0, 20000.0,
    ]
    .iter()
    .map(|&hz| format!("{hz},{}\n", f(hz)))
    .collect();
    Target::parse(&format!("# an equaliser\n\n{text}")).unwrap()
}

#[test]
fn a_target_that_matches_reads_close_to_zero_and_a_wrong_one_reads_its_deviation() {
    // the formula between the points of the target is a curve, and the target a straight line over log frequency: a dense target is close
    let dense: String = (0..400)
        .map(|i| {
            let hz = 20.0 * 1000f64.powf(i as f64 / 399.0);
            format!("{hz:.4}, {:.6}  # comment\n", formula(hz))
        })
        .collect();
    let target = Target::parse(&dense).unwrap();
    let r = measured(RATE, Subtype::Float64, Some(&target), equaliser()).unwrap();
    let t = &r["response"]["target"];
    assert_eq!(t["judged"], false);
    assert!(num(&t["largest_deviation_db"]).abs() < 5e-3, "{t}");
    assert_eq!(t["points_compared"], 31);
    // the same target 3 dB too high everywhere: -3 dB, at every point
    let high: String = dense
        .lines()
        .map(|l| {
            let (hz, rest) = l.split_once(',').unwrap();
            let d: f64 = rest.split('#').next().unwrap().trim().parse().unwrap();
            format!("{hz},{}\n", d + 3.0)
        })
        .collect();
    let r = measured(
        RATE,
        Subtype::Float64,
        Some(&Target::parse(&high).unwrap()),
        equaliser(),
    )
    .unwrap();
    let t = &r["response"]["target"];
    near(&t["largest_deviation_db"], -3.0, 5e-3, "planted deviation");
    for d in t["deviations"].as_array().unwrap() {
        near(&d[1], -3.0, 5e-3, "every point");
    }
    // a flat stage against a straight line from 0 dB at 20 Hz to -6 dB at 20 kHz: the deviation is the line, largest at the top
    let slope = target_of(|hz| -6.0 * (hz / 20.0).ln() / 1000f64.ln());
    let r = measured(RATE, Subtype::Float64, Some(&slope), |y| y).unwrap();
    let t = &r["response"]["target"];
    let at = num(&t["at_hz"]);
    assert!(at > 19_000.0 && at <= 20_000.0, "{t}");
    near(
        &t["largest_deviation_db"],
        6.0 * (at / 20.0).ln() / 1000f64.ln(),
        1e-4,
        "log-frequency line",
    );
    // the points above the last of the target are not compared
    let short = Target::parse("20,0\n1000,0\n").unwrap();
    let r = measured(RATE, Subtype::Float64, Some(&short), |y| y).unwrap();
    let t = &r["response"]["target"];
    assert!(
        num(&t["points_outside_target"]) > 5.0 && num(&t["points_compared"]) > 5.0,
        "{t}"
    );
    near(&t["largest_deviation_db"], 0.0, 1e-5, "flat");
}

#[test]
fn a_broken_target_is_an_error() {
    for (text, why) in [
        ("", "at least two"),
        ("100,0\n", "at least two"),
        ("100,0\n200\n", "line 2"),
        ("100,0\nabc,1\n", "not a number"),
        ("100,0\n200,nan\n", "not a number"),
        ("100,0\n200,inf\n", "not a number"),
        ("100,0\n100,1\n", "have to rise"),
        ("200,0\n100,1\n", "have to rise"),
        ("0,0\n100,1\n", "above 0"),
        ("-5,0\n100,1\n", "above 0"),
        ("100,0,5\n200,1\n", "not a number"),
    ] {
        let e = Target::parse(text)
            .err()
            .unwrap_or_else(|| panic!("{text:?} was accepted"));
        assert!(e.to_string().contains(why), "{text:?}: {e}");
    }
    assert!(Target::load(Path::new("/this/file/is/not/there")).is_err());
    // a target that no measured frequency lies in
    let far = Target::parse("30000,0\n40000,0\n").unwrap();
    let e = measured(RATE, Subtype::Float64, Some(&far), |y| y).unwrap_err();
    assert!(e.to_string().contains("no measured frequency"), "{e}");
}

/// Hard clipping at 0.5 (-6.02 dBFS): the tones at -1 and -3 dBFS are cut, the one at -6 dBFS is not (peak 0.501).
#[test]
fn hard_clipping_is_found_where_it_begins() {
    let r = stage(Subtype::Float64, |y| {
        y.iter().map(|v| v.clamp(-0.5, 0.5)).collect()
    });
    near(
        &r["linearity"]["falls_behind_above_dbfs"],
        -3.0,
        0.0,
        "clipping begins",
    );
    assert!(r["linearity"]["falls_behind_below_dbfs"].is_null());
    // the harmonics of a sine cut at 0.5, calculated over one period of 20000 points
    let a = 10f64.powf(-1.0 / 20.0);
    let cut: Vec<f64> = (0..20_000)
        .map(|i| (a * (2.0 * PI * i as f64 / 20_000.0).cos()).clamp(-0.5, 0.5))
        .collect();
    for (m, o) in r["harmonics"][0]["orders"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let want = bin(&cut, m + 2);
        if want > 1e-9 {
            near(
                &o["level_dbfs"],
                db(want),
                5e-3,
                &format!("order {} of the clipped tone", m + 2),
            );
        } else {
            // a symmetric cut has no even harmonics
            assert_eq!(o["at_floor"], true, "{o}");
        }
    }
    near(
        &r["levels"][0]["error_db"],
        db(bin(&cut, 1) / a) - num(&r["gain"]["gain_db"]),
        5e-3,
        "level at -1 dBFS",
    );
    // the clipped tone at -1 dBFS has its third harmonic far above the floor: clipping shows
    assert_eq!(r["harmonics"][0]["orders"][1]["at_floor"], false);
    assert_eq!(r["harmonics"][0]["strongest_above_floor"], 3);
}

/// Rounds to 16 bits, with TPDF dither of the width of one step on each side: `dither` is the seed, or `None`.
fn sixteen(dither: Option<u64>) -> impl Fn(Vec<f64>) -> Vec<f64> {
    move |y| {
        let q = 2f64.powi(-15);
        let mut rng = dither.map(Pcg64::seed);
        y.iter()
            .map(|v| {
                let d = rng.as_mut().map_or(0.0, |r| r.random() - r.random());
                (v / q + d).round() * q
            })
            .collect()
    }
}

/// Mean square of the bins 20 to 20000 less the ones in `skip`, for white noise of variance `var`; as dBFS of a sine.
fn white(var: f64, skip: &[usize], weighted: bool) -> f64 {
    let n = RATE as f64;
    let sum: f64 = (20..=20_000usize)
        .filter(|b| !skip.contains(b))
        .map(|b| {
            if weighted {
                10f64.powf(a_weight_db(b as f64) / 10.0)
            } else {
                1.0
            }
        })
        .sum();
    10.0 * (2.0 * 2.0 * var / n * sum).log10()
}

/// Rounding with TPDF dither has the noise power of 1/4 step squared, whatever the signal.
#[test]
fn dither_gives_a_quarter_step_squared_of_noise() {
    let q2 = 2f64.powi(-30);
    let r = stage(Subtype::Pcm16, sixteen(Some(7)));
    assert_eq!(r["output_format"]["bits"], 16);
    let silent = &r["noise"]["silent_input"];
    assert_eq!(silent["exactly_zero"], false);
    assert_eq!(silent["dither_or_noise_present"], true);
    assert!(silent["statement"]
        .as_str()
        .unwrap()
        .contains("gives noise"));
    near(
        &silent["level_dbfs"],
        white(q2 / 4.0, &[], false),
        0.15,
        "silent noise",
    );
    near(
        &silent["a_weighted_dbfs"],
        white(q2 / 4.0, &[], true),
        0.15,
        "silent noise, A-weighted",
    );
    assert_eq!(silent["at_floor"], false, "{silent}");
    // next to a tone of -60 dBFS it is the same, less the bin of the tone
    let tone = &r["noise"]["next_to_tone"];
    near(
        &tone["level_dbfs"],
        white(q2 / 4.0, &[1000], false),
        0.15,
        "noise next to a tone",
    );
    near(
        &tone["a_weighted_dbfs"],
        white(q2 / 4.0, &[1000], true),
        0.15,
        "A-weighted",
    );
    // the floor is the rounding of a 16-bit file alone, 1/12 step squared: 4.77 dB less
    near(
        &tone["floor_db"],
        white(q2 / 12.0, &[1000], false),
        0.05,
        "floor",
    );
    // the density is the same in every third octave, white noise; the lowest bands hold only a few bins
    let density = 10.0 * (4.0 * q2 / 4.0 / RATE as f64).log10();
    let bands = tone["third_octaves"].as_array().unwrap();
    assert!(bands.len() >= 29, "{} bands", bands.len());
    for b in bands {
        // the mean of w bins of noise has a spread of 4.34 / sqrt(w) dB; five times that is allowed
        let width = num(&b["to_hz"]) - num(&b["from_hz"]) + 1.0;
        let allowed = 5.0 * 4.343 / width.sqrt();
        near(
            &b["density_dbfs_per_hz"],
            density,
            allowed,
            &format!("density at {}", b["centre_hz"]),
        );
    }
    // the wide bands, which hold most bins, are within 0.1 dB of it on average
    let wide: Vec<f64> = bands
        .iter()
        .filter(|b| num(&b["to_hz"]) - num(&b["from_hz"]) > 200.0)
        .map(|b| num(&b["density_dbfs_per_hz"]))
        .collect();
    near(
        &json!(wide.iter().sum::<f64>() / wide.len() as f64),
        density,
        0.25,
        "mean density",
    );
    // nothing is a line, and the output is linear to the bottom
    for h in r["harmonics"].as_array().unwrap() {
        assert!(h["strongest_above_floor"].is_null(), "{h}");
    }
    assert!(
        r["linearity"]["falls_behind_below_dbfs"].is_null(),
        "{}",
        r["linearity"]
    );
    assert!(r["linearity"]["falls_behind_above_dbfs"].is_null());
    near(&r["gain"]["gain_db"], 0.0, 0.01, "gain");
}

#[test]
fn rounding_without_dither_makes_harmonics_that_dither_does_not() {
    let plain = stage(Subtype::Pcm16, sixteen(None));
    let dithered = stage(Subtype::Pcm16, sixteen(Some(11)));
    let q = 2f64.powi(-15);
    for (h, level) in plain["harmonics"].as_array().unwrap().iter().zip(HARMONICS) {
        assert_eq!(h["input_dbfs"], level);
        // the rounding of the tone, calculated here, and its bins
        let rounded: Vec<f64> = tone(level).iter().map(|v| (v / q).round() * q).collect();
        for o in h["orders"].as_array().unwrap() {
            let m = o["order"].as_u64().unwrap() as usize;
            let want = bin(&rounded, 1000 * m);
            if want > 1e-9 {
                near(
                    &o["level_dbfs"],
                    db(want),
                    0.01,
                    &format!("order {m} at {level}"),
                );
            }
        }
    }
    // at -90 dBFS the tone is 1.04 steps: a pulse train with odd harmonics
    let (p, d) = (&plain["harmonics"][3], &dithered["harmonics"][3]);
    assert_eq!(p["input_dbfs"], -90.0);
    assert_eq!(p["sum"]["at_floor"], false, "{p}");
    assert_eq!(d["sum"]["at_floor"], true, "{d}");
    assert!(
        num(&p["sum"]["level_dbfs"]) > num(&d["sum"]["level_dbfs"]) + 20.0,
        "{p} {d}"
    );
    let sim = bin_levels(-90.0);
    let strongest = (2..=9)
        .max_by(|a, b| sim[a - 2].total_cmp(&sim[b - 2]))
        .unwrap();
    assert_eq!(p["strongest_above_floor"], strongest);
    // a tone of 0.33 step is rounded to nothing: the level step shows in the linearity, the dithered one has none
    assert!(
        plain["levels"][13]["level_dbfs"].is_null(),
        "{}",
        plain["levels"][13]
    );
    assert!(dithered["linearity"]["falls_behind_below_dbfs"].is_null());
    // the level at each input, against the rounding calculated here
    let reference = bin(
        &tone(-20.0)
            .iter()
            .map(|v| (v / q).round() * q)
            .collect::<Vec<_>>(),
        1000,
    );
    for (i, l) in LEVELS.iter().enumerate() {
        let got = bin(
            &tone(*l)
                .iter()
                .map(|v| (v / q).round() * q)
                .collect::<Vec<_>>(),
            1000,
        );
        if got > 0.0 {
            near(
                &plain["levels"][i]["error_db"],
                db(got / 10f64.powf(l / 20.0) / (reference / 0.1)),
                0.01,
                &format!("level at {l}"),
            );
        }
    }
    // the highest level below the reference that is more than 0.1 dB behind, from the rounding calculated here: -80 dBFS reads
    // -0.18 dB, -70 dBFS -0.06 dB; -90 and -95 dBFS read high, and -100 dBFS is rounded to nothing
    let behind = |l: f64| {
        let got = bin(
            &tone(l)
                .iter()
                .map(|v| (v / q).round() * q)
                .collect::<Vec<_>>(),
            1000,
        );
        got == 0.0 || db(got / 10f64.powf(l / 20.0) / (reference / 0.1)) < -0.1
    };
    let want = LEVELS
        .iter()
        .copied()
        .filter(|l| *l < -20.0 && behind(*l))
        .fold(f64::MIN, f64::max);
    assert_eq!(want, -80.0);
    assert_eq!(plain["linearity"]["falls_behind_below_dbfs"], want);
    // a silent input stays silent without dither
    assert_eq!(plain["noise"]["silent_input"]["exactly_zero"], true);
    assert_eq!(
        plain["noise"]["silent_input"]["dither_or_noise_present"],
        false
    );
}

fn bin_levels(level: f64) -> Vec<f64> {
    let q = 2f64.powi(-15);
    let rounded: Vec<f64> = tone(level).iter().map(|v| (v / q).round() * q).collect();
    (2..=9).map(|m| bin(&rounded, 1000 * m)).collect()
}

const HARMONICS: [f64; 5] = [-1.0, -60.0, -80.0, -90.0, -100.0];

#[test]
fn a_constant_offset_is_not_noise() {
    let r = stage(Subtype::Float64, |y| y.iter().map(|v| v + 1e-3).collect());
    let s = &r["noise"]["silent_input"];
    assert_eq!(s["exactly_zero"], false);
    near(&s["dc_offset"], 1e-3, 1e-9, "offset");
    assert_eq!(s["dither_or_noise_present"], false);
    assert!(
        s["statement"].as_str().unwrap().contains("no more than"),
        "{s}"
    );
}

/// Nothing measured is never a pass: each of these is an error with a sentence, and no figure.
#[test]
fn a_stage_that_does_nothing_useful_is_an_error_never_a_figure() {
    let fails = |kind: Subtype, fault: &dyn Fn(Vec<f64>) -> Vec<f64>, words: &str| {
        let e = measured(RATE, kind, None, fault).unwrap_err();
        assert!(e.to_string().contains(words), "{words}: {e}");
    };
    fails(
        Subtype::Float64,
        &|y| vec![0.0; y.len()],
        "the impulse is not in the output",
    );
    fails(Subtype::Float64, &|y| y[..y.len() / 20].to_vec(), "samples");
    fails(
        Subtype::Float64,
        &|y| y[..y.len() - 30_000].to_vec(),
        "samples",
    );
    fails(
        Subtype::Float64,
        &|mut y| {
            y.extend(vec![0.0; 3 * RATE as usize]);
            y
        },
        "samples",
    );
    fails(
        Subtype::Float64,
        &|mut y| {
            y[200_000] = f64::NAN;
            y
        },
        "not a ",
    );
    fails(
        Subtype::Float64,
        &|mut y| {
            y[200_000] = f64::INFINITY;
            y
        },
        "not a ",
    );
    // the 1 kHz tone is missing, the rest is there
    fails(
        Subtype::Float64,
        &|mut y| {
            y[RATE as usize * 6..RATE as usize * 8].fill(0.0);
            y
        },
        "tone is not in the output",
    );
    // far too early: the impulse is not where it can be
    fails(
        Subtype::Float64,
        &|y| {
            y[RATE as usize..]
                .iter()
                .chain(&[0.0; 44_100])
                .copied()
                .collect()
        },
        "the impulse is not in the output",
    );
    // far too late
    fails(
        Subtype::Float64,
        &|y| {
            let mut z = vec![0.0; 30_000];
            z.extend(&y[..y.len() - 30_000]);
            z
        },
        "the impulse is not in the output",
    );
    // other channel count, wrong rate, no file at all
    let two = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        write_wav(o, &[x[0].clone(), x[0].clone()], rate, Subtype::Float64)
    };
    let e = measure_rate(&two, RATE, None, &NoControl).unwrap_err();
    assert!(e.to_string().contains("wrote 2"), "{e}");
    let half = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        write_wav(o, &[x[0].clone()], rate / 2, Subtype::Float64)
    };
    let e = measure_rate(&half, RATE, None, &NoControl).unwrap_err();
    assert!(e.to_string().contains("wrote 22050 Hz"), "{e}");
    let nothing = |_: &Path, _: &Path, _: u32, _: &mut Work| Ok(());
    let e = measure_rate(&nothing, RATE, None, &NoControl).unwrap_err();
    assert!(e.to_string().contains("wrote no output file"), "{e}");
    let broken =
        |_: &Path, o: &Path, _: u32, _: &mut Work| Ok(std::fs::write(o, b"not a wave file")?);
    assert!(measure_rate(&broken, RATE, None, &NoControl).is_err());
}

#[test]
fn rates_and_commands_that_cannot_be_measured_are_named() {
    let r = run(None, &[8_000, 1_000_000], None, &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 2);
    assert!(r["rates"].as_array().unwrap().is_empty());
    assert!(r["errors"][0]["error"]
        .as_str()
        .unwrap()
        .contains("32000 to 768000"));
    let e = run(Some("stage {input}"), &[RATE], None, &NoControl).unwrap_err();
    assert!(e.to_string().contains("{output}"), "{e}");
    let e = run(Some("stage {output}"), &[RATE], None, &NoControl).unwrap_err();
    assert!(e.to_string().contains("{input}"), "{e}");
    // a program that is not there
    let r = run(
        Some("/this/program/is/not/there {input} {output}"),
        &[RATE],
        None,
        &NoControl,
    )
    .unwrap();
    assert!(
        r["errors"][0]["error"]
            .as_str()
            .unwrap()
            .contains("did not start"),
        "{}",
        r["errors"]
    );
    let text = table(&r);
    assert!(
        text.contains("NOT MEASURED") && !text.contains("gain"),
        "{text}"
    );
}

#[test]
fn other_rates_work() {
    for rate in [48_000, 96_000, 192_000] {
        let r = measured(rate, Subtype::Float64, None, |y| {
            y.iter().map(|v| v * 0.5).collect()
        })
        .unwrap();
        near(
            &r["gain"]["gain_db"],
            -6.0206,
            1e-4,
            &format!("gain at {rate}"),
        );
        assert_eq!(r["rate_hz"], rate);
        let top = r["response"]["points"].as_array().unwrap().last().unwrap()["hz"].clone();
        assert!(num(&top) <= 20_000.0 && num(&top) >= 19_000.0, "{top}");
    }
}

/// The command line runs a real program: `cp` copies the 32-bit file, which is a stage that changes nothing.
#[cfg(all(unix, feature = "cli"))]
#[test]
fn a_command_is_measured_and_a_failing_one_ends_with_status_1() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("r.json");
    let go = |command: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(["pcm-stage", "--rates", "44100", "-o"])
            .arg(&out)
            .args(["--command", command])
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    };
    let (code, text, err) = go("cp {input} {output}");
    assert_eq!(code, Some(0), "{err}");
    assert!(
        text.contains("silent input") && text.contains("exactly zero"),
        "{text}"
    );
    let r: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(r["rates"][0]["output_format"]["bits"], 32);
    near(&r["rates"][0]["gain"]["gain_db"], 0.0, 1e-6, "gain");
    let (code, text, err) = go("false {input} {output}");
    assert_eq!(code, Some(1), "{text}");
    assert!(
        err.contains("44100 Hz:") && text.contains("NOT MEASURED"),
        "{err}"
    );
    let r: Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert!(r["rates"].as_array().unwrap().is_empty());
}

#[cfg(feature = "cli")]
#[test]
fn the_built_in_stage_and_a_broken_target_through_the_command_line() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("t.txt");
    let go = |text: &str| {
        std::fs::write(&target, text).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(["pcm-stage", "--reference", "--rates", "44100", "--target"])
            .arg(&target)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    };
    let (code, text, err) = go("# flat\n20,0\n20000,0\n");
    assert_eq!(code, Some(0), "{err}");
    assert!(text.contains("not judged"), "{text}");
    let (code, text, err) = go("20,0\n");
    assert_eq!(code, Some(1), "{text}");
    assert!(
        err.contains("at least two") && !err.contains("panicked"),
        "{err}"
    );
}

/// A stage that turns the level down must not look better for it: noise and harmonics are referred to the input.
#[test]
fn figures_are_referred_to_the_input_level() {
    // y = g (x + 0.01 x^2 + noise): everything, noise included, follows the gain, so the figures must not move
    let noisy = |g_db: f64| {
        let g = 10f64.powf(g_db / 20.0);
        stage(Subtype::Float64, move |y| {
            let mut rng = Pcg64::seed(5);
            y.iter()
                .map(|x| g * (x + 0.01 * x * x + 2e-5 * (rng.random() - 0.5)))
                .collect()
        })
    };
    let runs: Vec<(f64, Value)> = [-12.0, 0.0, 6.0].iter().map(|g| (*g, noisy(*g))).collect();
    // uniform noise of width 2e-5 has the variance 2e-5^2 / 12
    let want = white(4e-10 / 12.0, &[1000], false);
    for (g, r) in &runs {
        near(
            &r["gain"]["gain_db"],
            *g + 20.0 * (1.0 + 3.0 * 0.0 / 4.0f64).log10(),
            1e-3,
            "gain stated",
        );
        near(
            &r["noise"]["referred_to_input_gain_db"],
            num(&r["gain"]["gain_db"]),
            0.0,
            "stated beside the noise",
        );
        let n = &r["noise"]["next_to_tone"];
        // the 2nd harmonic of the tone at -60 dBFS (5e-9) is far below the noise
        near(&n["level_dbfs"], want, 0.15, &format!("noise at {g} dB"));
        let h = &r["harmonics"][0]["orders"][0];
        near(
            &h["level_dbfs"],
            db(0.01 * 10f64.powf(-1.0 / 20.0).powi(2) / 2.0),
            1e-3,
            &format!("2nd harmonic at {g} dB"),
        );
    }
    // a 16-bit stage with TPDF dither that also turns the level down by 12 dB: 12 dB more noise than without
    let dithered = |g_db: f64| {
        let g = 10f64.powf(g_db / 20.0);
        let round = sixteen(Some(3));
        stage(Subtype::Pcm16, move |y| {
            round(y.iter().map(|v| v * g).collect())
        })
    };
    let (flat, down) = (dithered(0.0), dithered(-12.0));
    let level = |r: &Value, k: &str| num(&r["noise"]["silent_input"][k]);
    near(
        &json!(level(&down, "level_dbfs") - level(&flat, "level_dbfs")),
        12.0,
        0.15,
        "12 dB more noise",
    );
    near(
        &json!(level(&down, "a_weighted_dbfs") - level(&flat, "a_weighted_dbfs")),
        12.0,
        0.15,
        "A-weighted",
    );
    // the floor of the integer output rises with the attenuation, and shows
    near(
        &json!(level(&down, "floor_db") - level(&flat, "floor_db")),
        12.0,
        0.01,
        "floor",
    );
    near(&down["gain"]["gain_db"], -12.0, 0.01, "gain");
}

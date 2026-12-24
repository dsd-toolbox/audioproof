//! The reference chain's floor and numpy's random numbers against the recorded Python results.
mod common;
use common::*;
use dsd_measure::control::NoControl;
use dsd_measure::floor;
use dsd_measure::rng::Pcg64;
use serde_json::Value;

#[test]
fn rng_matches_numpy_bit_for_bit() {
    let v = Vectors::load("floor");
    for c in v.of("rng") {
        let seed = c["args"]["seed"].as_u64().unwrap();
        let want = v.out(c, "r");
        let mut r = Pcg64::seed(seed);
        let got: Vec<f64> = (0..want.len()).map(|_| r.random()).collect();
        assert!(got == want, "seed {seed}");
    }
}

fn variants(prefix: &str) -> Vec<Value> {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/floor_floor.json");
    let all = serde_json::from_slice::<Value>(&std::fs::read(p).unwrap()).unwrap();
    (0..4)
        .map(|k| all[format!("{prefix}_{k}")].clone())
        .collect()
}

/// The modulator is chaotic: the bit stream of Rust (interpolation differs from scipy's in the last bits) is another realisation
/// of the same noise, so the noise-limited figures are compared with the spread of four Python realisations, widened by 3 times
/// that spread and one printed unit. Four runs can lie close together by chance (0.3 dB for a figure that moves over 2.2 dB), and
/// another system computes the test signals with other last digits. So the widening is at least 1.5 times the range of 24 runs
/// whose inputs differ by 1e-12 each (`floor_inputs.json`): about as rare a miss as the rule of `parity_quick.rs` allows. The decoder-alone figures sit at -280 dB (the arithmetic's own noise): 3 dB.
#[test]
fn reference_floor_matches_python() {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/floor_inputs.json");
    let inputs: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let num = |v: &Value| v.as_f64().unwrap();
    for rate in [2822400u32, 5644800] {
        let got = floor::reference_floor(rate, &NoControl).unwrap();
        let vs = variants(&format!("ref_{rate}"));
        let (mut g, mut vs2) = (got.clone(), vs.clone());
        let mut ga = g["decoder_alone"].take();
        let mut alone: Vec<Value> = vs2.iter_mut().map(|v| v["decoder_alone"].take()).collect();
        // Python's is 8 to 13 dB too good: its test tones cancelled in pairs. Ours is held against the filters' taps in
        // src/floor.rs.
        for v in alone.iter_mut().chain([&mut ga]) {
            v.as_object_mut()
                .unwrap()
                .remove("alias_rejection_db")
                .unwrap();
        }
        in_envelope_min(&format!("ref_{rate}"), &g, &vs2, 3.0, 0.0100001, &|k, _| {
            inputs[k]
                .as_array()
                .map_or(0.15, |r| 1.5 * (num(&r[1]) - num(&r[0])))
        });
        let mut worst = (0.0, String::new());
        same_json("decoder_alone", &ga, &alone[0], 3.0, 0.0, &mut worst);
        println!(
            "decoder_alone (3 dB): worst {:.3} of the allowed at {}",
            worst.0, worst.1
        );
    }
}

/// Design floor is reported as the median and min-max range over 8 input-scaled realisations in both Rust and the Python oracle.
/// Because the peak-level chaotic loop is sensitive to last-bit NTF coefficient rounding (Rust's `design_ntf` differs from numpy's
/// LAPACK result by 1-4 ulp), the Rust-vs-Python tolerance for each median is derived directly from the measured spreads:
/// `max(rust_half_range, python_half_range, python_ntf_ulp_half_range) + rounding_unit`.
/// No flat constant tolerance is used. A single design-floor figure carries about +-1 dB of modulator variation.
#[test]
fn design_floor_matches_python() {
    let got = floor::design_floor(2822400, 8, 1.3, 88200, &NoControl).unwrap();
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/floor_floor.json");
    let all: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let want = &all["design_2822400_8_1.3"];
    let ulp = &all["design_2822400_8_1.3_ntf_ulp"];

    assert_eq!(got["runs"], 8);
    assert_eq!(want["runs"], 8);
    assert_eq!(got["stable"], want["stable"]);
    assert!(got["text"].as_str().unwrap().contains("8 runs"));
    println!("rust design_floor:   {}", got["text"].as_str().unwrap());
    println!("python design_floor: {}", want["text"].as_str().unwrap());

    let half = |r: &Value| 0.5 * (r[1].as_f64().unwrap() - r[0].as_f64().unwrap());
    for (key, unit) in [
        ("thd_db", 0.01),
        ("thdn_db", 0.01),
        ("sinad_db", 0.01),
        ("lobe_noise_db", 0.1),
    ] {
        let g = got[key].as_f64().unwrap();
        let w = want[key].as_f64().unwrap();
        let hr_r = half(&got["ranges"][key]);
        let hr_p = half(&want["ranges"][key]);
        let hr_u = half(&ulp[key]);
        let tol = hr_r.max(hr_p).max(hr_u) + unit;
        let diff = (g - w).abs();
        println!("design {key}: rust {g:.2} vs py {w:.2} (diff {diff:.2}, tol {tol:.2} from half-ranges rust {hr_r:.2}, py {hr_p:.2}, ntf_ulp {hr_u:.2})");
        assert!(
            diff <= tol,
            "design {key}: |{g} - {w}| = {diff} > tol {tol}"
        );
    }
}

/// The same bits in, the same figures out: the decoder and `tone_metrics` on the Python modulator's own output.
#[test]
fn decoder_and_analysis_on_python_bits() {
    let v = Vectors::load("floor_bits");
    let c = &v.cases[0];
    let n = c["args"]["n"].as_u64().unwrap() as usize;
    let bits = v.bits(&c["bits"], n);
    let y = dsd_measure::decode::decode(&bits, 2822400, 352800, 20000.0).unwrap();
    check("decode", &y, &v.out(c, "y"), 1e-12);
    let f0 = c["args"]["f0"].as_f64().unwrap();
    let m = dsd_measure::analyse::tone_metrics(
        floor::slice(&y, -(1 << 18) - 3000, -3000),
        352800.0,
        f0,
        1 << 18,
        (20.0, 20000.0),
        9,
        None,
    );
    let mut worst = (0.0, String::new());
    same_json("tone", &m, &c["args"]["metrics"], 1e-9, 1e-9, &mut worst);
    println!(
        "python bits: worst {:.3e} of the allowed at {}",
        worst.0, worst.1
    );
}

/// Diagnostic: Rust's own spread over realisations (input scaled by 1 + k*1e-12).
#[test]
#[ignore]
fn design_floor_spread() {
    for k in 0..8 {
        let g = floor::design_floor_h(2822400, 8, 1.3, 88200, 1.0 + k as f64 * 1e-12, &NoControl)
            .unwrap();
        println!(
            "k={k} thd {} thdn {} lobe {} stable {}",
            g["thd_db"], g["thdn_db"], g["lobe_noise_db"], g["stable"]
        );
    }
}

/// Diagnostic (needs bigdata/peakdbg from oracle/gen_peakdbg.py): the stages of the design floor on the Python run's own data.
#[test]
#[ignore]
fn peak_stages() {
    use dsd_measure::modulator::{design_ntf, dsm_run, interpolate, DsmState};
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bigdata/peakdbg");
    let cases: Vec<Value> =
        serde_json::from_slice(&std::fs::read(format!("{p}.json")).unwrap()).unwrap();
    let v = Vectors {
        cases,
        bin: std::fs::read(format!("{p}.bin")).unwrap(),
    };
    let c = &v.cases[0];
    let (x, b, a) = (v.inp(c, "x"), v.inp(c, "b"), v.inp(c, "a"));
    let (rb, ra) = design_ntf(8, 1.3, 2822400.0, 20000.0);
    println!("ntf b {:?} a {:?}", cmp(&rb, &b), cmp(&ra, &a));
    let up = v.out(c, "up");
    let ru = interpolate(&x, 32).unwrap();
    println!("interpolate: {:?}", cmp(&ru, &up));
    let pbits = v.out(c, "bits");
    let mut st = DsmState::new(8);
    let mut bits = vec![0i8; up.len()];
    let mut wmax = 0.0;
    let over = dsm_run(&up, &mut bits, &b, &a, &mut st, 2.0, &mut wmax);
    let diff = bits
        .iter()
        .zip(&pbits)
        .filter(|(x, y)| **x as f64 != **y)
        .count();
    println!(
        "modulator on python input and ntf: bits differ {diff} of {}, over {over}, wmax {wmax}",
        bits.len()
    );
    let mut st = DsmState::new(8);
    let over2 = dsm_run(&up, &mut bits, &rb, &ra, &mut st, 2.0, &mut wmax);
    let diff = bits
        .iter()
        .zip(&pbits)
        .filter(|(x, y)| **x as f64 != **y)
        .count();
    println!("modulator on python input, rust ntf: bits differ {diff}, over {over2}");
    let pb: Vec<i8> = pbits.iter().map(|&v| v as i8).collect();
    let y = dsd_measure::decode::decode(&pb, 2822400, 352800, 20000.0).unwrap();
    println!("decode: {:?}", cmp(&y, &v.out(c, "y")));
    let f0 = c["args"]["f0"].as_f64().unwrap();
    let m = dsd_measure::analyse::tone_metrics(
        floor::slice(&y, -(1 << 18) - 3000, -3000),
        352800.0,
        f0,
        1 << 18,
        (20.0, 20000.0),
        9,
        None,
    );
    println!(
        "metrics rust {:?}\nmetrics py {:?}",
        (m["thd_db"].clone(), m["thdn_db"].clone()),
        (
            c["args"]["metrics"]["thd_db"].clone(),
            c["args"]["metrics"]["thdn_db"].clone()
        )
    );
    let xr = dsd_measure::signals::sine(
        f0,
        dsd_measure::levels::peak_dbfs(),
        88200.0,
        (2.2 * 88200.0) as usize,
        0.0,
    );
    println!("input sine: {:?}", cmp(&xr, &x));
}

/// Diagnostic: Rust's interpolation with the NTF of Python (b, a from the oracle) against Rust's own NTF, over 6 realisations.
#[test]
#[ignore]
fn peak_ntf_effect() {
    use dsd_measure::modulator::{design_ntf, dsm_run, interpolate, DsmState};
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bigdata/peakdbg");
    let cases: Vec<Value> =
        serde_json::from_slice(&std::fs::read(format!("{p}.json")).unwrap()).unwrap();
    let v = Vectors {
        cases,
        bin: std::fs::read(format!("{p}.bin")).unwrap(),
    };
    let c = &v.cases[0];
    let (x, pb, pa) = (v.inp(c, "x"), v.inp(c, "b"), v.inp(c, "a"));
    let (rb, ra) = design_ntf(8, 1.3, 2822400.0, 20000.0);
    let f0 = c["args"]["f0"].as_f64().unwrap();
    let up = interpolate(&x, 32).unwrap();
    for (name, b, a) in [("python ntf", &pb, &pa), ("rust ntf", &rb, &ra)] {
        for k in 0..6 {
            let u: Vec<f64> = up.iter().map(|v| v * (1.0 + k as f64 * 1e-12)).collect();
            let mut bits = vec![0i8; u.len()];
            let (mut st, mut wmax) = (DsmState::new(8), 0.0);
            dsm_run(&u, &mut bits, b, a, &mut st, 2.0, &mut wmax);
            let y = dsd_measure::decode::decode(&bits, 2822400, 352800, 20000.0).unwrap();
            let m = dsd_measure::analyse::tone_metrics(
                floor::slice(&y, -(1 << 18) - 3000, -3000),
                352800.0,
                f0,
                1 << 18,
                (20.0, 20000.0),
                9,
                None,
            );
            println!(
                "{name} k={k} thd {:.2} thdn {:.2}",
                m["thd_db"].as_f64().unwrap(),
                m["thdn_db"].as_f64().unwrap()
            );
        }
    }
}

/// Diagnostic: Python's NTF with every coefficient moved by -2..2 ulp (pseudo-random): does the THD move?
#[test]
#[ignore]
fn peak_ntf_ulp() {
    use dsd_measure::modulator::{dsm_run, interpolate, DsmState};
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bigdata/peakdbg");
    let cases: Vec<Value> =
        serde_json::from_slice(&std::fs::read(format!("{p}.json")).unwrap()).unwrap();
    let v = Vectors {
        cases,
        bin: std::fs::read(format!("{p}.bin")).unwrap(),
    };
    let c = &v.cases[0];
    let (x, pb, pa) = (v.inp(c, "x"), v.inp(c, "b"), v.inp(c, "a"));
    let f0 = c["args"]["f0"].as_f64().unwrap();
    let up = interpolate(&x, 32).unwrap();
    let mut s = 12345u64;
    let mut mv = |a: &[f64]| -> Vec<f64> {
        a.iter()
            .enumerate()
            .map(|(i, &x)| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let d = ((s >> 33) % 5) as i64 - 2;
                if i == 0 {
                    x
                } else {
                    f64::from_bits((x.to_bits() as i64 + d) as u64)
                }
            })
            .collect()
    };
    for k in 0..8 {
        let (b, a) = (mv(&pb), mv(&pa));
        let mut bits = vec![0i8; up.len()];
        let (mut st, mut wmax) = (DsmState::new(8), 0.0);
        dsm_run(&up, &mut bits, &b, &a, &mut st, 2.0, &mut wmax);
        let y = dsd_measure::decode::decode(&bits, 2822400, 352800, 20000.0).unwrap();
        let m = dsd_measure::analyse::tone_metrics(
            floor::slice(&y, -(1 << 18) - 3000, -3000),
            352800.0,
            f0,
            1 << 18,
            (20.0, 20000.0),
            9,
            None,
        );
        println!(
            "ulp k={k} thd {:.2} thdn {:.2}",
            m["thd_db"].as_f64().unwrap(),
            m["thdn_db"].as_f64().unwrap()
        );
    }
}

//! The reference modulator that looks ahead: what it reads at each level, which design it takes, and that `measure` uses it.
#![cfg(feature = "cli")]
use audioproof::analyse as an;
use audioproof::control::NoControl;
use audioproof::floor::{encode_decode_with, slice, Reference, NFFT, REF_FS};
use audioproof::levels::{dbfs_to_sacd, peak_dbfs, ref_dbfs};
use audioproof::modulator::{compute_ntf, design_ntf, EncodeInfo, Modulator};
use audioproof::signals as sg;
use serde_json::Value;

const DSD64: u32 = 2_822_400;

/// THD+N of a 1 kHz tone, and the design that was used. `run` changes the last digits of the input.
fn thdn(modulator: Modulator, level: f64, run: usize) -> (f64, EncodeInfo) {
    let f0 = sg::coherent_freq(1000.0, f64::from(REF_FS), NFFT);
    let x = sg::sine(f0, level, 88_200.0, 2 * 88_200, 0.0);
    let scale = 1.0 + run as f64 * 1e-12;
    let chain = Reference {
        modulator,
        ..Reference::default()
    };
    let (y, info) = encode_decode_with(
        &x, 88_200, DSD64, None, scale, REF_FS, 20_000.0, chain, &NoControl,
    )
    .unwrap();
    let y = slice(&y, -(NFFT as isize) - 3000, -3000);
    let band = (20.0, 20_000.0);
    let m = an::tone_metrics(y, f64::from(REF_FS), f0, NFFT, band, 9, None);
    let v = m["thdn_db"].as_f64().unwrap();
    println!("{} dB SACD: {v:.2} dB, {info:?}", dbfs_to_sacd(level));
    (v, info)
}

/// The figures of `docs/accuracy.md`, two runs each, and the design for each level.
#[test]
fn it_reads_far_below_the_usual_one() {
    for (level, want, gain) in [
        (ref_dbfs() - 20.0, -154.6, 1.7),
        (ref_dbfs(), -171.6, 1.7),
        (peak_dbfs(), -157.4, 1.5),
    ] {
        let usual = thdn(Modulator::Usual, level, 0).0;
        for run in 0..2 {
            let (v, info) = thdn(Modulator::LookAhead, level, run);
            assert!((v - want).abs() < 1.0, "{v}, not {want}");
            assert!(v < usual - 20.0, "{v}, the usual one {usual}");
            assert_eq!((info.order, info.hinf, info.overload_samples), (8, gain, 0));
            assert!(info.ntf.contains("looking ahead"), "{}", info.ntf);
        }
    }
}

/// The stored coefficients are those of the design.
#[test]
fn the_stored_designs_are_the_calculated_ones() {
    for gain in [1.7, 1.6, 1.5, 1.4] {
        let stored = design_ntf(8, gain, f64::from(DSD64), 20_000.0);
        let made = compute_ntf(8, gain, f64::from(DSD64), 20_000.0);
        for (x, y) in [(&stored.0, &made.0), (&stored.1, &made.1)] {
            for (x, y) in x.iter().zip(y) {
                assert!((x - y).abs() < 1e-11, "{gain}: {x} and {y}");
            }
        }
    }
}

#[test]
fn it_is_for_dsd64() {
    let chain = Reference {
        modulator: Modulator::LookAhead,
        ..Reference::default()
    };
    let x = [0.0; 100];
    let r = encode_decode_with(
        &x, 88_200, 5_644_800, None, 1.0, REF_FS, 20_000.0, chain, &NoControl,
    );
    let e = r.err().unwrap().to_string();
    assert!(e.contains("is for DSD64"), "{e}");
}

/// `--reference-modulator look-ahead` reaches the test signals and the floors, the report and the result name it, and `gate` refuses to
/// compare the result with one of the usual modulator.
#[test]
fn measure_feeds_a_decoder_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let measure = |more: &[&str]| -> (Value, String) {
        let out = dir.path().join("r.json");
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(["measure", "--device", "reference", "--class", "A"])
            .args(["--profile", "tiny", "--only", "levels"])
            .args(more)
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&o.stderr).into_owned();
        println!("{text}");
        assert!(o.status.success());
        let r = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        (r, text)
    };
    let sinad = |r: &Value, figure: &str, key: &str| {
        let f = &r["metrics"]["floors"]["figures"][figure];
        f[key].as_f64().unwrap()
    };
    let (usual, text) = measure(&[]);
    assert!(text.contains("the reference modulator (usual)"));
    assert_eq!(usual["run"]["reference_modulator"], "usual");
    assert!(sinad(&usual, "tone_0dbsacd.sinad_db", "value_db") < 150.0);
    let (ahead, text) = measure(&["--reference-modulator", "look-ahead"]);
    assert!(text.contains("the reference modulator (look-ahead)"));
    assert_eq!(ahead["run"]["reference_modulator"], "look-ahead");
    for key in ["value_db", "reference_db"] {
        let v = sinad(&ahead, "tone_0dbsacd.sinad_db", key);
        assert!(v > 169.0, "{key}: {v}");
        let v = sinad(&ahead, "tone_peak.sinad_db", key);
        assert!(v > 154.0, "peak, {key}: {v}");
    }
    let why = audioproof::gate::check_same_conditions(&usual, &ahead);
    assert!(why.iter().any(|w| w.contains("modulator")), "{why:?}");
    assert!(audioproof::gate::check_same_conditions(&ahead, &ahead).is_empty());
}

//! A float WAV file with NaN or infinity is refused, naming the first bad sample, with the message
//! of the Python tool (`tests/test_wav_nonfinite.py`).
use dsd_measure::pcm::PcmStream;
use dsd_measure::wav::{write_wav, Subtype};
use std::path::PathBuf;

fn write(dir: &tempfile::TempDir, data: &[Vec<f64>], subtype: Subtype) -> PathBuf {
    let p = dir.path().join("t.wav");
    write_wav(&p, data, 44100, subtype).unwrap();
    p
}

#[test]
fn nonfinite_float_wav_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for subtype in [Subtype::Float32, Subtype::Float64] {
        for (bad, name) in [
            (f64::NAN, "nan"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
        ] {
            let mut x = vec![vec![0.0; 8]; 2];
            x[1][5] = bad;
            x[0][6] = f64::NAN; // a later one is not the one named
            let p = write(&dir, &x, subtype);
            let e = PcmStream::open(&p).unwrap().read_all().unwrap_err();
            assert_eq!(
                e.to_string(),
                format!("WAV data holds {name} at sample 5, channel 1: not a finite number")
            );
        }
    }
}

#[test]
fn the_sample_number_counts_from_the_start_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut x = vec![vec![0.25; 10]];
    x[0][7] = f64::NAN;
    let mut s = PcmStream::open(&write(&dir, &x, Subtype::Float32)).unwrap();
    let mut out = vec![Vec::new()];
    assert_eq!(s.read_frames(4, &mut out).unwrap(), 4);
    let e = s.read_frames(4, &mut out).unwrap_err().to_string();
    assert!(e.contains("sample 7, channel 0"), "{e}");
    assert_eq!(out[0], [0.25; 4]);
}

#[test]
fn finite_float_wav_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let x = vec![vec![0.25, -0.5, 1.5], vec![0.0, 1.0, -1.0]];
    for subtype in [Subtype::Float32, Subtype::Float64] {
        let s = PcmStream::open(&write(&dir, &x, subtype)).unwrap();
        assert_eq!(s.read_all().unwrap(), (x.clone(), 44100));
    }
}

#[cfg(feature = "cli")]
#[test]
fn modulate_refuses_it_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.dsf");
    for channels in [1, 2] {
        let mut x = vec![vec![0.0; 64]; channels];
        x[0][5] = f64::NAN;
        let p = write(&dir, &x, Subtype::Float32);
        let r = std::process::Command::new(env!("CARGO_BIN_EXE_dsd-measure"))
            .arg("modulate")
            .args([&p, &out])
            .args(["--rate", "2822400"])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&r.stderr);
        assert!(!r.status.success());
        assert!(err.contains("holds nan at sample 5, channel 0"), "{err}");
        assert!(!out.exists());
    }
}

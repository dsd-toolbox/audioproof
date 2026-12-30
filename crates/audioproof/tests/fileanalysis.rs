//! `analyse_file` on a small DSD64 file against what the Python 0.1.4 reports for the same file.
use audioproof::control::NoControl;
use audioproof::dsd::{write_file, DsdFile, Kind};
use audioproof::fileanalysis::{analyse_file, band_levels, spectrum, StreamStats};
use audioproof::modulator::encode;
use dsd_signal::fft::rfft;
use dsd_signal::window::{get_window, Window};
use serde_json::Value;
use std::path::Path;

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn matches_python() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let want: Value =
        serde_json::from_slice(&std::fs::read(dir.join("file.json")).unwrap()).unwrap();
    let want = &want["result"];
    let got = analyse_file(&dir.join("file.dsf"), &NoControl, true, Some("t")).unwrap();
    assert_eq!(got["sha256"], want["sha256"]);
    assert_eq!(got["file"], want["file"]);
    // levels and DR are rounded to 0.01 dB in the report; allow one unit in the last printed digit
    let mut worst: f64 = 0.0;
    for k in [
        "peak_dbfs",
        "rms_dbfs",
        "peak_db_sacd",
        "rms_db_sacd",
        "crest_db",
    ] {
        let d = (num(&got["levels"][0][k]) - num(&want["levels"][0][k])).abs();
        println!(
            "level {k}: {} vs {} (diff {d:.3e})",
            got["levels"][0][k], want["levels"][0][k]
        );
        worst = worst.max(d);
    }
    assert!(worst <= 0.0100001, "levels differ by {worst}");
    println!(
        "DR {} (rust) vs {} (python); dr_db {} vs {}",
        got["dr"]["dr"], want["dr"]["dr"], got["dr"]["dr_db"], want["dr"]["dr_db"]
    );
    assert_eq!(
        got["dr"]["dr"], want["dr"]["dr"],
        "the reported DR must be the same"
    );
    assert!((num(&got["dr"]["dr_db"]) - num(&want["dr"]["dr_db"])).abs() <= 0.0100001);
    assert_eq!(got["dr"]["blocks"], want["dr"]["blocks"]);
    for (g, w) in got["bands"]
        .as_array()
        .unwrap()
        .iter()
        .zip(want["bands"].as_array().unwrap())
    {
        let d = (num(&g["db"][0]) - num(&w["db"][0])).abs();
        println!(
            "band {}: {} vs {} (diff {d:.3})",
            g["band"], g["db"][0], w["db"][0]
        );
        assert!(d <= 0.0100001, "band {} differs by {d}", g["band"]);
    }
    let (gf, wf) = (
        got["spectrum"]["f"].as_array().unwrap(),
        want["spectrum"]["f"].as_array().unwrap(),
    );
    assert_eq!(gf, wf, "thinned frequency grid");
    let (g, w) = (
        got["spectrum"]["db"][0].as_array().unwrap(),
        want["spectrum"]["db"][0].as_array().unwrap(),
    );
    let mut diffs: Vec<(f64, f64, f64, f64)> = g
        .iter()
        .zip(w)
        .zip(gf)
        .map(|((a, b), f)| ((num(a) - num(b)).abs(), num(f), num(a), num(b)))
        .collect();
    diffs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    println!(
        "{} of {} points; top differences (diff, Hz, rust dB, python dB): {:?}",
        diffs.iter().filter(|d| d.0 > 0.01).count(),
        diffs.len(),
        &diffs[..5]
    );
    // Python runs this FFT in float32 (noise floor near -140 dB re a 0 dB SACD sine); the f64 Rust
    // result is the more exact one there. Above -150 dB the two must agree to the printed 0.01 dB.
    let above: Vec<&(f64, f64, f64, f64)> = diffs.iter().filter(|d| d.3 > -120.0).collect();
    let worst = above.iter().map(|d| d.0).fold(0.0, f64::max);
    println!(
        "{} points above -120 dB, worst diff there {worst:.4} dB",
        above.len()
    );
    assert!(
        worst <= 0.01 + 1e-9,
        "spectrum differs by {worst} dB above -120 dB"
    );
}

/// 20 to 50 kHz of `bits`, in dB re a 0 dB SACD sine: the mean of FFTs of `n` points, a quarter of that apart.
fn band_by_fft(bits: &[i8], rate: u32, window: Window, n: usize) -> f64 {
    let w = get_window(window, n, true);
    let bin = |hz: f64| (hz * n as f64 / rate as f64).ceil() as usize;
    let (mut sum, mut count) = (0.0, 0);
    for start in (0..=bits.len() - n).step_by(n / 4) {
        let seg = &bits[start..start + n];
        let x: Vec<f64> = seg.iter().zip(&w).map(|(&b, w)| b as f64 * w).collect();
        sum += rfft(&x, n)[bin(20000.0)..bin(50000.0)]
            .iter()
            .map(|c| c.re * c.re + c.im * c.im)
            .sum::<f64>();
        count += 1;
    }
    // mean square of the band in the +-1 stream, over that of a sine of amplitude 0.5
    let ms = 2.0 * sum / count as f64 / (n as f64 * w.iter().map(|w| w * w).sum::<f64>());
    10.0 * (ms / 0.125).log10()
}

/// GitHub issue 35: a tone in the audio band must not leak into the noise of 20 to 50 kHz, which is very low from
/// DSD256 on. The reference is the bitstream under a Kaiser window whose side lobes are more than 200 dB down.
fn compare_noise_of_20_to_50_khz(mult: u32, amp: f64) {
    let (fs, rate) = (352_800u32, 2_822_400 * mult);
    let n = (5usize << 21) * mult as usize; // 3.7 s, so that chance stays well below 0.2 dB
    let skip = 1usize << 20; // the start of the tone is wide-band by itself
    let len = (n + skip).div_ceil((rate / fs) as usize);
    let x: Vec<f64> = (0..len)
        .map(|k| amp * (2.0 * std::f64::consts::PI * 997.0 * k as f64 / fs as f64).sin())
        .collect();
    let (mut bits, _) = encode(&x, fs, rate, None, 1.0).unwrap();
    bits.drain(..skip);
    bits.truncate(n);
    let path = std::env::temp_dir().join(format!(
        "audioproof-leak-{}-{mult}-{amp}.dsf",
        std::process::id()
    ));
    write_file(&path, Kind::Dsf, std::slice::from_ref(&bits), rate).unwrap();
    let got = DsdFile::open(&path).and_then(|f| spectrum(&f, &NoControl, (0.0, 1.0)));
    let _ = std::fs::remove_file(&path);
    let (freqs, psd) = got.unwrap();
    let got = num(&band_levels(&freqs, &psd)[1]["db"][0]);
    let want = band_by_fft(&bits, rate, Window::Kaiser(30.0), (1 << 18) * mult as usize);
    let leaky = band_by_fft(&bits, rate, Window::Hann, 1 << 16);
    let what = format!("DSD{} amplitude {amp}", 64 * mult);
    println!("{what}: {got:.2} dB, reference {want:.2} dB, short Hann window {leaky:.2} dB");
    assert!((got - want).abs() <= 0.2, "{what}: {got} against {want}");
}

/// GitHub issue 38: a silent channel beside one that plays.
#[test]
fn exact_silence_is_minus_infinity() {
    let fs = 44_100;
    let mut stats = StreamStats::new(2, fs, 3.0, 0.2);
    let tone: Vec<f64> = (0..7 * fs)
        .map(|k| 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * k as f64 / fs as f64).sin())
        .collect();
    stats.update(&[tone, vec![0.0; 7 * fs as usize]]);
    let levels = stats.levels();
    assert!((num(&levels[0]["peak_dbfs"]) + 6.02).abs() < 0.01);
    for k in ["peak_dbfs", "rms_dbfs", "peak_db_sacd", "rms_db_sacd"] {
        assert_eq!(levels[1][k], "-inf", "{k}");
    }
    assert!(levels[1]["crest_db"].is_null());
    let dr = stats.dr().unwrap();
    assert_eq!(dr["channels"][1]["rms_top_dbfs"], "-inf");
    assert_eq!(dr["channels"][1]["dr_db"], 0.0);
}

#[test]
fn noise_of_20_to_50_khz_in_silence_dsd256() {
    compare_noise_of_20_to_50_khz(4, 0.0);
}

#[test]
fn noise_of_20_to_50_khz_beside_a_tone_dsd128() {
    compare_noise_of_20_to_50_khz(2, 0.25);
}

#[test]
fn noise_of_20_to_50_khz_beside_a_tone_dsd256() {
    compare_noise_of_20_to_50_khz(4, 0.25);
}

#[test]
fn noise_of_20_to_50_khz_beside_a_tone_dsd512() {
    compare_noise_of_20_to_50_khz(8, 0.25);
}

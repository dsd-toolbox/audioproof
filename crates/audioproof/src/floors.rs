//! The floors that stand beside the figures of a result: what the reference chain reads at the same DSD rate, and what the test
//! file itself reads when it holds whole numbers or single precision. A figure within [`MARGIN_DB`](crate::floor::MARGIN_DB) of one
//! of them, or beyond it, says as much about the method as about the converter.

use crate::analyse as an;
use crate::control::{CancelOnly, Control};
use crate::converter::{in_file, Converter};
use crate::device::{Device, DeviceClass};
use crate::error::{Error, Result};
use crate::floor::{chain_range_with, peak_sinad, reference_floor_with, silence_dither, Reference};
use crate::levels::{db_of, db_to_amp, db_value, dbfs_to_sacd, peak_dbfs, ref_dbfs};
use crate::measure::{cfreq, nfft_for, REF_NFFT};
use crate::repeat::{at_floor, get, Better, Figure, Floor, FIGURES};
use crate::signals as sg;
use crate::wav::Subtype;
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

/// The key of the SINAD at the peak level in [`test_signal`].
const PEAK: &str = "peak_sinad_db";
const DSD64: u32 = 2_822_400;

/// What the test files of a class B converter read by themselves, without a modulator: the rounding of `format`, seen by the same
/// analysers. The keys are those of [`crate::floor::reference_floor`], and `peak_sinad_db`.
pub fn test_signal(in_rate: u32, format: Subtype) -> Map<String, Value> {
    let fs = f64::from(in_rate);
    let n = nfft_for(fs, REF_NFFT);
    let band = (20.0, 20_000.0);
    let f0 = cfreq(1000.0);
    let tone = |level: f64| in_file(&sg::sine(f0, level, fs, n, 0.0), format);
    let two = |fa: f64, fb: f64, wa: f64, wb: f64| {
        let a = db_to_amp(ref_dbfs()) / (wa + wb);
        let x: Vec<f64> = (0..n)
            .map(|k| {
                let t = 2.0 * PI * k as f64 / fs;
                (wa * (fa * t).sin() + wb * (fb * t).sin()) * a
            })
            .collect();
        in_file(&x, format)
    };
    let loud = an::tone_metrics(&tone(ref_dbfs()), fs, f0, n, band, 9, None);
    let peak = an::tone_metrics(&tone(peak_dbfs()), fs, f0, n, band, 9, None);
    let quiet = an::dynamic_range(&tone(ref_dbfs() - 60.0), fs, f0, n, band);
    let silence = in_file(&silence_dither(in_rate, 2.5 * n as f64 / fs), format);
    let (noise, _, _) = an::noise_floor(&silence, fs, n, 4, &[band]);
    let (f1, f2) = (cfreq(60.0), cfreq(7000.0));
    let smpte = an::imd_smpte(&two(f1, f2, 4.0, 1.0), fs, n, f1, f2, 4);
    let (g1, g2) = (cfreq(19_000.0), cfreq(20_000.0));
    let ccif = an::imd_ccif(&two(g1, g2, 1.0, 1.0), fs, n, g1, g2);
    let mut o = Map::new();
    for (key, v) in [
        ("sinad_db", &loud["sinad_db"]),
        ("thd_db", &loud["thd_db"]),
        ("thdn_a_db", &loud["thdn_a_db"]),
        (PEAK, &peak["sinad_db"]),
        ("dr_a_db", &quiet["dr_a_db"]),
        ("noise_dbfs", &noise["unweighted_dbfs"]),
        ("noise_a_dbfs", &noise["a_weighted_dbfs"]),
        ("imd_smpte_db", &smpte["imd_db"]),
        ("imd_ccif_db", &ccif["imd_db"]),
    ] {
        o.insert(key.into(), v.clone());
    }
    // the multitone has a whole number of samples at the rates of the 44.1 kHz family only
    if in_rate % 44_100 == 0 {
        let (x1, _, bins) = sg::multitone_standard(ref_dbfs(), None, Some(fs));
        let x = in_file(&x1, format);
        let m = an::multitone_metrics(&x, fs, x.len(), &bins, 1, None, 20_000.0);
        let dfr = m["averaged"]["distortion_free_range_db"].clone();
        o.insert("multitone_dfr_db".into(), dfr);
    }
    o
}

/// The figure of the reference chain at `rate`: the less good end of what its last bits can do, or where that was not measured its
/// own figure, from `metrics` when it is there. `None` when there is none, also at a rate the chain does not have. The chain is
/// `reference`, as in `metrics`.
fn chain(
    fig: &Figure,
    rate: u32,
    metrics: &Value,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<Option<f64>> {
    let key = match fig.floor {
        Floor::None | Floor::Unknown => return Ok(None),
        Floor::Peak => return possible(peak_sinad(rate, reference, ctl)),
        Floor::Chain(key) => key,
    };
    if let Some(v) = chain_range_with(rate, reference)[key][fig.worse_end()].as_f64() {
        return Ok(Some(v));
    }
    let own = &metrics["reference_floor"];
    let all = if own["dsd_rate"] == rate {
        Some(own.clone())
    } else {
        possible(reference_floor_with(rate, 88_200, reference, ctl).map(Some))?
    };
    let Some(all) = all else { return Ok(None) };
    let c = &all["chain"];
    Ok(get(c, &[key]).or_else(|| get(&c["metric_floors"], &[key])))
}

/// A setting the chain refuses, such as a rate it does not reach from its input, leaves the floor unknown and is no error.
fn possible<T>(r: Result<Option<T>>) -> Result<Option<T>> {
    match r {
        Err(Error::Invalid(_)) => Ok(None),
        r => r,
    }
}

/// The level in dB SACD of the signal a figure of the table is read from: of a tone, or of a sine with the same peak. `None` for
/// the noise, whose signal is dithered silence.
fn signal_level(fig: &Figure) -> Option<f64> {
    match fig.path[0] {
        "tone_0dbsacd" | "gain_error_db" | "imd_smpte" | "imd_ccif" | "multitone"
        | "image_rejection" => Some(0.0),
        "tone_peak" => Some(dbfs_to_sacd(peak_dbfs())),
        "dynamic_range" => Some(-60.0),
        "jtest" => Some(dbfs_to_sacd(-3.0)),
        _ => None,
    }
}

/// Add `metrics.floors` to a result: for every figure of the table its value, the floor of the reference chain (`reference_db`),
/// that of the test file (`test_signal_db`), and whether it is within the margin of one of them or beyond (`at_floor`, null when
/// neither is known).
///
/// For a decoder and a DSD to DSD converter the test file is part of the chain, so it has no figure of its own. For a modulator
/// the chain is the built-in one at the same rate: a better one may read beyond it, up to the figure of the test file.
///
/// A converter that writes DSD has a modulator: its figures get `loop_input_db_sacd` too, the level at which the signal reaches the
/// loop, which is that of the signal and what the converter does to it (`metrics.level.measured_db`). The decoder that read it is
/// named by `decoder_stop_band_db`, and the modulator that fed a decoder by `reference_modulator`; the floors are read with the same.
pub fn add(res: &mut Value, dev: &Converter, in_rate: u32, ctl: &dyn Control) -> Result<()> {
    let ctl = CancelOnly(ctl); // the progress of the run is at its end already
    let (metrics, rate) = (&res["metrics"], dev.dsd_rate());
    let class_b = dev.klass() == DeviceClass::B;
    let used = dev.reference();
    let has_file = class_b && dev.source_dsd_rate().is_none();
    // the built-in converter gets the samples themselves, unless a format was asked for
    let exact = dev.is_built_in() && matches!(dev.format(), Subtype::Pcm32 | Subtype::Float64);
    let mut file = None;
    let mut figures = Map::new();
    for fig in FIGURES {
        let Some(value) = get(metrics, fig.path) else {
            continue;
        };
        let reference = match fig.floor {
            // the design the modulator used for the test file
            Floor::Peak if !class_b => {
                let design = &metrics["tone_peak"]["design_floor"];
                let range = design["ranges"]["sinad_db"][fig.worse_end()].as_f64();
                range.or(design["sinad_db"].as_f64())
            }
            _ => chain(fig, rate, metrics, used, &ctl)?,
        };
        let key = match fig.floor {
            Floor::Chain(key) => Some(key),
            Floor::Peak => Some(PEAK),
            Floor::None | Floor::Unknown => None,
        };
        let signal = match key {
            Some(key) if has_file && !exact => {
                let all = file.get_or_insert_with(|| test_signal(in_rate, dev.format()));
                all.get(key).and_then(db_of)
            }
            Some(_) if class_b && !has_file => {
                let source = dev.source_dsd_rate().unwrap_or(DSD64);
                chain(fig, source, metrics, used, &ctl)?
            }
            _ => None,
        };
        // every realisation counts, where there are several
        let interval = &metrics["repeatability"]["figures"][fig.path.join(".")];
        let half = interval["half_db"].as_f64().unwrap_or(0.0);
        let mid = db_of(&interval["mid_db"]).unwrap_or(value);
        let near = |f: f64| at_floor(fig.better, f, mid - half, mid + half);
        let at = match (fig.better, reference.map(near), signal.map(near)) {
            (Better::Zero, ..) => json!(false),
            (_, None, None) => Value::Null,
            (_, a, b) => json!(a == Some(true) || b == Some(true)),
        };
        let mut row = json!({"value_db": db_value(value), "reference_db": reference, "test_signal_db": signal.map(db_value), "at_floor": at});
        if dev.klass() != DeviceClass::A {
            if let (Some(l), Some(change)) =
                (signal_level(fig), metrics["level"]["measured_db"].as_f64())
            {
                row["loop_input_db_sacd"] = json!(l + change);
            }
        }
        figures.insert(fig.path.join("."), row);
    }
    if !figures.is_empty() {
        res["metrics"]["floors"] =
            json!({"margin_db": crate::floor::MARGIN_DB, "figures": figures});
        let (key, name) = if dev.klass() == DeviceClass::A {
            ("reference_modulator", json!(used.modulator.name()))
        } else {
            ("decoder_stop_band_db", json!(used.stop_band.db()))
        };
        res["metrics"]["floors"][key] = name;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Known answers: rounding to a step gives noise of step^2 / 12 up to half the sample rate, and TPDF dither adds twice that.
    #[test]
    fn the_test_file_reads_what_its_word_length_gives() {
        for (format, bits, parts) in [
            (Subtype::Pcm32, 32, 1.0),
            (Subtype::Pcm24, 24, 3.0),
            (Subtype::Pcm16, 16, 3.0),
        ] {
            for rate in [44_100u32, 88_200, 176_400] {
                let step = 2f64.powi(1 - bits);
                let in_band = (20_000.0 - 20.0) / (f64::from(rate) / 2.0);
                let noise = parts * step * step / 12.0 * in_band;
                let r = test_signal(rate, format);
                for (key, level) in [("sinad_db", ref_dbfs()), (PEAK, peak_dbfs())] {
                    let want = 10.0 * (db_to_amp(level).powi(2) / 2.0 / noise).log10();
                    let got = r[key].as_f64().unwrap();
                    println!("{bits} bits, {rate} Hz, {key}: {got:.2}, calculated {want:.2}");
                    assert!(
                        (got - want).abs() < 0.3,
                        "{bits} {rate} {key}: {got} {want}"
                    );
                }
            }
        }
        // no rounding to speak of
        let r = test_signal(88_200, Subtype::Float64);
        assert!(r["sinad_db"].as_f64().unwrap() > 250.0, "{r:?}");
    }
}

//! Modulator check: judge a PCM-to-DSD or DSD-to-DSD modulator at high DSD rates against fixed limits
//! (port of `modcheck.py`).
//!
//! Rates of DSD512 and above are judged against `LIMITS`. Lower rates are measured with the same
//! signals and listed beside them as reference rows.

use crate::analyse as an;
use crate::control::{CancelOnly, Control};
use crate::converter::in_file;
use crate::decode::{decoder_line, StopBand};
use crate::device::{self, run_template, DsdOut, Work, PEAK_LIMIT};
use crate::dsd::{sha256_path, sha256_path_with, DsdFile, DsdWriter, Kind};
use crate::encodefile::encode_to_file;
use crate::error::{Error, Result};
use crate::levels::{
    db_of, db_to_amp, db_value, dbfs_to_sacd, peak_dbfs, ref_dbfs, sacd_text, SILENT,
};
use crate::measure::nfft_for;
use crate::noise_table;
use crate::rng::Pcg64;
use crate::signals as sg;
use crate::wav::{write_wav, Subtype};
use dsd_signal::ndimage::median_filter_nearest;
use dsd_signal::window::tukey;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const NFFT: usize = 1 << 18;
pub const FS_441: u32 = 352_800;
pub const FS_48: u32 = 384_000;
pub const DSD64: u32 = 2_822_400;
/// The DSD rates a source can have, with the name of the option.
pub const SOURCE_RATES: [(&str, u32); 3] = [
    ("dsd64", DSD64),
    ("dsd128", 2 * DSD64),
    ("dsd256", 4 * DSD64),
];
pub const JUDGED_FROM: u32 = 8;
pub const LEAD_S: f64 = 0.6;
pub const TAIL_S: f64 = 0.35;
pub const WIN_S: f64 = NFFT as f64 / FS_441 as f64;
pub const MAX_DELAY_S: f64 = 0.3;
pub const FLOOR_MARGIN_DB: f64 = 6.0;
pub const SOURCE_ALLOWANCE_DB: f64 = 0.5;
pub const IMPULSE_AT_S: f64 = 0.6;
pub const RESPONSE_HALF_S: f64 = 0.05;
pub const SILENCE_S: f64 = 0.5 + 2.5 * WIN_S + TAIL_S;
pub const BURST_AT_S: f64 = 0.6;
pub const BURST_S: f64 = 0.05;
pub const AFTER_S: f64 = 0.5;
pub const TINY_DC: f64 = 1e-4;
pub const HOLD_S: f64 = 20.0;
pub const LADDER_DB: [i32; 5] = [-20, -40, -60, -80, -100];
pub const KNOWN_H3_DB: f64 = -110.0;
pub const KNOWN_LSB: f64 = 7.62939453125e-6; // 2^-17

/// A fixed pass limit entry: `(key, label, kind, limit, unit, form, source_rule)`.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub limit: Option<f64>,
    pub unit: &'static str,
    pub form: &'static str,
    pub source_rule: Option<&'static str>,
}

pub const LIMITS: &[Limit] = &[
    Limit {
        key: "gain_db",
        label: "Level at 1 kHz, 0 dB SACD, with --gain-db",
        kind: "abs",
        limit: Some(0.1),
        unit: "dB",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "noise_20k_dbfs",
        label: "Noise 20 Hz-20 kHz, zero input",
        kind: "max",
        limit: Some(-140.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "noise_50k_dbfs",
        label: "Noise 20 Hz-50 kHz, zero input",
        kind: "max",
        limit: Some(-130.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "noise_100k_dbfs",
        label: "Noise 20 Hz-100 kHz, zero input",
        kind: "max",
        limit: Some(-120.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "dr_20k_db",
        label: "Dynamic range 20 Hz-20 kHz (-60 dB method)",
        kind: "min",
        limit: Some(134.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "dr_50k_db",
        label: "Dynamic range 20 Hz-50 kHz",
        kind: "min",
        limit: Some(124.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "dr_100k_db",
        label: "Dynamic range 20 Hz-100 kHz",
        kind: "min",
        limit: Some(114.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thdn_0_db",
        label: "THD+N, 1 kHz at 0 dB SACD",
        kind: "max",
        limit: Some(-130.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thd_0_db",
        label: "THD (harmonics 2-9), 1 kHz at 0 dB SACD",
        kind: "max",
        limit: Some(-135.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thdn_m20_db",
        label: "THD+N, 1 kHz at -20 dB SACD",
        kind: "max",
        limit: Some(-110.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thd_m20_db",
        label: "THD, 1 kHz at -20 dB SACD",
        kind: "max",
        limit: Some(-110.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thdn_peak_db",
        label: "THD+N, 1 kHz at +3.1 dB SACD (peak)",
        kind: "max",
        limit: Some(-125.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "stable_peak",
        label: "Bitstream not saturated at the peak level",
        kind: "true",
        limit: None,
        unit: "",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "imd_ccif_db",
        label: "IMD, 19 + 20 kHz (CCIF)",
        kind: "max",
        limit: Some(-125.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "imd_smpte_db",
        label: "IMD, 60 Hz + 7 kHz 4:1 (SMPTE)",
        kind: "max",
        limit: Some(-125.0),
        unit: "dB",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "idle_line_20k_dbfs",
        label: "Largest idle tone 20 Hz-20 kHz, zero input",
        kind: "max",
        limit: Some(-140.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "idle_line_100k_dbfs",
        label: "Largest idle tone 20-100 kHz, zero input",
        kind: "max",
        limit: Some(-130.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "tiny_line_20k_dbfs",
        label: "Largest spurious tone 20 Hz-20 kHz, -100 dB SACD input with DC",
        kind: "max",
        limit: Some(-140.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "tiny_line_100k_dbfs",
        label: "Largest spurious tone 20-100 kHz, -100 dB SACD input with DC",
        kind: "max",
        limit: Some(-130.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "dc_zero_dbfs",
        label: "DC with zero input",
        kind: "max",
        limit: Some(-120.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "level_m60_error_db",
        label: "Level error at -60 dB SACD re 0 dB SACD",
        kind: "abs",
        limit: Some(0.5),
        unit: "dB",
        form: "gate",
        source_rule: Some("rel"),
    },
    Limit {
        key: "level_m100_error_db",
        label: "Level error at -100 dB SACD re 0 dB SACD",
        kind: "abs",
        limit: Some(0.5),
        unit: "dB",
        form: "gate",
        source_rule: Some("rel"),
    },
    Limit {
        key: "overload_dr_loss_db",
        label: "Dynamic range lost 0.5 s after a full-scale burst",
        kind: "max",
        limit: Some(3.0),
        unit: "dB",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "overload_recovered",
        label: "Bitstream not saturated after the burst",
        kind: "true",
        limit: None,
        unit: "",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "oob_100k_1m_dbfs",
        label: "Noise 100 kHz-1 MHz, zero input",
        kind: "max",
        limit: Some(-25.0),
        unit: "dBFS",
        form: "gate",
        source_rule: Some("sum"),
    },
    Limit {
        key: "ripple_db",
        label: "Passband ripple 20 Hz-20 kHz, peak to peak",
        kind: "max",
        limit: Some(0.1),
        unit: "dB",
        form: "gate",
        source_rule: Some("rel"),
    },
    Limit {
        key: "group_delay_var_us",
        label: "Group delay variation 20 Hz-20 kHz",
        kind: "max",
        limit: Some(50.0),
        unit: "us",
        form: "gate",
        source_rule: Some("rel"),
    },
    Limit {
        key: "polarity_normal",
        label: "Polarity kept",
        kind: "true",
        limit: None,
        unit: "",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "channel_gain_diff_db",
        label: "Channel gain difference at 1 kHz",
        kind: "abs",
        limit: Some(0.01),
        unit: "dB",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "channel_phase_diff_deg",
        label: "Channel phase difference at 1 kHz",
        kind: "abs",
        limit: Some(0.1),
        unit: "deg",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "deterministic",
        label: "Two runs give the same bits",
        kind: "true",
        limit: None,
        unit: "",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "multitone_dfr_db",
        label: "Multitone distortion-free range to 20 kHz",
        kind: "min",
        limit: Some(120.0),
        unit: "dB",
        form: "full",
        source_rule: Some("sum"),
    },
    Limit {
        key: "level_ladder_error_db",
        label: "Largest level error, -20 to -100 dB SACD",
        kind: "abs",
        limit: Some(0.5),
        unit: "dB",
        form: "full",
        source_rule: Some("rel"),
    },
    Limit {
        key: "thdn_100_db",
        label: "THD+N, 100 Hz at 0 dB SACD",
        kind: "max",
        limit: Some(-130.0),
        unit: "dB",
        form: "full",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thdn_10k_db",
        label: "THD+N, 10 kHz at 0 dB SACD",
        kind: "max",
        limit: Some(-130.0),
        unit: "dB",
        form: "full",
        source_rule: Some("sum"),
    },
    Limit {
        key: "thdn_20k_db",
        label: "THD+N, 19.9 kHz at 0 dB SACD",
        kind: "max",
        limit: Some(-130.0),
        unit: "dB",
        form: "full",
        source_rule: Some("sum"),
    },
    Limit {
        key: "hold_stable",
        label: "Bitstream not saturated over a 20 s hold at the peak level",
        kind: "true",
        limit: None,
        unit: "",
        form: "full",
        source_rule: None,
    },
    Limit {
        key: "hold_thdn_drift_db",
        label: "THD+N drift over the hold",
        kind: "abs",
        limit: Some(1.0),
        unit: "dB",
        form: "full",
        source_rule: None,
    },
];

pub const SELF_LIMITS: &[Limit] = &[
    Limit {
        key: "known_thd_error_db",
        label: "Self-check: a -110 dB third harmonic read back",
        kind: "abs",
        limit: Some(0.5),
        unit: "dB",
        form: "gate",
        source_rule: None,
    },
    Limit {
        key: "known_noise_error_db",
        label: "Self-check: 18-bit dither noise read back",
        kind: "abs",
        limit: Some(0.5),
        unit: "dB",
        form: "gate",
        source_rule: None,
    },
];

pub const REFERENCE_SKIPS: &[&str] = &["overload_dr_loss_db", "overload_recovered"];
const OOB_EDGES: &[f64] = &[20e3, 50e3, 100e3, 200e3, 500e3, 1e6, 2e6, 5e6, 10e6];

pub fn family(rate: u32) -> Option<u32> {
    if rate % 44_100 == 0 {
        Some(44_100)
    } else if rate % 48_000 == 0 {
        Some(48_000)
    } else {
        None
    }
}

pub fn parse_rate(tok: &str) -> Result<u32> {
    let mut s = tok.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("dsd") {
        s = rest.to_string();
    }
    let (digits, fam) = if let Some(rest) = s.strip_suffix("x48") {
        (rest, 48_000u32)
    } else {
        (s.as_str(), 44_100u32)
    };
    let v: u32 = digits
        .parse()
        .map_err(|_| Error::Invalid(format!("{tok:?} is not a DSD rate")))?;
    let r = if v < 100_000 { v * fam } else { v };
    let f = family(r).ok_or_else(|| {
        Error::Invalid(format!(
            "{tok:?} is not a DSD rate (DSD64..DSD1024 of 44.1 or 48 kHz)"
        ))
    })?;
    if ![64, 128, 256, 512, 1024].contains(&(r / f)) {
        return Err(Error::Invalid(format!(
            "{tok:?} is not a DSD rate (DSD64..DSD1024 of 44.1 or 48 kHz)"
        )));
    }
    Ok(r)
}

pub fn rate_label(rate: u32) -> String {
    let fam = family(rate).unwrap_or(44_100);
    let suffix = if fam == 48_000 {
        " (48 kHz family)"
    } else {
        ""
    };
    format!("DSD{}{suffix}", rate / fam)
}

pub fn analysis_rate(rate: u32) -> u32 {
    if family(rate) == Some(48_000) {
        FS_48
    } else {
        FS_441
    }
}

pub fn mib_per_minute(rate: u32, channels: u32) -> f64 {
    rate as f64 / 8.0 * channels as f64 * 60.0 / 1_048_576.0
}

pub(crate) fn f1k() -> f64 {
    sg::coherent_freq(1000.0, FS_441 as f64, NFFT)
}

fn tone_sig(level_dbfs: f64, in_rate: u32, f: f64, secs: f64) -> Vec<f64> {
    sg::sine(
        f,
        level_dbfs,
        in_rate as f64,
        (secs * in_rate as f64) as usize,
        0.0,
    )
}

fn two_tone(fa: f64, fb: f64, wa: f64, wb: f64, in_rate: u32) -> Vec<f64> {
    let n = ((LEAD_S + WIN_S + TAIL_S) * in_rate as f64) as usize;
    let a = 10f64.powf(ref_dbfs() / 20.0) / (wa + wb);
    (0..n)
        .map(|k| {
            let t = k as f64 / in_rate as f64;
            (wa * (2.0 * PI * fa * t).sin() + wb * (2.0 * PI * fb * t).sin()) * a
        })
        .collect()
}

fn overload_sig(in_rate: u32) -> Vec<f64> {
    let f0 = f1k();
    let n1 = (BURST_AT_S * in_rate as f64) as usize;
    let nb = (BURST_S * in_rate as f64) as usize;
    let n2 = ((AFTER_S + WIN_S + TAIL_S) * in_rate as f64) as usize;
    let qa = 10f64.powf((ref_dbfs() - 60.0) / 20.0);
    (0..n1 + nb + n2)
        .map(|k| {
            let t = k as f64 / in_rate as f64;
            let s = (2.0 * PI * f0 * t).sin();
            if k >= n1 && k < n1 + nb {
                if k >= n1 + nb / 2 {
                    if s > 0.0 {
                        1.0
                    } else if s < 0.0 {
                        -1.0
                    } else {
                        0.0
                    }
                } else {
                    s
                }
            } else {
                qa * s
            }
        })
        .collect()
}

/// Signal set in run order.
pub fn signal_set(form: &str, in_rate: u32, self_check: bool) -> Vec<(String, Vec<f64>)> {
    let f0 = f1k();
    let dur = LEAD_S + WIN_S + TAIL_S;
    let mut imp = vec![0.0; (2.0 * IMPULSE_AT_S * in_rate as f64) as usize];
    imp[(IMPULSE_AT_S * in_rate as f64).round_ties_even() as usize] = 10f64.powf(ref_dbfs() / 20.0);
    let ccif = (
        sg::coherent_freq(19000.0, FS_441 as f64, NFFT),
        sg::coherent_freq(20000.0, FS_441 as f64, NFFT),
    );
    let smpte = (
        sg::coherent_freq(60.0, FS_441 as f64, NFFT),
        sg::coherent_freq(7000.0, FS_441 as f64, NFFT),
    );
    let mut s = vec![
        ("impulse".into(), imp),
        ("tone_0".into(), tone_sig(ref_dbfs(), in_rate, f0, dur)),
        (
            "tone_m20".into(),
            tone_sig(ref_dbfs() - 20.0, in_rate, f0, dur),
        ),
        (
            "tone_m60".into(),
            tone_sig(ref_dbfs() - 60.0, in_rate, f0, dur),
        ),
        ("tone_peak".into(), tone_sig(peak_dbfs(), in_rate, f0, dur)),
        (
            "silence".into(),
            vec![0.0; (SILENCE_S * in_rate as f64) as usize],
        ),
        (
            "tiny".into(),
            sg::sine(
                f0,
                ref_dbfs() - 100.0,
                in_rate as f64,
                (SILENCE_S * in_rate as f64) as usize,
                0.0,
            )
            .into_iter()
            .map(|v| v + TINY_DC)
            .collect(),
        ),
        ("ccif".into(), two_tone(ccif.0, ccif.1, 1.0, 1.0, in_rate)),
        (
            "smpte".into(),
            two_tone(smpte.0, smpte.1, 4.0, 1.0, in_rate),
        ),
    ];
    if self_check {
        let mut x = tone_sig(ref_dbfs(), in_rate, f0, dur);
        let h3 = tone_sig(ref_dbfs() + KNOWN_H3_DB, in_rate, 3.0 * f0, dur);
        let mut rng = Pcg64::seed(49);
        for (xi, hi) in x.iter_mut().zip(h3) {
            let d = (rng.random() - rng.random()) * KNOWN_LSB;
            *xi += hi + d;
        }
        s.push(("known".into(), x));
    } else {
        s.push(("overload".into(), overload_sig(in_rate)));
    }
    if form == "full" {
        for (name, hz) in [("100", 100.0), ("10k", 10000.0), ("20k", 19900.0)] {
            s.push((
                format!("tone_{name}"),
                tone_sig(
                    ref_dbfs(),
                    in_rate,
                    sg::coherent_freq(hz, FS_441 as f64, NFFT),
                    dur,
                ),
            ));
        }
        for lv in [-40, -80] {
            s.push((
                format!("level_m{}", -lv),
                tone_sig(ref_dbfs() + lv as f64, in_rate, f0, dur),
            ));
        }
        s.push(("hold".into(), tone_sig(peak_dbfs(), in_rate, f0, HOLD_S)));
        if in_rate % 44_100 == 0 {
            let (x1, _, _) = sg::multitone_standard(ref_dbfs(), None, Some(in_rate as f64));
            let mut mt = vec![0.0; in_rate as usize];
            for _ in 0..5 {
                mt.extend_from_slice(&x1);
            }
            s.push(("multitone".into(), mt));
        }
    }
    s
}

/// SHA-256 of every channel's bits (MSB first), matching `modcheck.py::bits_sha256`.
pub fn bits_sha256(stream: &DsdOut) -> Result<String> {
    let mut h = Sha256::new();
    let step = 1usize << 24;
    for c in 0..stream.channels() {
        let mut a = 0usize;
        while a < stream.samples() {
            let b = (a + step).min(stream.samples());
            let bits = stream.bits(c, a, b)?;
            let mut packed = vec![0u8; bits.len().div_ceil(8)];
            for (i, &bit) in bits.iter().enumerate() {
                if bit > 0 {
                    packed[i / 8] |= 1 << (7 - (i % 8));
                }
            }
            h.update(&packed);
            a = b;
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pcm_win(
    stream: &DsdOut,
    ch: usize,
    t0: f64,
    dur: f64,
    fs: u32,
    pad: f64,
    passband: f64,
    ctl: &dyn Control,
) -> Result<Vec<f64>> {
    let q = stream.rate as isize / fs as isize;
    let k = (pad * fs as f64).round_ties_even() as isize;
    let n = (dur * fs as f64).round_ties_even() as isize;
    let a = ((t0 * fs as f64).round_ties_even() as isize - k) * q;
    let b = a + (n + 2 * k) * q;
    let lo = a.max(0) as usize;
    let hi = b.max(0) as usize;
    let pad_l = if a < 0 { ((-a) / q) as usize } else { 0 };
    let y = stream.decode_range(ch, lo, hi, fs, passband, ctl)?;
    let start = (k as usize).saturating_sub(pad_l);
    let end = (start + n as usize).min(y.len());
    Ok(y[start..end].to_vec())
}

fn strongest_line(p: &[f64], fs: f64, nfft: usize, f_lo: f64, f_hi: f64, skip: &[usize]) -> Value {
    let f = an::freqs(nfft, fs);
    let med: Vec<f64> = median_filter_nearest(p, 2 * an::LINE_NEIGHBOURHOOD + 1)
        .into_iter()
        .map(|v| v.max(1e-32))
        .collect();
    let thr = 10f64.powf(an::LINE_OVER_MEDIAN_DB / 10.0);
    let mut ok: Vec<bool> = (0..p.len())
        .map(|i| f[i] >= f_lo && f[i] <= f_hi && p[i] >= med[i] * thr && p[i] > 1e-22)
        .collect();
    for &k in skip {
        let lo = k.saturating_sub(2 * an::LOBE);
        let hi = (k + 2 * an::LOBE + 1).min(ok.len());
        for flag in &mut ok[lo..hi] {
            *flag = false;
        }
    }
    let best = ok
        .iter()
        .enumerate()
        .filter(|(_, &b)| b)
        .map(|(i, _)| (i, p[i]))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    match best {
        None => Value::Null,
        Some((i, _)) => json!({
            "hz": f[i],
            "dbfs": an::db(an::lobe_power(p, i, an::LOBE)) + an::SINE_REF_DB,
            "over_median_db": an::db(p[i] / med[i]),
        }),
    }
}

fn bitstream_spectrum(
    stream: &DsdOut,
    ch: usize,
    t0: f64,
    nfft: usize,
    nseg: usize,
) -> Result<Value> {
    let r = stream.rate;
    let a = (t0 * r as f64) as usize;
    let bits = stream.bits(ch, a, a + nfft * (nseg + 1) / 2)?;
    let x: Vec<f64> = bits.into_iter().map(|b| b as f64).collect();
    let p = an::welch(&x, nfft, nseg);
    let f = an::freqs(nfft, r as f64);
    let mut edges: Vec<f64> = OOB_EDGES
        .iter()
        .copied()
        .filter(|&e| e < r as f64 / 2.0)
        .collect();
    edges.push(r as f64 / 2.0);
    let mut bands = Map::new();
    for w in edges.windows(2) {
        let (lo, hi) = (w[0], w[1]);
        let s: f64 = p
            .iter()
            .zip(&f)
            .filter(|(_, &hz)| hz >= lo && hz < hi)
            .map(|(v, _)| v)
            .sum();
        bands.insert(
            format!("{}-{} kHz", lo / 1e3, hi / 1e3),
            db_value(an::db(s) + an::SINE_REF_DB),
        );
    }
    let oob: f64 = p
        .iter()
        .zip(&f)
        .filter(|(_, &hz)| (100e3..1e6).contains(&hz))
        .map(|(v, _)| v)
        .sum();
    let tot: f64 = p.iter().sum();
    Ok(json!({
        "bands_dbfs": bands,
        "bin_hz": r as f64 / nfft as f64,
        "total_dbfs": db_value(an::db(tot) + an::SINE_REF_DB),
        "oob_100k_1m_dbfs": db_value(an::db(oob) + an::SINE_REF_DB),
    }))
}

struct ImpulseCurves {
    delay_s: f64,
    positive: bool,
    f: Vec<f64>,
    mag: Vec<f64>,
    gd: Vec<f64>,
    f_hi: f64,
}

fn impulse_curves(stream: &DsdOut, in_rate: u32, ctl: &dyn Control) -> Result<ImpulseCurves> {
    let fs = analysis_rate(stream.rate);
    let y = pcm_win(stream, 0, 0.0, 2.0 * IMPULSE_AT_S, fs, 0.0, 20000.0, ctl)?;
    let (peak, positive) = crate::measure::impulse_peak(&y, fs, 0)?;
    let w = (0.25 * fs as f64) as usize;
    if peak < w || peak + w > y.len() {
        return Err(Error::Format(format!(
            "the impulse comes out {:+.3} s from where it went in: more than {MAX_DELAY_S} s",
            peak as f64 / fs as f64 - IMPULSE_AT_S
        )));
    }
    let k = (RESPONSE_HALF_S * fs as f64) as usize;
    let win = tukey(2 * k, 0.2, true);
    let h: Vec<f64> = y[peak - k..peak + k]
        .iter()
        .zip(&win)
        .map(|(a, b)| a * b)
        .collect();
    let (f, mag, _) = an::response_from_impulse(&h, fs as f64, NFFT);
    let (_, gd) = an::group_delay_us(&h, fs as f64, NFFT);
    Ok(ImpulseCurves {
        delay_s: peak as f64 / fs as f64 - IMPULSE_AT_S,
        positive,
        f,
        mag,
        gd,
        f_hi: 20000.0f64.min(0.45 * in_rate as f64),
    })
}

fn stable_report(stream: &DsdOut, t0: f64, t1: f64, ctl: &dyn Control) -> Result<Value> {
    let a = (t0 * stream.rate as f64) as usize;
    let b = ((t1 * stream.rate as f64) as usize).min(stream.samples());
    let mut scan = an::StabilityScan::new(28);
    stream.for_each_piece(0, a, b, ctl, |bits| scan.feed(bits))?;
    scan.report()
}

fn psum(a: f64, b: f64) -> f64 {
    10.0 * (10f64.powf(a / 10.0) + 10f64.powf(b / 10.0)).log10()
}

pub fn effective_limit(
    kind: &str,
    limit: Option<f64>,
    rule: Option<&str>,
    src: Option<f64>,
) -> Option<f64> {
    let (Some(lim), Some(s)) = (limit, src) else {
        return limit;
    };
    if rule != Some("sum") {
        return limit;
    }
    match kind {
        "max" => Some(psum(lim, s) + SOURCE_ALLOWANCE_DB),
        "min" => Some(-psum(-lim, -s) - SOURCE_ALLOWANCE_DB),
        _ => limit,
    }
}

pub fn judge(
    f_map: &Map<String, Value>,
    form: &str,
    src: Option<&Map<String, Value>>,
    limits: &[Limit],
) -> Vec<Value> {
    let mut rows = Vec::new();
    for l in limits {
        if l.form == "full" && form != "full" {
            continue;
        }
        let sv = src.and_then(|m| m.get(l.key)).and_then(db_of);
        let lim = effective_limit(l.kind, l.limit, l.source_rule, sv);
        let raw = f_map.get(l.key);
        let mut row = json!({
            "key": l.key,
            "label": l.label,
            "value": raw.cloned().unwrap_or(Value::Null),
            "limit": lim,
            "kind": l.kind,
            "unit": l.unit,
        });
        match raw {
            None => {
                row["pass"] = json!(false);
                row["note"] = json!("not measured");
            }
            Some(v) if l.kind == "true" => {
                row["pass"] = json!(v.as_bool() == Some(true));
            }
            // a search for tones that found none; every other figure without a value was not measured, and that is no pass
            Some(Value::Null) if l.key.contains("_line_") => {
                row["pass"] = json!(true);
                row["note"] = json!("none found");
            }
            Some(Value::Null) => {
                row["pass"] = json!(false);
                row["note"] = json!("not measured");
            }
            Some(v) => {
                let mut x = db_of(v).unwrap_or(f64::NAN);
                if l.source_rule == Some("rel") && l.key.starts_with("level_") {
                    if let Some(s) = sv {
                        x -= s;
                        row["value"] = db_value(x);
                    }
                }
                let pass = if !x.is_finite() {
                    l.kind == "max" && x < 0.0
                } else {
                    match (l.kind, lim) {
                        ("max", Some(lv)) => x <= lv,
                        ("min", Some(lv)) => x >= lv,
                        ("abs", Some(lv)) => x.abs() <= lv,
                        _ => false,
                    }
                };
                row["pass"] = json!(pass);
            }
        }
        rows.push(row);
    }
    rows
}

fn derive(f_map: &mut Map<String, Value>) {
    let lv0 = f_map
        .get("gain_db")
        .and_then(|v| v.as_f64())
        .map(|g| ref_dbfs() + g);
    let mut errs = Vec::new();
    let keys: Vec<String> = f_map
        .keys()
        .filter(|k| k.starts_with("_level_m"))
        .cloned()
        .collect();
    for k in keys {
        if let (Ok(step), Some(base), Some(val)) = (k[8..].parse::<i32>(), lv0, db_of(&f_map[&k])) {
            let e = val - (base - step as f64);
            if step == 60 || step == 100 {
                f_map.insert(format!("level_m{step}_error_db"), db_value(e));
            }
            errs.push(e);
        }
    }
    if errs.len() >= LADDER_DB.len() {
        if let Some(mx) = errs.into_iter().max_by(|a, b| a.abs().total_cmp(&b.abs())) {
            f_map.insert("level_ladder_error_db".into(), db_value(mx));
        }
    }
    if let (Some(a), Some(d)) = (
        f_map.get("_dr_after_burst").and_then(|v| v.as_f64()),
        f_map.get("dr_20k_db").and_then(|v| v.as_f64()),
    ) {
        f_map.insert("overload_dr_loss_db".into(), json!(d - a));
    }
    f_map.retain(|k, _| !k.starts_with('_'));
}

#[allow(clippy::too_many_arguments)]
fn analyse_tag(
    tag: &str,
    stream: &DsdOut,
    lat: f64,
    in_rate: u32,
    f_map: &mut Map<String, Value>,
    extra: &mut Map<String, Value>,
    ctl: &dyn Control,
) -> Result<()> {
    let fs = analysis_rate(stream.rate);
    let fsf = fs as f64;
    let f0 = f1k();
    let win = |t0: f64, ch: usize| {
        pcm_win(
            stream,
            ch,
            t0 + lat,
            NFFT as f64 / fsf,
            fs,
            0.05,
            20000.0,
            ctl,
        )
    };
    match tag {
        "tone_0" => {
            let y = win(LEAD_S, 0)?;
            let m = an::tone_metrics(&y, fsf, f0, NFFT, (20.0, 20000.0), 9, None);
            f_map.insert("thdn_0_db".into(), m["thdn_db"].clone());
            f_map.insert("thd_0_db".into(), m["thd_db"].clone());
            f_map.insert(
                "gain_db".into(),
                db_value(db_of(&m["fundamental_dbfs"]).unwrap_or(f64::NAN) - ref_dbfs()),
            );
            extra.insert("largest_harmonic".into(), m["largest_harmonic"].clone());
            if stream.channels() > 1 {
                let y1 = win(LEAD_S, 1)?;
                let cm = an::channel_match(&y, &y1, fsf, f0, NFFT);
                f_map.insert("channel_gain_diff_db".into(), cm["gain_diff_db"].clone());
                f_map.insert(
                    "channel_phase_diff_deg".into(),
                    cm["phase_diff_deg"].clone(),
                );
            }
            extra.insert(
                "out_of_band_tone".into(),
                bitstream_spectrum(stream, 0, 0.5, 1 << 16, 31)?["bands_dbfs"].clone(),
            );
        }
        "tone_m20" => {
            let y = win(LEAD_S, 0)?;
            let m = an::tone_metrics(&y, fsf, f0, NFFT, (20.0, 20000.0), 9, None);
            f_map.insert("thdn_m20_db".into(), m["thdn_db"].clone());
            f_map.insert("thd_m20_db".into(), m["thd_db"].clone());
            f_map.insert("_level_m20".into(), m["fundamental_dbfs"].clone());
        }
        "tone_m60" => {
            let y = win(LEAD_S, 0)?;
            for (name, hi) in [("20k", 20000.0), ("50k", 50000.0), ("100k", 100000.0)] {
                f_map.insert(
                    // a level that is off lowers the range here as well as failing its own limit: the strict side
                    format!("dr_{name}_db"),
                    an::dynamic_range(&y, fsf, f0, NFFT, (20.0, hi))["dr_db"].clone(),
                );
            }
            f_map.insert(
                "dr_a_db".into(),
                an::dynamic_range(&y, fsf, f0, NFFT, (20.0, 20000.0))["dr_a_db"].clone(),
            );
            f_map.insert(
                "_level_m60".into(),
                db_value(an::tone_level_db(&y, fsf, f0, NFFT)),
            );
        }
        "tone_peak" => {
            let y = win(LEAD_S, 0)?;
            let m = an::tone_metrics(&y, fsf, f0, NFFT, (20.0, 20000.0), 9, None);
            f_map.insert("thdn_peak_db".into(), m["thdn_db"].clone());
            let s = stable_report(stream, 0.3, LEAD_S + WIN_S, ctl)?;
            f_map.insert(
                "stable_peak".into(),
                json!(s["saturated"].as_bool() != Some(true)),
            );
            extra.insert(
                "peak_modulation_pct".into(),
                json!([s["min_modulation_pct"], s["max_modulation_pct"]]),
            );
        }
        "silence" | "tiny" => {
            let y = pcm_win(
                stream,
                0,
                0.5 + lat,
                2.5 * NFFT as f64 / fsf,
                fs,
                0.05,
                20000.0,
                ctl,
            )?;
            let (out, _, p) = an::noise_floor(
                &y,
                fsf,
                NFFT,
                4,
                &[(20.0, 20000.0), (20.0, 50000.0), (20.0, 100000.0)],
            );
            let k1 = an::tone_bin(f0, NFFT, fsf);
            let pre = if tag == "silence" { "idle" } else { "tiny" };
            if tag == "silence" {
                f_map.insert("noise_20k_dbfs".into(), out["bands"]["20-20000"].clone());
                f_map.insert("noise_50k_dbfs".into(), out["bands"]["20-50000"].clone());
                f_map.insert("noise_100k_dbfs".into(), out["bands"]["20-100000"].clone());
                f_map.insert("noise_a_dbfs".into(), out["a_weighted_dbfs"].clone());
                f_map.insert("dc_zero_dbfs".into(), an::dc_offset(&y)["dc_dbfs"].clone());
                let mut sp = bitstream_spectrum(stream, 0, 0.5, 1 << 16, 31)?;
                f_map.insert(
                    "oob_100k_1m_dbfs".into(),
                    sp.as_object_mut()
                        .unwrap()
                        .remove("oob_100k_1m_dbfs")
                        .unwrap(),
                );
                extra.insert("out_of_band".into(), sp);
            } else {
                f_map.insert(
                    "_level_m100".into(),
                    db_value(an::db(an::lobe_power(&p, k1, an::LOBE)) + an::SINE_REF_DB),
                );
                extra.insert(
                    "tiny_dc_out".into(),
                    json!(y.iter().sum::<f64>() / y.len() as f64),
                );
            }
            let skip: &[usize] = if tag == "silence" { &[] } else { &[k1] };
            for (name, lo, hi) in [("20k", 20.0, 20000.0), ("100k", 20000.0, 100000.0)] {
                let ln = strongest_line(&p, fsf, NFFT, lo, hi, skip);
                f_map.insert(
                    format!("{pre}_line_{name}_dbfs"),
                    ln.get("dbfs").cloned().unwrap_or(Value::Null),
                );
                extra.insert(format!("{pre}_line_{name}"), ln);
            }
        }
        "ccif" => {
            let (g1, g2) = (
                sg::coherent_freq(19000.0, FS_441 as f64, NFFT),
                sg::coherent_freq(20000.0, FS_441 as f64, NFFT),
            );
            let y = win(LEAD_S, 0)?;
            f_map.insert(
                "imd_ccif_db".into(),
                an::imd_ccif(&y, fsf, NFFT, g1, g2)["imd_db"].clone(),
            );
        }
        "smpte" => {
            let (f1, f2) = (
                sg::coherent_freq(60.0, FS_441 as f64, NFFT),
                sg::coherent_freq(7000.0, FS_441 as f64, NFFT),
            );
            let y = win(LEAD_S, 0)?;
            f_map.insert(
                "imd_smpte_db".into(),
                an::imd_smpte(&y, fsf, NFFT, f1, f2, 4)["imd_db"].clone(),
            );
        }
        "overload" => {
            let t1 = BURST_AT_S + BURST_S + lat;
            let y = win(BURST_AT_S + BURST_S + AFTER_S, 0)?;
            f_map.insert(
                "_dr_after_burst".into(),
                an::dynamic_range(&y, fsf, f0, NFFT, (20.0, 20000.0))["dr_db"].clone(),
            );
            let s = stable_report(stream, t1 + 0.1, t1 + AFTER_S + WIN_S, ctl)?;
            f_map.insert(
                "overload_recovered".into(),
                json!(s["saturated"].as_bool() != Some(true)),
            );
            let sb = stable_report(stream, t1 - BURST_S, t1, ctl)?;
            extra.insert("burst_saturated".into(), sb["saturated"].clone());
        }
        "known" => {
            let y = win(LEAD_S, 0)?;
            let m = an::tone_metrics(&y, fsf, f0, NFFT, (20.0, 20000.0), 9, None);
            let want =
                an::db(KNOWN_LSB * KNOWN_LSB / 6.0 * (20000.0 - 20.0) / (in_rate as f64 / 2.0))
                    + an::SINE_REF_DB;
            f_map.insert(
                "known_thd_error_db".into(),
                db_value(db_of(&m["thd_db"]).unwrap_or(f64::NAN) - KNOWN_H3_DB),
            );
            f_map.insert(
                "known_noise_error_db".into(),
                db_value(db_of(&m["noise_dbfs"]).unwrap_or(f64::NAN) - want),
            );
            extra.insert("known".into(), json!({"thd_db": m["thd_db"], "noise_dbfs": m["noise_dbfs"], "noise_expected_dbfs": want}));
        }
        "hold" => {
            let s = stable_report(stream, 0.5, HOLD_S - 0.1, ctl)?;
            f_map.insert(
                "hold_stable".into(),
                json!(s["saturated"].as_bool() != Some(true)),
            );
            let a = an::tone_metrics(
                &pcm_win(
                    stream,
                    0,
                    LEAD_S + lat,
                    NFFT as f64 / fsf,
                    fs,
                    0.05,
                    20000.0,
                    ctl,
                )?,
                fsf,
                f0,
                NFFT,
                (20.0, 20000.0),
                9,
                None,
            )["thdn_db"]
                .as_f64()
                .unwrap_or(f64::NAN);
            let b = an::tone_metrics(
                &pcm_win(
                    stream,
                    0,
                    HOLD_S - TAIL_S - NFFT as f64 / fsf + lat,
                    NFFT as f64 / fsf,
                    fs,
                    0.05,
                    20000.0,
                    ctl,
                )?,
                fsf,
                f0,
                NFFT,
                (20.0, 20000.0),
                9,
                None,
            )["thdn_db"]
                .as_f64()
                .unwrap_or(f64::NAN);
            f_map.insert("hold_thdn_drift_db".into(), json!(b - a));
            extra.insert("hold".into(), json!({"seconds": HOLD_S, "thdn_start_db": a, "thdn_end_db": b, "longest_run": s["longest_run"]}));
        }
        "multitone" => {
            if family(stream.rate) != Some(44_100) {
                extra.insert(
                    "multitone".into(),
                    json!("not measured: multitone period requires the 44.1 kHz grid"),
                );
                return Ok(());
            }
            let n = 1usize << 17;
            let (_, _, bins) = sg::multitone_standard(ref_dbfs(), None, Some(in_rate as f64));
            let y = pcm_win(
                stream,
                0,
                1.0 + n as f64 / 44100.0 + lat,
                3.0 * n as f64 / 44100.0,
                44100,
                0.2,
                21500.0,
                ctl,
            )?;
            f_map.insert(
                "multitone_dfr_db".into(),
                an::multitone_metrics(&y, 44100.0, n, &bins, 3, None, 20000.0)["averaged"]
                    ["distortion_free_range_db"]
                    .clone(),
            );
        }
        t if t.starts_with("level_m") => {
            let y = win(LEAD_S, 0)?;
            f_map.insert(
                format!("_level_m{}", &t[7..]),
                db_value(an::tone_level_db(&y, fsf, f0, NFFT)),
            );
        }
        t if t.starts_with("tone_") => {
            let hz = match &t[5..] {
                "100" => 100.0,
                "10k" => 10000.0,
                "20k" => 19900.0,
                _ => return Ok(()),
            };
            let fc = sg::coherent_freq(hz, FS_441 as f64, NFFT);
            let y = win(LEAD_S, 0)?;
            let m = an::tone_metrics(&y, fsf, fc, NFFT, (20.0, 20000.0), 9, None);
            f_map.insert(format!("thdn_{}_db", &t[5..]), m["thdn_db"].clone());
        }
        _ => {}
    }
    Ok(())
}

/// Options for [`run`].
pub struct ModcheckOptions {
    pub command: Option<String>,
    /// Feed the device DSD files of this rate, made by the reference modulator, instead of PCM, for a DSD-to-DSD converter. What
    /// the source files read themselves is measured too and taken into account in the limits. See [`SOURCE_RATES`].
    pub source_dsd: Option<u32>,
    pub rates: Vec<u32>,
    pub form: String,
    pub in_rate: u32,
    pub out_dir: Option<PathBuf>,
    /// Level in dB to add to what the converter writes. For one that lowers the level on purpose: every figure is then read at the
    /// level of the input, and a level that is off by more than 0.1 dB fails.
    pub gain_db: f64,
    /// Raise the test signals by [`Self::gain_db`] instead of the output, so that 0 dB SACD is the level at the modulator's loop. The
    /// input files are 64-bit float then: the loud signals go beyond full scale.
    pub at_loop: bool,
    /// The samples of the PCM files the command reads, [`Subtype::Pcm32`] or [`Subtype::Float64`]. `None`: 32-bit integers, and
    /// 64-bit float with [`Self::at_loop`], which needs it. A 32-bit file bounds the figures at 192 dB, a float one does not.
    pub input_format: Option<Subtype>,
    /// Keep the input files of the command in this folder and use the ones that are already there, so that two machines can
    /// be given the same files. Needs a command: the built-in modulator reads no file.
    pub stimuli: Option<PathBuf>,
    /// Measure the built-in modulator at every rate too, and the input files by themselves, and put both beside the figures. It has no
    /// effect without a command: the built-in modulator is that floor.
    pub floor: bool,
    /// Read the noise in the audio band beside a tone at several levels too, in eight runs each: `noise_modulation` of each rate. It
    /// is not judged.
    pub noise_modulation: bool,
    /// The stop band of the reference decoder that reads every stream, also those of the floors.
    pub stop_band: StopBand,
}

/// The figures that have a floor: those that noise and distortion of the source add to. The DC is the mean of one record, which
/// the same modulator gives 16 dB apart when the record starts a few samples later: another run of it is no floor.
fn has_floor(key: &str) -> bool {
    key != "dc_zero_dbfs"
        && LIMITS
            .iter()
            .any(|l| l.key == key && l.source_rule == Some("sum"))
}

/// A signal through the built-in modulator: one mono file, and the design it used.
pub(crate) fn reference_file(
    tag: &str,
    x: &[f64],
    in_rate: u32,
    rate: u32,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<(DsdFile, String)> {
    let p = work.path(&format!("{tag}_{rate}_reference.dsf"));
    let src = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
        Box::new(
            x.chunks(1 << 16)
                .map(|c| c.iter().map(|v| v.clamp(-PEAK_LIMIT, PEAK_LIMIT)).collect()),
        )
    };
    let info = encode_to_file(&src, x.len(), in_rate, rate, Kind::Dsf, &p, ctl)?;
    Ok((DsdFile::open(&p)?, info.ntf))
}

/// What the built-in modulator reads at `rate` for the same signals: the figures of [`has_floor`].
fn reference_figures(
    sigs: &[(String, Vec<f64>)],
    in_rate: u32,
    rate: u32,
    stop_band: StopBand,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<Map<String, Value>> {
    let (mut f_map, mut extra) = (Map::new(), Map::new());
    for (tag, x) in sigs {
        // these give no figure with a floor
        if ["impulse", "overload", "hold"].contains(&tag.as_str()) || tag.starts_with("level_") {
            continue;
        }
        let (f, _) = reference_file(tag, x, in_rate, rate, work, ctl)?;
        let s = DsdOut::from_one(f).with_stop_band(stop_band);
        analyse_tag(tag, &s, 0.0, in_rate, &mut f_map, &mut extra, ctl)?;
    }
    f_map.retain(|k, _| has_floor(k));
    Ok(f_map)
}

/// What the PCM files read by themselves, with the analysers and the resolution the converter's output gets: the figures of
/// [`has_floor`] that a PCM file can have.
fn file_figures(sigs: &[(String, Vec<f64>)], in_rate: u32) -> Map<String, Value> {
    let fs = in_rate as f64;
    let n = nfft_for(fs, NFFT);
    let cf = |hz: f64| sg::coherent_freq(hz, FS_441 as f64, NFFT);
    let f0 = f1k();
    let mut o = Map::new();
    for (tag, x) in sigs {
        let lead = &x[((LEAD_S * fs) as usize).min(x.len())..];
        let tone = |f: f64| an::tone_metrics(lead, fs, f, n, (20.0, 20000.0), 9, None);
        match tag.as_str() {
            "tone_0" | "tone_m20" => {
                let m = tone(f0);
                let level = &tag[5..];
                o.insert(format!("thdn_{level}_db"), m["thdn_db"].clone());
                o.insert(format!("thd_{level}_db"), m["thd_db"].clone());
            }
            "tone_m60" => {
                for (name, hi) in [("20k", 20000.0), ("50k", 50000.0), ("100k", 100000.0)] {
                    let d = an::dynamic_range(lead, fs, f0, n, (20.0, hi));
                    o.insert(format!("dr_{name}_db"), d["dr_db"].clone());
                }
            }
            "tone_peak" => {
                o.insert("thdn_peak_db".into(), tone(f0)["thdn_db"].clone());
            }
            "tiny" => {
                let (_, _, p) = an::noise_floor(lead, fs, n, 4, &[]);
                let skip = [an::tone_bin(f0, n, fs)];
                for (name, lo, hi) in [("20k", 20.0, 20000.0), ("100k", 20000.0, 100000.0)] {
                    let line = strongest_line(&p, fs, n, lo, hi, &skip);
                    let level = line.get("dbfs").cloned().unwrap_or(Value::Null);
                    o.insert(format!("tiny_line_{name}_dbfs"), level);
                }
            }
            "ccif" => {
                let m = an::imd_ccif(lead, fs, n, cf(19000.0), cf(20000.0));
                o.insert("imd_ccif_db".into(), m["imd_db"].clone());
            }
            "smpte" => {
                let m = an::imd_smpte(lead, fs, n, cf(60.0), cf(7000.0), 4);
                o.insert("imd_smpte_db".into(), m["imd_db"].clone());
            }
            "tone_100" | "tone_10k" | "tone_20k" => {
                let (name, hz) = match tag.as_str() {
                    "tone_100" => ("100", 100.0),
                    "tone_10k" => ("10k", 10000.0),
                    _ => ("20k", 19900.0),
                };
                o.insert(format!("thdn_{name}_db"), tone(cf(hz))["thdn_db"].clone());
            }
            "multitone" => {
                let (x1, _, bins) = sg::multitone_standard(ref_dbfs(), None, Some(fs));
                let y = &x[in_rate as usize + x1.len()..];
                let m = an::multitone_metrics(y, fs, x1.len(), &bins, 3, None, 20000.0);
                let dfr = m["averaged"]["distortion_free_range_db"].clone();
                o.insert("multitone_dfr_db".into(), dfr);
            }
            // zero input is exact zeros in the file
            _ => {}
        }
    }
    o
}

/// Put the two floors beside the figures of a verdict: `reference_db`, `test_signal_db`, and `at_floor`: is the figure within
/// [`FLOOR_MARGIN_DB`] of one of them, or beyond it? Null when that cannot be said.
fn add_floors(
    verdict: &mut [Value],
    reference: Option<&Map<String, Value>>,
    signal: &Map<String, Value>,
) {
    for row in verdict {
        let key = row["key"].as_str().unwrap_or("").to_string();
        if !has_floor(&key) {
            continue;
        }
        let of = |m: Option<&Map<String, Value>>| m.and_then(|m| m.get(&key)).cloned();
        let (reference, signal) = (of(reference), of(Some(signal)));
        let higher = row["kind"] == "min";
        let near = |f: &Option<Value>| -> Option<bool> {
            let (v, f) = (db_of(&row["value"])?, db_of(f.as_ref()?)?);
            Some(if higher {
                v >= f - FLOOR_MARGIN_DB
            } else {
                v <= f + FLOOR_MARGIN_DB
            })
        };
        let at = match (near(&reference), near(&signal)) {
            (None, None) => None,
            (a, b) => Some(a == Some(true) || b == Some(true)),
        };
        row["reference_db"] = json!(reference);
        row["test_signal_db"] = json!(signal);
        row["at_floor"] = json!(at);
    }
}

/// The level in dB SACD of the signal a figure is read from: of a tone, or of a sine with the same peak. `None` for a figure of
/// digital silence, of the impulse, of the burst or of several levels.
fn signal_level(key: &str) -> Option<f64> {
    Some(match key {
        "gain_db"
        | "thdn_0_db"
        | "thd_0_db"
        | "thdn_100_db"
        | "thdn_10k_db"
        | "thdn_20k_db"
        | "imd_ccif_db"
        | "imd_smpte_db"
        | "multitone_dfr_db"
        | "channel_gain_diff_db"
        | "channel_phase_diff_deg"
        | "deterministic"
        | "known_thd_error_db"
        | "known_noise_error_db" => 0.0,
        "thdn_m20_db" | "thd_m20_db" => -20.0,
        "dr_20k_db" | "dr_50k_db" | "dr_100k_db" | "level_m60_error_db" => -60.0,
        "tiny_line_20k_dbfs" | "tiny_line_100k_dbfs" | "level_m100_error_db" => -100.0,
        "thdn_peak_db" | "stable_peak" | "hold_stable" | "hold_thdn_drift_db" => {
            dbfs_to_sacd(peak_dbfs())
        }
        _ => return None,
    })
}

/// Put `loop_input_db_sacd` beside the figures of a verdict: the level at which the signal reaches the modulator's loop, that of the
/// signal and `change_db`, what the converter does to it.
fn add_loop_input(verdict: &mut [Value], change_db: f64) {
    for row in verdict {
        if let Some(level) = signal_level(row["key"].as_str().unwrap_or("")) {
            row["loop_input_db_sacd"] = db_value(level + change_db);
        }
    }
}

/// The name of a DSD source of this rate, if there is one.
fn source_name(rate: u32) -> Option<&'static str> {
    SOURCE_RATES
        .iter()
        .find(|(_, r)| *r == rate)
        .map(|(n, _)| *n)
}

/// Is a kept input file the one this run would write? A WAV file may differ by the last bits of the machine's sine; the
/// bits of a DSD file (`wav` is `None`) may all differ for that reason, so there only the size and the format count.
fn same_input(kept: &Path, fresh: &Path, samples: usize, wav: Option<Subtype>) -> Result<bool> {
    if std::fs::metadata(kept)?.len() != std::fs::metadata(fresh)?.len() {
        return Ok(false);
    }
    let Some(format) = wav else {
        let new = DsdFile::open(fresh)?;
        return Ok(DsdFile::open(kept).is_ok_and(|old| {
            old.validate().is_ok()
                && (old.channels, old.rate, old.samples) == (new.channels, new.rate, new.samples)
        }));
    };
    let (a, b) = (std::fs::read(kept)?, std::fs::read(fresh)?);
    let float = format == Subtype::Float64;
    let bytes = if float { 8 } else { 4 };
    let head = b.len() - samples * 2 * bytes; // stereo
    let same = |x: &[u8], y: &[u8]| {
        if float {
            let value = |c: &[u8]| c.try_into().map_or(f64::NAN, f64::from_le_bytes);
            (value(x) - value(y)).abs() <= 1e-12
        } else {
            let value = |c: &[u8]| i64::from(i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            (value(x) - value(y)).abs() <= 2
        }
    };
    Ok(a[..head] == b[..head]
        && a[head..]
            .chunks_exact(bytes)
            .zip(b[head..].chunks_exact(bytes))
            .all(|(x, y)| same(x, y)))
}

/// The file in the `--stimuli` folder for an input just made: the one that is there, or a copy of the new one.
fn keep_input(
    dir: &Path,
    name: &str,
    fresh: &Path,
    samples: usize,
    wav: Option<Subtype>,
) -> Result<PathBuf> {
    let kept = dir.join(name);
    if !kept.exists() {
        // under another name first: an interrupted copy must not be taken for the file
        let part = dir.join(format!("{name}.part"));
        if part.symlink_metadata().is_ok() {
            std::fs::remove_file(&part)?; // left by an interrupted run; a link is not followed
        }
        let mut to = std::fs::File::create_new(&part)?;
        std::io::copy(&mut std::fs::File::open(fresh)?, &mut to)?;
        drop(to);
        std::fs::rename(&part, &kept)?;
    } else if !same_input(&kept, fresh, samples, wav)? {
        return Err(Error::Invalid(format!(
            "{} is not the input this run needs: use an empty --stimuli folder",
            kept.display()
        )));
    }
    std::fs::remove_file(fresh)?;
    Ok(kept)
}

/// SHA-256 of the samples the built-in modulator is given; it reads no file.
fn samples_sha256(x: &[f64]) -> String {
    let mut h = Sha256::new();
    for v in x {
        h.update(v.to_le_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// What [`compare`] found, in signals over all rates.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// The same input gave the same bits.
    pub same: usize,
    /// The same input gave other bits.
    pub different: usize,
    /// The inputs differ or are not known, a result has no output, or the signal is in one result only.
    pub not_compared: usize,
    /// One line for each signal that is not the same.
    pub notes: Vec<String>,
}

impl Comparison {
    /// `Some(true)`: every output is the same. `Some(false)`: one differs. `None`: none differs, but not all could be compared.
    pub fn verdict(&self) -> Option<bool> {
        if self.different > 0 {
            Some(false)
        } else if self.same > 0 && self.not_compared == 0 {
            Some(true)
        } else {
            None
        }
    }
}

/// Compare the output bits recorded in two results of [`run`], for example from two machines.
pub fn compare(a: &Value, b: &Value) -> Result<Comparison> {
    // the input and the output of a signal; an output of `None` is a signal the converter gave no file for
    type Hashes = BTreeMap<(u32, String), (Option<String>, Option<String>)>;
    let read = |res: &Value| -> Result<Hashes> {
        let bad = || Error::Invalid("not a result of modcheck (modcheck.json)".into());
        let mut all = Hashes::new();
        for r in res["rates"].as_array().ok_or_else(bad)? {
            let rate = r["rate"].as_u64().and_then(|v| u32::try_from(v).ok());
            let rate = rate.ok_or_else(bad)?;
            for (tag, h) in r["hashes"].as_object().ok_or_else(bad)? {
                let output = match h.get("output") {
                    Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => return Err(bad()),
                };
                let input = h["input"].as_str().map(str::to_string);
                all.insert((rate, tag.clone()), (input, output));
            }
        }
        Ok(all)
    };
    let (a, b) = (read(a)?, read(b)?);
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).collect();
    let mut c = Comparison::default();
    for k in keys {
        let why = match (a.get(k), b.get(k)) {
            (Some((_, None)), Some((_, None))) => {
                c.not_compared += 1;
                "not compared, no output in either result"
            }
            (Some((_, None)), Some(_)) | (Some(_), Some((_, None))) => {
                c.not_compared += 1;
                "not compared, no output in one result"
            }
            (Some((Some(ia), oa)), Some((Some(ib), ob))) if ia == ib => {
                if oa == ob {
                    c.same += 1;
                    continue;
                }
                c.different += 1;
                "DIFFERENT bits for the same input"
            }
            (Some((Some(_), _)), Some((Some(_), _))) => {
                c.not_compared += 1;
                "not compared, the inputs differ"
            }
            (Some(_), Some(_)) => {
                c.not_compared += 1;
                "not compared, a result does not say what the input was"
            }
            _ => {
                c.not_compared += 1;
                "not compared, only in one result"
            }
        };
        let tag = k.1.escape_debug();
        c.notes.push(format!("{} {tag}: {why}", rate_label(k.0)));
    }
    Ok(c)
}

/// A signal as a stereo DSD file at `rate` from the reference modulator. That modulator has no overload protection: the burst would
/// leave its loop saturated to the end of the file. So the parts before, in and after the burst are encoded apart, each from
/// a loop at rest: the file still saturates in the burst and is clean after it.
fn dsd_source(
    tag: &str,
    x: &[f64],
    in_rate: u32,
    rate: u32,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<PathBuf> {
    let n1 = (BURST_AT_S * in_rate as f64) as usize;
    let nb = (BURST_S * in_rate as f64) as usize;
    let parts: Vec<&[f64]> = if tag == "overload" {
        vec![&x[..n1], &x[n1..n1 + nb], &x[n1 + nb..]]
    } else {
        vec![x]
    };
    let mut bits: Vec<i8> = vec![];
    for (k, p) in parts.iter().enumerate() {
        let path = work.path(&format!("{tag}-part{k}.dsf"));
        let src = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
            Box::new(p.chunks(1 << 16).map(<[f64]>::to_vec))
        };
        encode_to_file(&src, p.len(), in_rate, rate, Kind::Dsf, &path, ctl)?;
        let f = DsdFile::open(&path)?;
        bits.extend(f.bits(0, 0, p.len() * (rate / in_rate) as usize)?);
        drop(f);
        std::fs::remove_file(&path)?;
    }
    let path = work.path(&format!("{tag}-source.dsf"));
    let mut w = DsdWriter::create(&path, Kind::Dsf, 2, rate, bits.len())?;
    w.write(&[&bits, &bits])?;
    w.finish()?;
    Ok(path)
}

/// The input file of the command for a signal: DSD from the reference modulator, or a WAV file, raised by the gain where asked for.
pub(crate) fn write_input(
    opts: &ModcheckOptions,
    tag: &str,
    x: &[f64],
    format: Subtype,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<PathBuf> {
    if let Some(rate) = opts.source_dsd {
        return dsd_source(tag, x, opts.in_rate, rate, work, ctl);
    }
    let p = work.path(&format!("{tag}.wav"));
    let mut y = x.to_vec();
    if opts.at_loop {
        let g = db_to_amp(opts.gain_db);
        y.iter_mut().for_each(|v| *v *= g);
    }
    write_wav(&p, &[y.clone(), y], opts.in_rate, format)?;
    Ok(p)
}

/// A signal as the built-in modulator gets it for the floor: as the converter reads it from its file. A DSD source is made from the
/// signal itself, and 64-bit float rounds nothing. The raised level of `at_loop` is one for the converter: the floors are those of the
/// signals at the loop.
pub(crate) fn as_read(opts: &ModcheckOptions, x: &[f64], format: Subtype) -> Vec<f64> {
    if opts.source_dsd.is_some() || opts.at_loop {
        x.to_vec()
    } else {
        in_file(x, format)
    }
}

/// What is added to the output of the converter: nothing when the input has it already.
pub(crate) fn make_up(opts: &ModcheckOptions) -> f64 {
    if opts.at_loop {
        0.0
    } else {
        opts.gain_db
    }
}

/// The file the command wrote for `seconds` of sound, checked and ready to be decoded.
pub(crate) fn written(
    opts: &ModcheckOptions,
    path: &Path,
    rate: u32,
    seconds: f64,
) -> Result<DsdOut> {
    let f = DsdFile::open(path)?;
    f.validate()?;
    device::check_dsd("the converter", &f, rate, 2, seconds)?;
    let out = DsdOut::from_one(f).with_gain_db(make_up(opts));
    Ok(out.with_stop_band(opts.stop_band))
}

/// Ripple and group-delay variation of an impulse record, over the source's own when there is one.
fn response(c: &ImpulseCurves, src: Option<&ImpulseCurves>, f_map: &mut Map<String, Value>) {
    let at = |x: f64, xs: &[f64], ys: &[f64]| {
        let k = xs.partition_point(|v| *v <= x).clamp(1, xs.len() - 1);
        ys[k - 1] + (ys[k] - ys[k - 1]) * (x - xs[k - 1]) / (xs[k] - xs[k - 1])
    };
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (i, &hz) in c.f.iter().enumerate() {
        if hz < 20.0 || hz > c.f_hi {
            continue;
        }
        let mut v = [c.mag[i], c.gd[i]];
        if let Some(s) = src {
            v[0] -= at(hz, &s.f, &s.mag);
            v[1] -= at(hz, &s.f, &s.gd);
        }
        for k in 0..2 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    if hi[0] >= lo[0] {
        f_map.insert("ripple_db".into(), json!(hi[0] - lo[0]));
        f_map.insert("group_delay_var_us".into(), json!(hi[1] - lo[1]));
        f_map.insert("response_band_hz".into(), json!([20.0, c.f_hi]));
    }
}

/// Run modcheck on the built-in reference modulator (`command: None`) or a CLI modulator template.
pub fn run(opts: &ModcheckOptions, ctl: &dyn Control) -> Result<Value> {
    if opts.form != "gate" && opts.form != "full" {
        return Err(Error::Invalid("--form must be gate or full".into()));
    }
    let self_check = opts.command.is_none();
    if self_check && opts.source_dsd.is_some() {
        return Err(Error::Invalid(
            "the reference modulator takes PCM: a DSD source needs --command".into(),
        ));
    }
    let source = match opts.source_dsd {
        None => "pcm",
        Some(rate) => source_name(rate)
            .ok_or_else(|| Error::Invalid(format!("a DSD source cannot have {rate} Hz")))?,
    };
    if !opts.gain_db.is_finite() || (self_check && opts.gain_db != 0.0) {
        return Err(Error::Invalid(
            "the gain is a number in dB for a converter given with --command".into(),
        ));
    }
    if opts.at_loop && (self_check || opts.source_dsd.is_some()) {
        return Err(Error::Invalid(
            "only PCM files for a converter given with --command can be raised by its gain".into(),
        ));
    }
    let format = match (opts.input_format, opts.at_loop) {
        (Some(_), _) if self_check || opts.source_dsd.is_some() => {
            return Err(Error::Invalid(
                "the input format is for the PCM files of a converter given with --command".into(),
            ));
        }
        (Some(Subtype::Float64), _) | (None, true) => Subtype::Float64,
        (Some(Subtype::Pcm32) | None, false) => Subtype::Pcm32,
        (Some(f), true) => {
            return Err(Error::Invalid(format!(
                "--at-loop needs float64 input files, not {}: the loud signals go beyond full scale",
                f.name()
            )));
        }
        (Some(f), false) => {
            return Err(Error::Invalid(format!(
                "modcheck writes pcm32 or float64 input files, not {}",
                f.name()
            )));
        }
    };
    let stimuli = match &opts.stimuli {
        Some(_) if self_check => {
            return Err(Error::Invalid(
                "the reference modulator reads no input files: --stimuli needs --command".into(),
            ));
        }
        Some(d) => {
            std::fs::create_dir_all(d)?;
            Some(std::path::absolute(d)?)
        }
        None => None,
    };
    let t_start = Instant::now();
    let sigs = signal_set(&opts.form, opts.in_rate, self_check);
    let mut rates = opts.rates.clone();
    rates.sort_unstable();
    rates.dedup();
    let limits: Vec<Limit> = if self_check {
        LIMITS
            .iter()
            .copied()
            .filter(|l| !REFERENCE_SKIPS.contains(&l.key))
            .chain(SELF_LIMITS.iter().copied())
            .collect()
    } else {
        LIMITS.to_vec()
    };
    let mut work = Work::new(None)?;
    let mut sources: Vec<PathBuf> = vec![];
    let mut input_hashes: Vec<String> = vec![];
    for (tag, x) in &sigs {
        if self_check {
            input_hashes.push(samples_sha256(x));
            continue;
        }
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        let fresh = write_input(opts, tag, x, format, &mut work, ctl)?;
        let name = match opts.source_dsd {
            Some(_) => format!("{tag}-{}-{source}.dsf", opts.in_rate),
            None => format!("{tag}-{}.wav", opts.in_rate),
        };
        let p = match &stimuli {
            Some(d) => {
                let wav = opts.source_dsd.is_none().then_some(format);
                keep_input(d, &name, &fresh, x.len(), wav)?
            }
            None => fresh,
        };
        input_hashes.push(sha256_path(&p)?);
        sources.push(p);
    }
    let floors = opts.floor && !self_check;
    let mut source_figures: Option<Map<String, Value>> = None;
    let mut source_curves: Option<ImpulseCurves> = None;
    if opts.source_dsd.is_some() {
        let (mut f_map, mut extra) = (Map::new(), Map::new());
        for ((tag, _), p) in sigs.iter().zip(&sources) {
            let s = DsdOut::borrow(DsdFile::open(p)?).with_stop_band(opts.stop_band);
            if tag == "impulse" {
                source_curves = Some(impulse_curves(&s, opts.in_rate, ctl)?);
            } else {
                let lat = source_curves.as_ref().map_or(0.0, |c| c.delay_s);
                analyse_tag(tag, &s, lat, opts.in_rate, &mut f_map, &mut extra, ctl)?;
            }
        }
        derive(&mut f_map);
        source_figures = Some(f_map);
    }
    let as_read: Vec<(String, Vec<f64>)> = sigs
        .iter()
        .filter(|_| floors)
        .map(|(tag, x)| (tag.clone(), as_read(opts, x, format)))
        .collect();
    let signal_floor = match &source_figures {
        Some(f) => f.clone(),
        None => file_figures(&as_read, opts.in_rate),
    };
    let mut noise = Vec::new().into_iter();
    if opts.noise_modulation {
        noise = noise_table::measure(opts, &rates, format, &mut work, ctl)?.into_iter();
    }
    let mut rate_rows = Vec::new();
    for (ri, &rate) in rates.iter().enumerate() {
        let mut f_map = Map::new();
        let mut extra = Map::new();
        let mut hashes = Map::new();
        let mut errors = Vec::new();
        let (mut t_dev, mut t_an) = (0.0f64, 0.0f64);
        let mut lat = 0.0f64;
        let mut cur: Option<ImpulseCurves> = None;
        for (si, (tag, x)) in sigs.iter().enumerate() {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            let frac = (ri as f64 + si as f64 / sigs.len() as f64) / rates.len() as f64;
            ctl.progress(frac, &format!("{}: {tag}", rate_label(rate)));
            let t0 = Instant::now();
            let stream_res: Result<DsdOut> = if self_check {
                reference_file(tag, x, opts.in_rate, rate, &mut work, ctl).map(|(f, ntf)| {
                    extra.insert("reference_design".into(), json!(ntf));
                    DsdOut::dual_mono(f).with_stop_band(opts.stop_band)
                })
            } else {
                let cmd = opts.command.as_deref().unwrap();
                let run = |name: &str, work: &mut Work| -> Result<DsdOut> {
                    let o = work.path(&format!("{name}.dsf"));
                    run_template(cmd, &sources[si], &o, Some(rate), work, ctl)?;
                    // the file serves every rate, and its hash is in the result
                    if sha256_path_with(&sources[si], ctl)? != input_hashes[si] {
                        return Err(Error::Invalid(format!(
                            "the command changed its input file {}",
                            sources[si].display()
                        )));
                    }
                    written(opts, &o, rate, x.len() as f64 / opts.in_rate as f64)
                };
                let st = run(tag, &mut work);
                if tag == "tone_0" {
                    if let Ok(ref s1) = st {
                        if let Ok(s2) = run("tone_0_again", &mut work) {
                            let det = bits_sha256(s1)? == bits_sha256(&s2)?;
                            f_map.insert("deterministic".into(), json!(det));
                        }
                    }
                }
                st
            };
            let t1 = Instant::now();
            t_dev += (t1 - t0).as_secs_f64();
            match stream_res {
                Ok(stream) => {
                    hashes.insert(
                        tag.clone(),
                        json!({"input": input_hashes[si], "output": bits_sha256(&stream)?}),
                    );
                    let need_s = x.len() as f64 / opts.in_rate as f64;
                    let got_s = stream.samples() as f64 / stream.rate as f64;
                    let step_res: Result<()> = if got_s < need_s - 0.05 {
                        Err(Error::Format(format!(
                            "the output for {tag} is {got_s:.2} s, input was {need_s:.2} s"
                        )))
                    } else if tag == "impulse" {
                        impulse_curves(&stream, opts.in_rate, ctl).and_then(|c| {
                            lat = c.delay_s;
                            if lat.abs() > MAX_DELAY_S {
                                return Err(Error::Format(format!(
                                    "device delay {lat:+.3} s exceeds {MAX_DELAY_S} s"
                                )));
                            }
                            f_map.insert("delay_s".into(), json!(lat));
                            f_map.insert("polarity_normal".into(), json!(c.positive));
                            cur = Some(c);
                            Ok(())
                        })
                    } else {
                        analyse_tag(tag, &stream, lat, opts.in_rate, &mut f_map, &mut extra, ctl)
                    };
                    if let Err(e) = step_res {
                        errors.push(format!("{tag}: {e}"));
                    }
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => {
                    // named here too: `compare` must not take a signal that failed twice for one that is the same
                    hashes.insert(
                        tag.clone(),
                        json!({"input": input_hashes[si], "output": null}),
                    );
                    errors.push(format!("{tag}: {e}"));
                }
            }
            t_an += t1.elapsed().as_secs_f64();
        }
        if self_check {
            f_map.insert("deterministic".into(), json!(true));
        }
        if let Some(c) = &cur {
            response(c, source_curves.as_ref(), &mut f_map);
        }
        derive(&mut f_map);
        let fam = family(rate).unwrap_or(44_100);
        let judged = rate / fam >= 64 * JUDGED_FROM;
        let mut verdict = judge(&f_map, &opts.form, source_figures.as_ref(), &limits);
        let change = f_map.get("gain_db").and_then(db_of);
        let change = change.map(|g| g - make_up(opts));
        if let Some(change) = change {
            add_loop_input(&mut verdict, change);
        }
        let noise = noise.next().map(|t| {
            errors.extend(t.error.clone());
            t.result(change)
        });
        let (mut reference, mut no_floor) = (None, Value::Null);
        // a converter that gave nothing needs no floor
        if floors && f_map.keys().any(|k| has_floor(k)) {
            let frac = (ri as f64 + 1.0) / rates.len() as f64;
            ctl.progress(frac, &format!("{}: reference floor", rate_label(rate)));
            let quiet = CancelOnly(ctl);
            let stop = opts.stop_band;
            match reference_figures(&as_read, opts.in_rate, rate, stop, &mut work, &quiet) {
                Ok(f) => reference = Some(f),
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => no_floor = json!(e.to_string()),
            }
            add_floors(&mut verdict, reference.as_ref(), &signal_floor);
        }
        let ok = verdict.iter().all(|r| r["pass"].as_bool() == Some(true)) && errors.is_empty();
        rate_rows.push(json!({
            "rate": rate,
            "name": rate_label(rate),
            "judged": judged,
            "pass": if judged { json!(ok) } else { Value::Null },
            "limits_met": ok,
            "figures": f_map,
            "verdict": verdict,
            "reference_figures": reference,
            "no_reference": no_floor,
            "noise_modulation": noise,
            "tables": extra,
            "hashes": hashes,
            "errors": errors,
            "timing_s": {"device": (t_dev * 10.0).round() / 10.0, "analysis": (t_an * 10.0).round() / 10.0},
            "mib_per_minute_stereo": (mib_per_minute(rate, 2) * 10.0).round() / 10.0,
        }));
    }
    let judged_rows: Vec<&Value> = rate_rows
        .iter()
        .filter(|r| r["judged"].as_bool() == Some(true))
        .collect();
    let all_pass = !judged_rows.is_empty()
        && judged_rows
            .iter()
            .all(|r| r["pass"].as_bool() == Some(true));
    let mut res = json!({
        "tool": "audioproof modcheck",
        "gain_db": opts.gain_db,
        "gain_at": if opts.at_loop { "input" } else { "output" },
        "version": env!("CARGO_PKG_VERSION"),
        "device": opts.command.as_deref().unwrap_or("built-in reference modulator"),
        "self_check": self_check,
        "form": opts.form,
        "source": source,
        "input_format": (!self_check && opts.source_dsd.is_none()).then(|| format.name()),
        "reference_chain": crate::decoders::REFERENCE_CHAIN,
        "decoder_stop_band_db": opts.stop_band.db(),
        "in_rate": opts.in_rate,
        "rates": rate_rows,
        "pass": all_pass,
        "seconds": (t_start.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    });
    if let Some(f) = source_figures {
        res["source_figures"] = Value::Object(f);
    }
    if self_check {
        res["rows_not_measured"] = json!(REFERENCE_SKIPS);
    }
    if let Some(ref dir) = opts.out_dir {
        std::fs::create_dir_all(dir)?;
        std::fs::write(
            dir.join("modcheck.json"),
            serde_json::to_string_pretty(&res).unwrap() + "\n",
        )?;
        std::fs::write(dir.join("modcheck.md"), table(&res) + "\n")?;
    }
    ctl.progress(1.0, "Finished");
    Ok(res)
}

/// A figure as the table prints it.
fn shown(v: &Value, unit: &str) -> String {
    if let Some(b) = v.as_bool() {
        return if b { "yes" } else { "NO" }.to_string();
    }
    match db_of(v) {
        None => String::new(),
        Some(f64::NEG_INFINITY) => SILENT.to_string(),
        Some(x) if !x.is_finite() || x < -250.0 => {
            if x < 0.0 { "below -250" } else { "inf" }.to_string()
        }
        Some(x) if unit == "deg" || x.abs() < 1.0 => format!("{x:.3}"),
        Some(x) => format!("{x:.1}"),
    }
}

/// Render the modcheck result as a Markdown table. Where the result has floors, they stand beside the figures.
pub fn table(res: &Value) -> String {
    let rates = res["rates"].as_array().cloned().unwrap_or_default();
    if rates.is_empty() {
        return "no rates measured".into();
    }
    let rows_of = |r: &Value| r["verdict"].as_array().cloned().unwrap_or_default();
    let with_floors = |r: &Value| rows_of(r).iter().any(|v| v.get("at_floor").is_some());
    let floors = rates.iter().any(with_floors);
    let with_level = |r: &Value| {
        rows_of(r)
            .iter()
            .any(|v| !v["loop_input_db_sacd"].is_null())
    };
    let levels = rates.iter().any(with_level);
    let mut head = vec!["Figure".to_string(), "Limit".to_string()];
    if levels {
        head.push("Loop input, dB SACD".into());
    }
    if floors {
        head.push("Test file".into());
    }
    for r in &rates {
        let nm = r["name"].as_str().unwrap_or("");
        let sfx = if r["judged"].as_bool() == Some(true) {
            ""
        } else {
            " (reference row)"
        };
        head.push(format!("{nm}{sfx}"));
        if floors {
            head.push(format!("Floor at {nm}"));
        }
    }
    let mut lines = vec![
        format!("| {} |", head.join(" | ")),
        format!("|---|{}", "---:|".repeat(head.len() - 1)),
    ];
    let n_rows = rates[0]["verdict"].as_array().map_or(0, |v| v.len());
    for i in 0..n_rows {
        let row0 = &rates[0]["verdict"][i];
        let kind = row0["kind"].as_str().unwrap_or("");
        let unit = row0["unit"].as_str().unwrap_or("");
        let lim_str = match (kind, row0["limit"].as_f64()) {
            ("true", _) => "must hold".to_string(),
            ("max", Some(v)) => format!("at most {v} {unit}"),
            ("min", Some(v)) => format!("at least {v} {unit}"),
            ("abs", Some(v)) => format!("within +- {v} {unit}"),
            _ => String::new(),
        };
        let floor = |v: &Value| match v {
            Value::Null => "-".to_string(),
            v => shown(v, unit),
        };
        let mut cells = Vec::new();
        if levels {
            // one level, or one for each rate where the converter treats them differently
            let of = |r: &Value| db_of(&r["verdict"][i]["loop_input_db_sacd"]);
            let mut each: Vec<String> = rates
                .iter()
                .map(|r| of(r).map_or("-".into(), sacd_text))
                .collect();
            if each.iter().all(|v| *v == each[0]) {
                each.truncate(1);
            }
            cells.push(each.join(" / "));
        }
        if floors {
            // the same files at every rate
            let mut files = rates.iter().map(|r| &r["verdict"][i]["test_signal_db"]);
            cells.push(floor(files.find(|v| !v.is_null()).unwrap_or(&Value::Null)));
        }
        for r in &rates {
            let v = &r["verdict"][i];
            let mut c = if v["note"].as_str() == Some("not measured") {
                "not measured".to_string()
            } else if v["value"].is_null() {
                "none".to_string()
            } else {
                shown(&v["value"], unit)
            };
            if v["at_floor"].as_bool() == Some(true) {
                c.push_str(" \\*");
            }
            if r["judged"].as_bool() == Some(true) && v["pass"].as_bool() != Some(true) {
                c.push_str(" FAIL");
            }
            cells.push(c);
            if floors {
                cells.push(floor(&v["reference_db"]));
            }
        }
        lines.push(format!(
            "| {} | {} | {} |",
            row0["label"].as_str().unwrap_or(""),
            lim_str,
            cells.join(" | ")
        ));
    }
    lines.push(String::new());
    if levels {
        lines.push("Loop input: the level at which the test signal reaches the modulator's loop, after what the converter does to it.".into());
        lines.push(String::new());
    }
    if floors {
        lines.push(format!(
            "Floor: the built-in modulator with the same signals. Test file: what the input reads by itself.\n\\* Within {FLOOR_MARGIN_DB} dB of one of them or beyond it: the converter may be better than the figure says."
        ));
        for r in &rates {
            if let Some(why) = r["no_reference"].as_str() {
                let name = r["name"].as_str().unwrap_or("");
                lines.push(format!("No floor at {name}: {why}"));
            }
        }
        lines.push(String::new());
    }
    for r in &rates {
        noise_table::print(r, &mut lines);
    }
    if let Some(db) = res["decoder_stop_band_db"].as_u64() {
        lines.push(decoder_line(db));
        lines.push(String::new());
    }
    let pass = res["pass"].as_bool() == Some(true);
    lines.push(format!(
        "{}: form {}",
        if pass { "PASS" } else { "FAIL" },
        res["form"].as_str().unwrap_or("")
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mark begins 6 dB from the nearer floor, on the side of the less good figures, and goes on beyond the floor.
    #[test]
    fn a_figure_within_six_db_of_a_floor_is_marked() {
        let floor = |thdn: f64, dr: f64| -> Map<String, Value> {
            let v = json!({"thdn_0_db": thdn, "dr_20k_db": dr});
            v.as_object().unwrap().clone()
        };
        let (reference, file) = (floor(-175.0, 176.0), floor(-191.0, 192.0));
        let marks = |thdn: f64, dr: f64, reference: Option<&Map<String, Value>>| {
            let mut rows = judge(&floor(thdn, dr), "gate", None, LIMITS);
            add_floors(&mut rows, reference, &file);
            let at = |k: &str| rows.iter().find(|r| r["key"] == k).unwrap()["at_floor"].clone();
            assert!(rows.iter().find(|r| r["key"] == "gain_db").unwrap()["at_floor"].is_null());
            (at("thdn_0_db"), at("dr_20k_db"))
        };
        let (yes, no) = (json!(true), json!(false));
        assert_eq!(
            marks(-168.9, 169.9, Some(&reference)),
            (no.clone(), no.clone())
        );
        assert_eq!(
            marks(-169.1, 170.1, Some(&reference)),
            (yes.clone(), yes.clone())
        );
        assert_eq!(
            marks(-180.0, 181.0, Some(&reference)),
            (yes.clone(), yes.clone())
        );
        // only the file is known
        assert_eq!(marks(-180.0, 181.0, None), (no.clone(), no));
        assert_eq!(marks(-190.9, 191.9, None), (yes.clone(), yes));
    }

    /// The level at the loop is that of the signal and what the converter does to it; where it differs between the rates, each is shown.
    #[test]
    fn the_level_at_the_loop_stands_beside_the_figures() {
        let rate = |change: f64| {
            let mut rows = judge(&Map::new(), "full", None, LIMITS);
            add_loop_input(&mut rows, change);
            json!({"name": "x", "judged": false, "verdict": rows})
        };
        let line = |rates: Vec<Value>, label: &str| -> String {
            let t = table(&json!({"rates": rates, "form": "full"}));
            assert!(t.contains("| Limit | Loop input, dB SACD | x"), "{t}");
            t.lines().find(|l| l.contains(label)).unwrap().to_string()
        };
        for (label, same, both) in [
            ("1 kHz at 0 dB SACD", "| -6.02 |", "| -6.02 / 0.00 |"),
            ("(peak)", "| -2.92 |", "| -2.92 / 3.10 |"),
            ("(-60 dB method)", "| -66.02 |", "| -66.02 / -60.00 |"),
            ("Noise 20 Hz-20 kHz", "| - |", "| - |"),
        ] {
            let half = ref_dbfs();
            let l = line(vec![rate(half), rate(half)], label);
            assert!(l.contains(same), "{l}");
            let l = line(vec![rate(half), rate(-1e-9)], label);
            assert!(l.contains(both), "{l}");
        }
        // every figure that is read from a tone has a level
        for l in LIMITS {
            let tone = ["thd", "dr_", "imd_", "tiny_", "level_m", "hold_"]
                .iter()
                .any(|p| l.key.starts_with(p));
            assert!(!tone || signal_level(l.key).is_some(), "{}", l.key);
        }
    }

    /// Known answer: a 32-bit file holds a tone at 0 dB SACD with 191.8 dB below 20 kHz at 88.2 kHz, one at the peak level with
    /// 3.1 dB more.
    #[test]
    fn the_input_files_read_what_32_bits_give() {
        let sigs: Vec<_> = signal_set("full", 88_200, false)
            .into_iter()
            .map(|(tag, x)| (tag, in_file(&x, Subtype::Pcm32)))
            .collect();
        let f = file_figures(&sigs, 88_200);
        println!("{f:#?}");
        let db = |k: &str| f[k].as_f64().unwrap();
        let noise = 2f64.powi(-62) / 12.0 * (20_000.0 - 20.0) / 44_100.0;
        for (key, level) in [
            ("thdn_0_db", ref_dbfs()),
            ("thdn_m20_db", ref_dbfs() - 20.0),
            ("thdn_peak_db", peak_dbfs()),
            ("thdn_100_db", ref_dbfs()),
            ("thdn_10k_db", ref_dbfs()),
        ] {
            let want = 10.0 * (2.0 * noise).log10() - level;
            assert!((db(key) - want).abs() < 0.3, "{key}: {} {want}", db(key));
        }
        // every figure with a floor but those of digital silence, which has none, and the band above the file's own
        for l in LIMITS.iter().filter(|l| has_floor(l.key)) {
            let silent = ["noise_", "idle_", "oob_"]
                .iter()
                .any(|p| l.key.starts_with(p));
            assert_eq!(f.contains_key(l.key), !silent, "{}", l.key);
        }
    }
}

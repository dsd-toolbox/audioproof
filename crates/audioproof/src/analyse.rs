//! Analysers: one function per metric (port of `analyse.py`).
//!
//! Levels are dBFS (a full-scale sine peaks at 1.0); spectra are one-sided power spectra
//! normalised so that the sum over all bins equals the mean square of the signal. Results are
//! `serde_json::Value` objects with the Python key names, so they drop into `results.json`
//! unchanged; a value that Python writes as `-Infinity` or `NaN` is `null` here (JSON has no such
//! number). Tolerance against the Python: every figure within 1e-9 dB (the FFT differs in the last
//! bits); counts, flags and bin positions equal.

use crate::levels::{amp_to_db, db_value, ref_dbfs};
use dsd_signal::fft::{rfft, rfftfreq, unwrap};
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

const BH7: [f64; 7] = [
    0.27105140069342,
    0.43329793923448,
    0.21812299954311,
    0.06592544638803,
    0.01081174209837,
    0.00077658482522,
    0.00001388721735,
];
/// Main lobe of the 7-term window is +-7 bins; the margin keeps leakage below -180 dB.
pub const LOBE: usize = 10;
/// Noise levels are quoted re the rms of a full-scale sine: 10 log10(2).
pub const SINE_REF_DB: f64 = std::f64::consts::LOG10_2 * 10.0;
pub const DR_SPREAD_FLAG_DB: f64 = 1.0;
pub const LINE_OVER_MEDIAN_DB: f64 = 15.0;
pub const LINE_NEIGHBOURHOOD: usize = 100;

/// 7-term Blackman-Harris window of `n` points.
pub fn bh7(n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| {
            let mut w = 0.0;
            for (i, a) in BH7.iter().enumerate() {
                let sgn = if i % 2 == 0 { 1.0 } else { -1.0 };
                w += sgn * a * (2.0 * PI * i as f64 * k as f64 / n as f64).cos();
            }
            w
        })
        .collect()
}

/// A power in dB: minus infinity for exact zero, not a number for a ratio of nothing to nothing.
pub fn db(p: f64) -> f64 {
    10.0 * p.log10()
}

/// A power in dB for a curve that is drawn: a line needs a number, also where there is nothing.
pub(crate) fn db_drawn(p: f64) -> f64 {
    10.0 * p.max(1e-300).log10()
}

/// IEC 61672 A-weighting in dB (0 dB at 1 kHz).
pub fn a_weight_db(f: f64) -> f64 {
    let f2 = f * f;
    let ra = (12194.0f64.powi(2) * f2 * f2)
        / ((f2 + 20.6f64.powi(2))
            * ((f2 + 107.7f64.powi(2)) * (f2 + 737.9f64.powi(2))).sqrt()
            * (f2 + 12194.0f64.powi(2)));
    20.0 * ra.max(1e-30).log10() + 2.0
}

#[derive(Clone, Copy, PartialEq)]
pub enum Win {
    Bh7,
    Rect,
}

/// Single-segment one-sided power spectrum of the first `nfft` samples.
///
/// # Panics
/// When `x` has fewer than `nfft` samples. The same goes for every analysis here that takes an `nfft`.
pub fn power_spectrum(x: &[f64], nfft: usize, window: Win) -> Vec<f64> {
    assert!(x.len() >= nfft, "need {nfft} samples, got {}", x.len());
    let w = if window == Win::Bh7 {
        bh7(nfft)
    } else {
        vec![1.0; nfft]
    };
    let seg: Vec<f64> = x[..nfft].iter().zip(&w).map(|(a, b)| a * b).collect();
    let wsq: f64 = w.iter().map(|v| v * v).sum();
    let mut p: Vec<f64> = rfft(&seg, nfft)
        .iter()
        .map(|c| {
            let a = c.re.hypot(c.im);
            2.0 * (a * a) / (nfft as f64 * wsq)
        })
        .collect();
    p[0] /= 2.0;
    if nfft % 2 == 0 {
        let l = p.len() - 1;
        p[l] /= 2.0;
    }
    p
}

/// How many segments `welch` really averages over a record of `n` points.
pub fn welch_segments(n: usize, nfft: usize, nseg: usize, overlap: f64) -> usize {
    let step = (nfft as f64 * (1.0 - overlap)) as usize;
    if n >= nfft + step * (nseg - 1) {
        nseg
    } else {
        ((n.saturating_sub(nfft)) / step + 1).max(1)
    }
}

/// Power-averaged spectrum over `nseg` segments (Welch, 50 % overlap, bh7).
pub fn welch(x: &[f64], nfft: usize, nseg: usize) -> Vec<f64> {
    let step = (nfft as f64 * 0.5) as usize;
    let nseg = welch_segments(x.len(), nfft, nseg, 0.5);
    let mut acc = vec![0.0; nfft / 2 + 1];
    for i in 0..nseg {
        for (a, v) in acc
            .iter_mut()
            .zip(power_spectrum(&x[i * step..], nfft, Win::Bh7))
        {
            *a += v;
        }
    }
    acc.iter().map(|v| v / nseg as f64).collect()
}

pub fn freqs(nfft: usize, fs: f64) -> Vec<f64> {
    rfftfreq(nfft, 1.0 / fs)
}

pub fn tone_bin(f: f64, nfft: usize, fs: f64) -> usize {
    (f * nfft as f64 / fs).round_ties_even() as usize
}

pub fn lobe_power(p: &[f64], k: usize, half: usize) -> f64 {
    let hi = p.len().min(k + half + 1);
    // a tone above the Nyquist frequency has no lobe
    p[k.saturating_sub(half).min(hi)..hi].iter().sum()
}

pub fn band_mask(nfft: usize, fs: f64, lo: f64, hi: f64) -> Vec<bool> {
    freqs(nfft, fs)
        .iter()
        .map(|&f| f >= lo && f <= hi)
        .collect()
}

/// Power in the masked band excluding the lobe around bin `k`.
pub fn notch_noise(p: &[f64], k: usize, mask: &[bool], half: usize) -> f64 {
    let mut m = mask.to_vec();
    for v in m
        .iter_mut()
        .take(p.len().min(k + half + 1))
        .skip(k.saturating_sub(half))
    {
        *v = false;
    }
    p.iter().zip(&m).filter(|(_, &b)| b).map(|(v, _)| v).sum()
}

fn aw_lin(nfft: usize, fs: f64) -> Vec<f64> {
    freqs(nfft, fs)
        .iter()
        .map(|&f| 10f64.powf(a_weight_db(f.max(1e-3)) / 10.0))
        .collect()
}

fn mul(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x * y).collect()
}

/// THD, THD+N, SINAD, noise and harmonics for a coherent tone (footprint tests 7, 8, 9).
pub fn tone_metrics(
    x: &[f64],
    fs: f64,
    f0: f64,
    nfft: usize,
    band: (f64, f64),
    nharm: usize,
    thd_wide_hz: Option<f64>,
) -> Value {
    let p = power_spectrum(x, nfft, Win::Bh7);
    let k0 = tone_bin(f0, nfft, fs);
    let fund = lobe_power(&p, k0, LOBE);
    let mask = band_mask(nfft, fs, band.0, band.1);
    let half = ((k0 as i64 - 1).div_euclid(2).min(LOBE as i64)).max(1) as usize;
    let mut claimed = vec![false; p.len()];
    for v in claimed
        .iter_mut()
        .take(p.len().min(k0 + LOBE + 1))
        .skip(k0.saturating_sub(LOBE))
    {
        *v = true;
    }
    let mut harm: Vec<(usize, f64)> = vec![];
    for h in 2..=nharm {
        let fh = f0 * h as f64;
        if fh > band.1 {
            break;
        }
        let kh = tone_bin(fh, nfft, fs);
        let mut s = 0.0;
        let mut sel = vec![false; p.len()];
        for i in kh.saturating_sub(half)..p.len().min(kh + half + 1) {
            if !claimed[i] {
                sel[i] = true;
                s += p[i];
            }
        }
        harm.push((h, s));
        for i in 0..p.len() {
            claimed[i] |= sel[i];
        }
    }
    let hp: f64 = harm.iter().map(|h| h.1).sum();
    let noise_total = notch_noise(&p, k0, &mask, LOBE);
    let aw = aw_lin(nfft, fs);
    let pw = mul(&p, &aw);
    let fund_w = lobe_power(&pw, k0, LOBE);
    let noise_w = notch_noise(&pw, k0, &mask, LOBE);
    let mut top: Option<(usize, f64)> = None;
    for &(h, v) in &harm {
        if top.is_none_or(|t| v > t.1) {
            top = Some((h, v));
        }
    }
    let mut res = Map::new();
    res.insert("fundamental_dbfs".into(), db_value(db(fund) + SINE_REF_DB));
    res.insert(
        "thd_db".into(),
        if harm.is_empty() {
            Value::Null
        } else {
            db_value(db(hp / fund))
        },
    );
    res.insert("thdn_db".into(), db_value(db(noise_total / fund)));
    res.insert("thdn_a_db".into(), db_value(db(noise_w / fund_w)));
    res.insert("sinad_db".into(), db_value(-db(noise_total / fund)));
    res.insert(
        "noise_dbfs".into(),
        if noise_total > hp {
            db_value(db(noise_total - hp) + SINE_REF_DB)
        } else {
            Value::Null
        },
    );
    res.insert(
        "largest_harmonic".into(),
        match top {
            None => Value::Null,
            Some((h, v)) => json!({"order": h, "db": db_value(db(v / fund))}),
        },
    );
    if let Some(wide) = thd_wide_hz {
        let mut wclaimed = vec![false; p.len()];
        for v in wclaimed
            .iter_mut()
            .take(p.len().min(k0 + LOBE + 1))
            .skip(k0.saturating_sub(LOBE))
        {
            *v = true;
        }
        let mut lobes: Vec<(usize, Vec<bool>)> = vec![];
        for h in 2..=nharm {
            if f0 * (h as f64) < wide.min(0.45 * fs) {
                let kh = tone_bin(f0 * h as f64, nfft, fs);
                let mut sel = vec![false; p.len()];
                for i in kh.saturating_sub(half)..p.len().min(kh + half + 1) {
                    sel[i] = !wclaimed[i];
                }
                for i in 0..p.len() {
                    wclaimed[i] |= sel[i];
                }
                lobes.push((kh, sel));
            }
        }
        let (mut wp, mut tot) = (0.0, 0.0);
        for (kh, sel) in &lobes {
            let lp: f64 = p.iter().zip(sel).filter(|(_, &s)| s).map(|(v, _)| v).sum();
            let mut rf = vec![false; p.len()];
            rf[kh.saturating_sub(60)..kh.saturating_sub(30)].fill(true);
            if kh + 30 < p.len().min(kh + 60) {
                rf[(kh + 30)..p.len().min(kh + 60)].fill(true);
            }
            let mut cnt = 0;
            let mut sum = 0.0;
            for i in 0..p.len() {
                if rf[i] && !wclaimed[i] {
                    cnt += 1;
                    sum += p[i];
                }
            }
            let nl = if cnt > 0 {
                sum / cnt as f64 * sel.iter().filter(|&&s| s).count() as f64
            } else {
                0.0
            };
            tot += lp;
            if lp > 10.0 * nl {
                wp += lp - nl;
            }
        }
        res.insert(
            "thd_wide_db".into(),
            if wp > 0.0 {
                db_value(db(wp / fund))
            } else {
                Value::Null
            },
        );
        res.insert(
            "thd_wide_bound_db".into(),
            if tot > 0.0 {
                db_value(db(tot / fund))
            } else {
                Value::Null
            },
        );
        res.insert("thd_wide_hz".into(), json!(wide.min(0.45 * fs)));
    }
    res.insert("thd_percent".into(), db_value(100.0 * (hp / fund).sqrt()));
    res.insert(
        "thdn_percent".into(),
        db_value(100.0 * (noise_total / fund).sqrt()),
    );
    Value::Object(res)
}

/// How far the tone of the -60 dB method may be from its level. Beyond it the converter lost the tone or works at another level,
/// and its noise says nothing about a dynamic range.
const DR_TONE_WITHIN_DB: f64 = 12.0;

/// -60 dB method: tone at -60 dB SACD; DR = 60 + the level of that tone - noise. The tone counts with at most the level it should have.
///
/// Without that tone nothing is measured: a silent output has no noise and would read as an endless dynamic range. Both figures
/// are null then, and `not_measured` says why.
pub fn dynamic_range(x: &[f64], fs: f64, f0: f64, nfft: usize, band: (f64, f64)) -> Value {
    let p = power_spectrum(x, nfft, Win::Bh7);
    let k0 = tone_bin(f0, nfft, fs);
    let mask = band_mask(nfft, fs, band.0, band.1);
    let n_un = notch_noise(&p, k0, &mask, LOBE);
    let n_a = notch_noise(&mul(&p, &aw_lin(nfft, fs)), k0, &mask, LOBE);
    let ref_rms = ref_dbfs() - 3.0103;
    let tone = db(lobe_power(&p, k0, LOBE)) + SINE_REF_DB;
    let want = ref_dbfs() - 60.0;
    // a converter that turns quiet music down turns its noise down with it: what the tone lost is lost range. A tone that came out
    // louder than it should earns nothing.
    let lost = (tone - want).min(0.0);
    let mut res = json!({"dr_db": ref_rms + lost - db(n_un), "dr_a_db": ref_rms + lost - db(n_a), "noise_dbfs": db_value(db(n_un) + SINE_REF_DB), "noise_a_dbfs": db_value(db(n_a) + SINE_REF_DB)});
    if tone.is_nan() || (tone - want).abs() > DR_TONE_WITHIN_DB {
        res["dr_db"] = Value::Null;
        res["dr_a_db"] = Value::Null;
        res["not_measured"] = json!(format!(
            "the tone at -60 dB SACD is not in the output at its level: {tone:.1} dBFS instead of {want:.1} dBFS (quiet passages come out at another level than loud ones, or not at all)"
        ));
    }
    res
}

/// The -60 dB method over several non-overlapping windows of one stretch.
pub fn dynamic_range_windows(
    x: &[f64],
    fs: f64,
    f0: f64,
    nfft: usize,
    max_windows: usize,
    band: (f64, f64),
) -> Value {
    let k = (x.len() / nfft).clamp(1, max_windows);
    let wins: Vec<&[f64]> = if x.len() >= nfft {
        (0..k)
            .map(|i| &x[x.len() - (i + 1) * nfft..x.len() - i * nfft])
            .collect()
    } else {
        vec![x]
    };
    let rs: Vec<Value> = wins
        .iter()
        .map(|w| dynamic_range(w, fs, f0, nfft, band))
        .collect();
    // the headline is the last window; a window that lost the tone makes it no headline
    let lost = rs.iter().find(|r| r["not_measured"].is_string());
    let mut out = lost.unwrap_or(&rs[0]).as_object().unwrap().clone();
    let vals: Vec<f64> = rs
        .iter()
        .rev()
        .filter_map(|r| r["dr_a_db"].as_f64())
        .collect();
    let spread = if vals.len() > 1 {
        Some(
            vals.iter().cloned().fold(f64::MIN, f64::max)
                - vals.iter().cloned().fold(f64::MAX, f64::min),
        )
    } else {
        None
    };
    out.insert("dr_a_windows_db".into(), json!(vals));
    out.insert("dr_spread_db".into(), json!(spread));
    out.insert(
        "dr_spread_flag".into(),
        json!(spread.is_some_and(|s| s > DR_SPREAD_FLAG_DB)),
    );
    Value::Object(out)
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

fn pyfmt_band(lo: f64, hi: f64) -> String {
    // Python's str() of floats or ints as the caller passed them: integers print without ".0"
    let s = |v: f64| {
        if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        }
    };
    format!("{}-{}", s(lo), s(hi))
}

/// Noise in dBFS (rms, re a full-scale sine) over bands, A-weighted 20 Hz..20 kHz, and density.
/// Returns the figures, the frequency axis and the averaged spectrum.
pub fn noise_floor(
    x: &[f64],
    fs: f64,
    nfft: usize,
    nseg: usize,
    bands: &[(f64, f64)],
) -> (Value, Vec<f64>, Vec<f64>) {
    let p = welch(x, nfft, nseg);
    let f = freqs(nfft, fs);
    let mut b = Map::new();
    for &(lo, mut hi) in bands {
        let cut = hi > fs / 2.0;
        if cut {
            hi = fs / 2.0;
        }
        if lo >= hi {
            continue;
        }
        let s: f64 = f
            .iter()
            .zip(&p)
            .filter(|(f, _)| **f >= lo && **f < hi)
            .map(|(_, v)| v)
            .sum();
        // half the rate is a float in Python ("22050.0"), the bands' own ends are integers
        let name = if cut {
            format!("{lo}-{hi:?}")
        } else {
            pyfmt_band(lo, hi)
        };
        b.insert(name, db_value(db(s) + SINE_REF_DB));
    }
    let aw = aw_lin(nfft, fs);
    let pw = mul(&p, &aw);
    let sel = |i: usize| f[i] >= 20.0 && f[i] <= 20000.0;
    let aws: f64 = (0..p.len()).filter(|&i| sel(i)).map(|i| pw[i]).sum();
    let uws: f64 = (0..p.len()).filter(|&i| sel(i)).map(|i| p[i]).sum();
    let df = fs / nfft as f64;
    let m1: Vec<f64> = (0..p.len())
        .filter(|&i| f[i] > 900.0 && f[i] < 1100.0)
        .map(|i| p[i])
        .collect();
    let m2: Vec<f64> = (0..p.len())
        .filter(|&i| f[i] > 19000.0 && f[i] < 21000.0)
        .map(|i| p[i])
        .collect();
    let out = json!({"bands": b, "a_weighted_dbfs": db_value(db(aws) + SINE_REF_DB), "unweighted_dbfs": db_value(db(uws) + SINE_REF_DB),
        "density_1k_dbfs_hz": db_value(db(mean(&m1) / df) + SINE_REF_DB), "density_20k_dbfs_hz": db_value(db(mean(&m2) / df) + SINE_REF_DB),
        "bin_hz": df, "averages": welch_segments(x.len(), nfft, nseg, 0.5)});
    (out, f, p)
}

/// Ultrasonic noise: density at fixed frequencies, band levels and the 1/3-octave peak.
///
/// `density_dbfs_hz` is the mean of the third octave around each frequency. Where the noise climbs steeply, as at 50 kHz in
/// DSD64, that lies above the density at the frequency itself, which is `density_narrow_dbfs_hz` (1 kHz to either side).
pub fn ultrasonic_peak(
    x: &[f64],
    fs: f64,
    nfft: usize,
    nseg: usize,
    f_lo: f64,
    f_hi: Option<f64>,
    bands: &[(f64, f64)],
) -> Value {
    let p = welch(x, nfft, nseg);
    let f = freqs(nfft, fs);
    let df = fs / nfft as f64;
    let hi = f_hi.unwrap_or(0.4 * fs);
    let third = 2f64.powf(1.0 / 6.0);
    let dens_of = |lo: f64, up: f64| -> f64 {
        let m: Vec<f64> = (0..p.len())
            .filter(|&i| f[i] >= lo && f[i] < up)
            .map(|i| p[i])
            .collect();
        db(mean(&m) / df) + SINE_REF_DB
    };
    let (mut dens, mut narrow) = (Map::new(), Map::new());
    for fc in [50e3, 100e3, 200e3] {
        if fc * third < hi {
            dens.insert(
                format!("{}", fc as i64),
                db_value(dens_of(fc / third, fc * third)),
            );
            narrow.insert(
                format!("{}", fc as i64),
                db_value(dens_of(fc - 1000.0, fc + 1000.0)),
            );
        }
    }
    let mut centres = vec![];
    let mut c = f_lo * third;
    while c * third <= hi {
        centres.push(c);
        c *= 2f64.powf(1.0 / 3.0);
    }
    let (mut best, mut bd) = (None, f64::NEG_INFINITY);
    for &c in &centres {
        let d = dens_of(c / third, c * third);
        if d > bd {
            best = Some(c);
            bd = d;
        }
    }
    let edge = best.is_some_and(|b| b * 2f64.powf(1.0 / 3.0) * third > hi);
    let mut integ = Map::new();
    for &(lo, up) in bands {
        if lo < fs / 2.0 {
            let s: f64 = (0..p.len())
                .filter(|&i| f[i] >= lo && f[i] < up.min(fs / 2.0))
                .map(|i| p[i])
                .sum();
            integ.insert(pyfmt_band(lo, up), db_value(db(s) + SINE_REF_DB));
        }
    }
    json!({"peak_hz": best, "peak_density_dbfs_hz": db_value(bd), "peak_at_band_edge": edge, "density_dbfs_hz": dens, "density_narrow_dbfs_hz": narrow, "bin_hz": df,
           "averages": welch_segments(x.len(), nfft, nseg, 0.5), "integrated_dbfs": integ})
}

/// Default bands of `ultrasonic_peak`.
pub const ULTRASONIC_BANDS: [(f64, f64); 3] =
    [(20000.0, 40000.0), (40000.0, 96000.0), (96000.0, 192000.0)];

/// SMPTE IMD: sidebands at f2 +- n*f1 relative to f2.
pub fn imd_smpte(x: &[f64], fs: f64, nfft: usize, f1: f64, f2: f64, orders: usize) -> Value {
    let p = power_spectrum(x, nfft, Win::Bh7);
    let r = lobe_power(&p, tone_bin(f2, nfft, fs), LOBE);
    let (mut sb, mut amp) = (0.0, 0.0);
    for n in 1..=orders {
        for s in [-1.0, 1.0] {
            let lp = lobe_power(&p, tone_bin(f2 + s * n as f64 * f1, nfft, fs), LOBE);
            sb += lp;
            amp += lp.sqrt();
        }
    }
    json!({"imd_db": db_value(db(sb / r)), "imd_percent": 100.0 * (sb / r).sqrt(), "imd_db_amplitude_sum": db_value(db(amp * amp / r))})
}

/// CCIF IMD: difference products up to third order.
pub fn imd_ccif(x: &[f64], fs: f64, nfft: usize, f1: f64, f2: f64) -> Value {
    let p = power_spectrum(x, nfft, Win::Bh7);
    let (p1, p2) = (
        lobe_power(&p, tone_bin(f1, nfft, fs), LOBE),
        lobe_power(&p, tone_bin(f2, nfft, fs), LOBE),
    );
    let r = p1 + p2;
    let prods = [
        f2 - f1,
        2.0 * f1 - f2,
        2.0 * f2 - f1,
        3.0 * f1 - 2.0 * f2,
        3.0 * f2 - 2.0 * f1,
        2.0 * (f2 - f1),
        3.0 * (f2 - f1),
    ];
    let nyq = fs / 2.0;
    let mut lv = 0.0;
    for fp in prods {
        if fp > 20.0 && fp < nyq {
            lv += lobe_power(&p, tone_bin(fp, nfft, fs), LOBE);
        }
    }
    let s = p1.sqrt() + p2.sqrt();
    json!({"imd_db": db_value(db(lv / r)), "imd_percent": 100.0 * (lv / r).sqrt(), "imd_db_iec": db_value(db(lv / (s * s)))})
}

/// Distortion-free range of a multitone: tone level minus the highest in-between residual bin.
pub fn multitone_metrics(
    x: &[f64],
    fs: f64,
    nfft: usize,
    tone_bins: &[usize],
    nseg: usize,
    step: Option<usize>,
    f_max: f64,
) -> Value {
    let step = step.unwrap_or(nfft);
    let mut res = Map::new();
    for (label, n) in [("averaged", nseg), ("avg1", 1)] {
        let mut acc = vec![0.0; nfft / 2 + 1];
        let mut cnt = 0;
        for i in 0..n {
            if (i + 1) * step > x.len() && i > 0 {
                break;
            }
            for (a, v) in acc
                .iter_mut()
                .zip(power_spectrum(&x[i * step..], nfft, Win::Rect))
            {
                *a += v;
            }
            cnt += 1;
        }
        let p: Vec<f64> = acc.iter().map(|v| v / cnt as f64).collect();
        let bins: Vec<usize> = tone_bins
            .iter()
            .cloned()
            .filter(|&b| b < p.len() && b as f64 * fs / nfft as f64 <= f_max)
            .collect();
        let tone_p: Vec<f64> = bins.iter().map(|&b| p[b]).collect();
        let f = freqs(nfft, fs);
        let mut mask = vec![true; p.len()];
        mask[0] = false;
        mask[1] = false;
        for &b in &bins {
            mask[b] = false;
        }
        let resid: Vec<f64> = (0..p.len())
            .filter(|&i| mask[i] && f[i] <= f_max)
            .map(|i| p[i])
            .collect();
        let tmin = tone_p.iter().cloned().fold(f64::MAX, f64::min);
        let rmax = resid.iter().cloned().fold(f64::MIN, f64::max);
        let rmean = mean(&resid);
        res.insert(label.into(), json!({
            "tone_min_dbfs": db_value(db(tmin) + SINE_REF_DB), "tone_mean_dbfs": db_value(db(mean(&tone_p)) + SINE_REF_DB), "residual_max_dbfs": db_value(db(rmax) + SINE_REF_DB), "residual_mean_dbfs": db_value(db(rmean) + SINE_REF_DB),
            "distortion_free_range_db": db_value(db(tmin) - db(rmax)), "per_tone_snr_db": tone_p.iter().map(|&v| db_value(db(v) - db(rmean))).collect::<Vec<_>>()}));
    }
    res.insert("headline".into(), res["averaged"].clone());
    Value::Object(res)
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// A sideband (offset index, power).
type Tone = (i32, f64);

/// Jitter-like sidebands around fs/4 (file-level J-Test arithmetic).
#[allow(clippy::too_many_arguments)] // mirrors the reference signature
pub fn jtest_metrics(
    x: &[f64],
    fs: f64,
    nfft: usize,
    nseg: usize,
    bits: u32,
    fs_nominal: Option<f64>,
    margin_db: f64,
    level_dbfs: f64,
) -> Value {
    let fnom = fs_nominal.unwrap_or(fs);
    let p = welch(x, nfft, nseg);
    let k0 = tone_bin(fnom / 4.0, nfft, fs);
    let carrier = lobe_power(&p, k0, LOBE);
    let nominal = 10f64.powf(level_dbfs / 20.0).powi(2) / 2.0;
    let lsb = 2f64.powi(1 - bits as i32);
    let spacing = fnom / 192.0;
    let (mut side, mut even, mut expect): (Vec<Tone>, Vec<Tone>, Vec<Tone>) =
        (vec![], vec![], vec![]);
    let mut noise = vec![];
    for n in 1..=40i32 {
        for s in [-1i32, 1] {
            let k = tone_bin(fnom / 4.0 + s as f64 * n as f64 * spacing, nfft, fs);
            if k > 0 && k < p.len() {
                if n % 2 == 1 {
                    side.push((s * n, lobe_power(&p, k, LOBE)));
                    let m = (48 + s * n) as f64;
                    expect.push((
                        s * n,
                        ((4.0 / PI) * lsb / m).powi(2) / 2.0 * (carrier / nominal),
                    ));
                } else {
                    even.push((s * n, lobe_power(&p, k, LOBE)));
                    noise.push(lobe_power(&p, k, LOBE));
                }
            }
        }
    }
    let floor = if noise.is_empty() {
        0.0
    } else {
        median(&noise)
    };
    let gain = 10f64.powf(margin_db / 10.0);
    let get = |v: &Vec<(i32, f64)>, o: i32| v.iter().find(|e| e.0 == o).map(|e| e.1);
    let local_noise = |o: i32| -> f64 {
        let nb: Vec<f64> = [o - 1, o + 1]
            .iter()
            .filter(|&&q| q != 0)
            .filter_map(|&q| get(&even, q))
            .collect();
        if nb.is_empty() {
            floor
        } else {
            mean(&nb)
        }
    };
    let found: Vec<(i32, f64)> = side
        .iter()
        .cloned()
        .filter(|&(o, v)| v > local_noise(o) * gain && v > get(&expect, o).unwrap() * gain)
        .collect();
    let count = side.iter().filter(|e| db(e.1) > -130.0).count();
    let mut res = json!({"carrier_dbfs": db_value(db(carrier) + SINE_REF_DB), "noise_floor_db": db_value(db(floor / carrier)), "bin_hz": fs / nfft as f64,
        "sidebands_detected": found.len(), "sidebands_above_minus130": count, "note": "file-level jitter test (arithmetic only)"});
    if found.is_empty() {
        res["largest_sideband_db"] = Value::Null;
        res["largest_sideband_order"] = Value::Null;
    } else {
        let mut top = found[0];
        for e in &found {
            if e.1 > top.1 {
                top = *e;
            }
        }
        res["largest_sideband_db"] = db_value(db(top.1 / carrier));
        res["largest_sideband_order"] = json!(top.0);
    }
    res
}

/// RMS level of a coherent tone in dBFS.
pub fn tone_level_db(x: &[f64], fs: f64, f0: f64, nfft: usize) -> f64 {
    db(lobe_power(
        &power_spectrum(x, nfft, Win::Bh7),
        tone_bin(f0, nfft, fs),
        LOBE,
    )) + SINE_REF_DB
}

/// Level error per step: measured tone level minus its nominal level.
pub fn linearity(
    x: &[f64],
    marks: &[(f64, usize, usize)],
    fs: f64,
    f0: f64,
    nfft: usize,
    lead: f64,
) -> Value {
    let out: Vec<Value> = marks
        .iter()
        .map(|&(lv, a, b)| {
            let seg = &x[a + (lead * fs) as usize..b];
            let n = nfft.min(1usize << (seg.len() as f64).log2().floor() as u32);
            let meas = db(lobe_power(
                &power_spectrum(seg, n, Win::Bh7),
                tone_bin(f0, n, fs),
                LOBE,
            )) + SINE_REF_DB;
            json!({"level_dbfs": lv, "measured_dbfs": db_value(meas), "error_db": db_value(meas - lv)})
        })
        .collect();
    Value::Array(out)
}

pub fn crosstalk(driven: &[f64], silent: &[f64], fs: f64, f0: f64, nfft: usize) -> f64 {
    let (pd, ps) = (
        power_spectrum(driven, nfft, Win::Bh7),
        power_spectrum(silent, nfft, Win::Bh7),
    );
    let k = tone_bin(f0, nfft, fs);
    db(lobe_power(&ps, k, LOBE) / lobe_power(&pd, k, LOBE))
}

/// Gain difference (dB, b - a) and phase difference (degrees, b - a) at `f0`.
pub fn channel_match(a: &[f64], b: &[f64], fs: f64, f0: f64, nfft: usize) -> Value {
    let w = bh7(nfft);
    let tr = |x: &[f64]| {
        rfft(
            &x[..nfft]
                .iter()
                .zip(&w)
                .map(|(a, b)| a * b)
                .collect::<Vec<_>>(),
            nfft,
        )
    };
    let (fa, fb) = (tr(a), tr(b));
    let k = tone_bin(f0, nfft, fs);
    let (sa, sb) = (fa[k], fb[k]);
    json!({"gain_diff_db": 20.0 * (sb.norm() / sa.norm()).log10(), "phase_diff_deg": (sb / sa).arg().to_degrees()})
}

pub fn dc_offset(x: &[f64]) -> Value {
    let m = mean(x);
    json!({"dc": m, "dc_dbfs": db_value(amp_to_db(m.abs()))})
}

/// Where the largest magnitude is; 0 for an empty slice.
pub(crate) fn argmax_abs(x: &[f64]) -> usize {
    let mut best = 0;
    for (i, v) in x.iter().enumerate() {
        if v.abs() > x[best].abs() {
            best = i;
        }
    }
    best
}

/// "normal" if the output pulse has the same sign as the input pulse, else "inverted".
pub fn polarity(out_pulse: &[f64], in_pulse: &[f64]) -> &'static str {
    let (i, j) = (argmax_abs(in_pulse), argmax_abs(out_pulse));
    if in_pulse[i].signum() == out_pulse[j].signum() {
        "normal"
    } else {
        "inverted"
    }
}

pub fn gain_error_db(x: &[f64], fs: f64, expected_dbfs: f64, trim_s: f64) -> f64 {
    let (a, b) = (
        (trim_s * fs) as usize,
        x.len().saturating_sub((0.1 * fs) as usize),
    );
    if a >= b {
        return f64::NAN; // numpy: the mean of an empty slice
    }
    let seg = &x[a..b];
    let rms = (seg.iter().map(|v| v * v).sum::<f64>() / seg.len() as f64).sqrt();
    20.0 * rms.log10() - (expected_dbfs - 3.0103)
}

/// Ringing before/after the peak, peak position and filter type of an impulse response.
pub fn impulse_metrics(h: &[f64], fs: f64, floor_db: f64) -> Value {
    let ip = argmax_abs(h);
    let k = 8.max(h.len() / 8);
    let edge: Vec<f64> = h[..k].iter().chain(&h[h.len() - k..]).cloned().collect();
    let noise = (edge.iter().map(|v| v * v).sum::<f64>() / edge.len() as f64).sqrt();
    let floor_db = floor_db.max(20.0 * ((4.0 * noise).max(1e-300) / h[ip].abs()).log10());
    let above: Vec<usize> = (0..h.len())
        .filter(|&i| 20.0 * ((h[i].abs() / h[ip].abs()).max(1e-300)).log10() > floor_db)
        .collect();
    let (pre, post) = if above.is_empty() {
        (0, 0)
    } else {
        (ip - above[0], above[above.len() - 1] - ip)
    };
    let e: Vec<f64> = h.iter().map(|v| v * v).collect();
    let etot: f64 = e.iter().sum();
    let m = ip.min(h.len() - 1 - ip);
    let pair: f64 = (0..m).map(|j| h[ip - 1 - j] * h[ip + 1 + j]).sum();
    let sym = ((2.0 * pair).abs() / (etot - e[ip]).max(1e-300)).min(1.0);
    let kind = if sym > 0.9 {
        "linear phase"
    } else if pre as f64 <= 0.1 * post.max(1) as f64 {
        "minimum phase"
    } else {
        "intermediate"
    };
    json!({"peak_index": ip, "pre_ringing_samples": pre, "post_ringing_samples": post, "pre_ringing_ms": 1000.0 * pre as f64 / fs,
           "post_ringing_ms": 1000.0 * post as f64 / fs, "pre_energy_fraction": e[..ip].iter().sum::<f64>() / etot, "symmetry": sym,
           "floor_used_db": floor_db, "filter_type": kind})
}

/// Overshoot (percent of final value) and 1 percent settling time of a step response.
pub fn step_metrics(s: &[f64], fs: f64) -> Value {
    let n = s.len();
    let tail_mean = |v: &[f64]| mean(&v[(0.9 * n as f64) as usize..]);
    let s: Vec<f64> = if tail_mean(s) < 0.0 {
        s.iter().map(|v| -v).collect()
    } else {
        s.to_vec()
    };
    let fin = tail_mean(&s);
    let over = if fin != 0.0 {
        100.0 * (s.iter().cloned().fold(f64::MIN, f64::max) - fin) / fin.abs()
    } else {
        f64::NAN
    };
    let last = (0..n)
        .rev()
        .find(|&i| (s[i] - fin).abs() > 0.01 * fin.abs());
    let start = if fin != 0.0 {
        s.iter()
            .position(|v| v.abs() > 0.01 * fin.abs())
            .unwrap_or(0)
    } else {
        0
    };
    let settle = last.map_or(0.0, |l| (l as f64 - start as f64) / fs * 1000.0);
    json!({"overshoot_percent": db_value(over), "settle_1pct_ms": settle, "final": fin})
}

/// Magnitude (dB) and unwrapped phase of an impulse response, frequency axis in Hz.
pub fn response_from_impulse(h: &[f64], fs: f64, nfft: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = nfft.max(h.len());
    let hh = rfft(h, n);
    let mag = hh
        .iter()
        .map(|c| 20.0 * c.re.hypot(c.im).max(1e-300).log10())
        .collect();
    let ph: Vec<f64> = hh.iter().map(|c| c.im.atan2(c.re)).collect();
    (rfftfreq(n, 1.0 / fs), mag, unwrap(&ph))
}

/// Group delay in microseconds, constant latency (the peak position) removed.
pub fn group_delay_us(h: &[f64], fs: f64, nfft: usize) -> (Vec<f64>, Vec<f64>) {
    let n = nfft.max(h.len());
    let ip = argmax_abs(h);
    let hk: Vec<f64> = h.iter().enumerate().map(|(k, v)| v * k as f64).collect();
    let (hh, hkk) = (rfft(h, n), rfft(&hk, n));
    let gd = hh
        .iter()
        .zip(&hkk)
        .map(|(a, b)| (dsd_signal::iir::cdiv(*b, *a)).re / fs)
        .map(|g| (g - ip as f64 / fs) * 1e6)
        .collect();
    (rfftfreq(n, 1.0 / fs), gd)
}

/// `numpy.interp(x, f, y)` for ascending `f`.
pub fn interp(x: f64, f: &[f64], y: &[f64]) -> f64 {
    if x <= f[0] {
        return y[0];
    }
    if x >= f[f.len() - 1] {
        return y[y.len() - 1];
    }
    let j = f.partition_point(|&v| v <= x) - 1;
    if f[j] == x {
        return y[j];
    }
    let slope = (y[j + 1] - y[j]) / (f[j + 1] - f[j]);
    slope * (x - f[j]) + y[j]
}

/// Ripple, -0.1/-1/-3 dB frequencies and level at key frequencies relative to 1 kHz.
pub fn response_metrics(f: &[f64], mag_db: &[f64], ref_f: f64, passband: (f64, f64)) -> Value {
    let r = interp(ref_f, f, mag_db);
    let rel: Vec<f64> = mag_db.iter().map(|v| v - r).collect();
    let idx: Vec<usize> = (0..f.len())
        .filter(|&i| f[i] >= passband.0 && f[i] <= passband.1)
        .collect();
    let mx = idx.iter().map(|&i| rel[i]).fold(f64::MIN, f64::max);
    let mn = idx.iter().map(|&i| rel[i]).fold(f64::MAX, f64::min);
    let mut out = Map::new();
    out.insert("ripple_pp_db".into(), json!(mx - mn));
    for (th, name) in [
        (0.1, "minus_0p1_db_hz"),
        (1.0, "minus_1p0_db_hz"),
        (3.0, "minus_3p0_db_hz"),
    ] {
        let hit = (0..f.len()).find(|&i| f[i] > passband.0 && rel[i] < -th);
        out.insert(name.into(), hit.map_or(Value::Null, |i| json!(f[i])));
    }
    let mut at = Map::new();
    for h in [20.0, 1000.0, 10000.0, 15000.0, 20000.0] {
        at.insert(format!("{h}"), json!(interp(h, f, &rel)));
    }
    out.insert("at_hz".into(), Value::Object(at));
    Value::Object(out)
}

/// Highest non-harmonic line of the spectrum below Nyquist relative to the tone (dB) and its frequency.
///
/// One line of the spectrum is read, against the whole tone: a steady tone, which the window spreads over several lines, reads
/// 4.20 dB below its level. `alias_tones` and `image_rejection` in the results do not use this and have the full level.
pub fn alias_images(x: &[f64], fs: f64, f0: f64, nfft: usize) -> Value {
    let p = power_spectrum(x, nfft, Win::Bh7);
    let k0 = tone_bin(f0, nfft, fs);
    let r = lobe_power(&p, k0, LOBE);
    let mut skip = vec![false; p.len()];
    for h in 1..=((fs / 2.0 / f0) as usize) {
        let kk = tone_bin(h as f64 * f0, nfft, fs);
        for v in skip
            .iter_mut()
            .take(p.len().min(kk + LOBE + 1))
            .skip(kk.saturating_sub(LOBE))
        {
            *v = true;
        }
    }
    for v in skip.iter_mut().take(5) {
        *v = true;
    }
    let q: Vec<f64> = p
        .iter()
        .zip(&skip)
        .map(|(v, &s)| if s { 0.0 } else { *v })
        .collect();
    let i = argmax_first(&q);
    json!({"image_db": db_value(db(q[i] / r)), "image_hz": freqs(nfft, fs)[i]})
}

fn argmax_first(q: &[f64]) -> usize {
    let mut best = 0;
    for (i, v) in q.iter().enumerate() {
        if *v > q[best] {
            best = i;
        }
    }
    best
}

/// Largest unwanted component in the audio band and above it, and the count of peaks above `floor_db`.
pub fn spur_report(x: &[f64], fs: f64, f0: f64, nfft: usize, floor_db: f64) -> Value {
    let p = power_spectrum(x, nfft, Win::Bh7);
    let k0 = tone_bin(f0, nfft, fs);
    let r = lobe_power(&p, k0, LOBE);
    let f = freqs(nfft, fs);
    let mut q = p.clone();
    for v in q
        .iter_mut()
        .take(p.len().min(k0 + LOBE + 1))
        .skip(k0.saturating_sub(LOBE))
    {
        *v = 0.0;
    }
    for (i, v) in q.iter_mut().enumerate() {
        if f[i] < 20.0 {
            *v = 0.0;
        }
    }
    let top = |m: &dyn Fn(f64) -> bool| -> (f64, f64, usize) {
        let qq: Vec<f64> = (0..q.len())
            .map(|i| if m(f[i]) { q[i] } else { 0.0 })
            .collect();
        let i = argmax_first(&qq);
        (db(lobe_power(&qq, i, LOBE) / r), f[i], i)
    };
    let rel: Vec<f64> = q.iter().map(|v| db(v / r)).collect();
    let npk = dsd_signal::peaks::find_peaks_height(&rel, floor_db).len();
    let (adb, ahz, i) = top(&|f| f <= 20000.0);
    let lo = 1.max(i.saturating_sub(LINE_NEIGHBOURHOOD));
    let hi = q.len().min(i + LINE_NEIGHBOURHOOD + 1);
    let mut around: Vec<f64> = q[lo..lo.max(i.saturating_sub(LOBE))].to_vec();
    around.extend_from_slice(&q[(i + LOBE + 1).min(q.len())..hi]);
    around.retain(|&v| v > 0.0);
    let over = if !around.is_empty() && q[i] > 0.0 {
        db(q[i] / median(&around))
    } else {
        0.0
    };
    let (bdb, bhz, _) = top(&|f| f > 20000.0);
    json!({"audio_band": {"db": db_value(adb), "hz": ahz, "line": over >= LINE_OVER_MEDIAN_DB, "over_median_db": over},
           "above_audio": {"db": db_value(bdb), "hz": bhz}, "count_above": npk})
}

/// Sliding-window density of +1 bits (fraction).
pub fn bit_density(bits: &[i8], window: usize) -> Vec<f64> {
    let mut c = vec![0i64; bits.len() + 1];
    for (i, &b) in bits.iter().enumerate() {
        c[i + 1] = c[i] + (b > 0) as i64;
    }
    (window..c.len())
        .map(|i| (c[i] - c[i - window]) as f64 / window as f64)
        .collect()
}

pub fn longest_run(bits: &[i8]) -> usize {
    let (mut best, mut run, mut last) = (0, 0usize, None);
    for &b in bits {
        let v = b > 0;
        if Some(v) == last {
            run += 1;
        } else {
            run = 1;
            last = Some(v);
        }
        best = best.max(run);
    }
    best
}

/// The density and run figures of `stability_report`, taken from a record fed in pieces. Memory:
/// the last `window - 1` bits, a few counters and one row of three numbers per `row` window positions.
pub struct StabilityScan {
    w: usize,
    n: usize,
    ones: usize,
    max_c: Option<i64>,
    min_c: Option<i64>,
    tail: Vec<u8>,
    last: Option<bool>,
    run: usize,
    longest: usize,
    windows: usize,
    row: usize,
    /// per row: largest count, smallest count, sum of counts
    rows: Vec<[i64; 3]>,
}

impl StabilityScan {
    pub fn new(window: usize) -> Self {
        StabilityScan {
            w: window,
            n: 0,
            ones: 0,
            max_c: None,
            min_c: None,
            tail: vec![],
            last: None,
            run: 0,
            longest: 0,
            windows: 0,
            row: 0,
            rows: vec![],
        }
    }

    /// Also keep the largest, smallest and mean density of every `row` window positions (the per-second plot).
    pub fn with_rows(window: usize, row: usize) -> Self {
        let mut s = Self::new(window);
        s.row = row;
        s
    }

    pub fn feed(&mut self, bits: &[i8]) {
        if bits.is_empty() {
            return;
        }
        self.n += bits.len();
        for &b in bits {
            let v = b > 0;
            self.ones += v as usize;
            if Some(v) == self.last {
                self.run += 1;
            } else {
                self.run = 1;
                self.last = Some(v);
            }
            if self.run > self.longest {
                self.longest = self.run;
            }
        }
        let w = self.w;
        let mut ext: Vec<u8> = Vec::with_capacity(self.tail.len() + bits.len());
        ext.extend_from_slice(&self.tail);
        ext.extend(bits.iter().map(|&b| (b > 0) as u8));
        if ext.len() >= w {
            let mut sum: i64 = ext[..w].iter().map(|&v| v as i64).sum();
            let (mut hi, mut lo) = (sum, sum);
            let count = ext.len() - w + 1;
            let (mut r, mut pos) = (
                self.windows.checked_div(self.row).unwrap_or(0),
                self.windows.checked_rem(self.row).unwrap_or(0),
            );
            for i in 0..count {
                if i > 0 {
                    sum += ext[i + w - 1] as i64 - ext[i - 1] as i64;
                    if sum > hi {
                        hi = sum;
                    } else if sum < lo {
                        lo = sum;
                    }
                }
                if self.row > 0 {
                    if r == self.rows.len() {
                        self.rows.push([sum, sum, 0]);
                    }
                    let e = &mut self.rows[r];
                    e[0] = e[0].max(sum);
                    e[1] = e[1].min(sum);
                    e[2] += sum;
                    pos += 1;
                    if pos == self.row {
                        pos = 0;
                        r += 1;
                    }
                }
            }
            self.max_c = Some(self.max_c.map_or(hi, |m| m.max(hi)));
            self.min_c = Some(self.min_c.map_or(lo, |m| m.min(lo)));
            self.windows += count;
        }
        let keep = w.saturating_sub(1).min(ext.len());
        self.tail = ext[ext.len() - keep..].to_vec();
    }

    pub fn report(&self) -> Result<Value, crate::Error> {
        let (Some(mx), Some(mn)) = (self.max_c, self.min_c) else {
            return Err(crate::Error::Invalid(
                "the record is shorter than the density window".into(),
            ));
        };
        let (hi, lo) = (mx as f64 / self.w as f64, mn as f64 / self.w as f64);
        Ok(
            json!({"max_density": hi, "min_density": lo, "max_modulation_pct": 100.0 * (2.0 * hi - 1.0), "min_modulation_pct": 100.0 * (2.0 * lo - 1.0),
                  "saturated": hi >= 1.0 || lo <= 0.0, "longest_run": self.longest, "mean_density": self.ones as f64 / self.n as f64}),
        )
    }

    /// Largest, smallest and mean modulation (percent) of each complete row: three vectors.
    pub fn rows(&self) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let done = self.windows.checked_div(self.row).unwrap_or(0);
        let w = self.w as f64;
        let m = |c: f64| 100.0 * (2.0 * c - 1.0);
        let r = &self.rows[..done.min(self.rows.len())];
        (
            r.iter().map(|e| m(e[0] as f64 / w)).collect(),
            r.iter().map(|e| m(e[1] as f64 / w)).collect(),
            r.iter()
                .map(|e| m(e[2] as f64 / w / self.row as f64))
                .collect(),
        )
    }
}

//! The floor of the reference chain (port of `floor.py`): what the measurement itself cannot see
//! below. The reference modulator's DSD goes to a temporary file and is decoded from there, and the
//! decoder-alone test signals (ideal sines at the DSD rate) are generated a piece at a time, so
//! memory does not grow with the DSD rate.

use crate::analyse as an;
use crate::control::Control;
use crate::decode::{decode_stream_f64_with, StopBand};
use crate::device::{DsdOut, Work};
use crate::dsd::{DsdFile, Kind};
use crate::encodefile::encode_to_file_by;
use crate::error::Result;
use crate::levels::{db_to_amp, peak_dbfs, ref_dbfs};
use crate::modulator::{EncodeInfo, Modulator};
use crate::signals as sg;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Mutex;

pub const REF_FS: u32 = 352800;
pub const NFFT: usize = 1 << 18;
pub const TARGET_DB: f64 = -140.0;
pub const MARGIN_DB: f64 = 6.0;
/// Default number of input-scaled realisations for [`design_floor`].
///
/// The modulator's peak-level loop is chaotic: last-bit differences in input or NTF coefficients
/// shift a single run by roughly ±1 dB in THD (and ±0.3..±0.7 dB in THD+N). Reporting the median
/// and min-max range over 8 realisations exposes that variation instead of hiding it behind one run.
pub const DESIGN_FLOOR_RUNS: usize = 8;

/// The reference chain: what writes the DSD, and what reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Reference {
    pub modulator: Modulator,
    /// That of the decoder.
    pub stop_band: StopBand,
}

/// Median of a non-empty slice (sorts the slice in place).
pub fn median(vals: &mut [f64]) -> f64 {
    vals.sort_by(|a, b| a.total_cmp(b));
    let n = vals.len();
    if n % 2 == 1 {
        vals[n / 2]
    } else {
        0.5 * (vals[n / 2 - 1] + vals[n / 2])
    }
}

/// Format a [`design_floor`] JSON summary, e.g.
/// `THD -137.9 dB (range -138.1..-137.8, 8 runs); THD+N -128.8 dB (range -128.9..-128.7, 8 runs)`.
pub fn format_design_floor(v: &Value) -> String {
    let runs = v["runs"].as_u64().unwrap_or(1);
    let r = &v["ranges"];
    let fmt = |label: &str, key: &str| {
        let med = v[key].as_f64().unwrap_or(f64::NAN);
        let lo = r[key][0].as_f64().unwrap_or(med);
        let hi = r[key][1].as_f64().unwrap_or(med);
        format!("{label} {med:.1} dB (range {lo:.1}..{hi:.1}, {runs} runs)")
    };
    format!("{}; {}", fmt("THD", "thd_db"), fmt("THD+N", "thdn_db"))
}

/// Python's `round(x, nd)` (correctly rounded decimal).
pub fn pyround(x: f64, nd: usize) -> f64 {
    format!("{x:.nd$}").parse().unwrap()
}

/// `y[a:b]` with Python's rules for negative and out-of-range indices.
pub fn slice(y: &[f64], a: isize, b: isize) -> &[f64] {
    let n = y.len() as isize;
    let f = |i: isize| if i < 0 { (n + i).max(0) } else { i.min(n) } as usize;
    let (a, b) = (f(a), f(b));
    if a >= b {
        &y[0..0]
    } else {
        &y[a..b]
    }
}

fn tone_row(y: &[f64], f0: f64) -> Map<String, Value> {
    let m = an::tone_metrics(
        slice(y, -(NFFT as isize) - 3000, -3000),
        REF_FS as f64,
        f0,
        NFFT,
        (20.0, 20000.0),
        9,
        None,
    );
    let mut o = Map::new();
    for k in ["thdn_db", "thd_db", "thdn_a_db", "sinad_db"] {
        o.insert(k.into(), json!(pyround(m[k].as_f64().unwrap(), 2)));
    }
    o
}

/// PCM through the reference modulator (a design of the ladder, or the one named) and the reference
/// decoder: `x` at `fs` to PCM at `out_rate`.
#[allow(clippy::too_many_arguments)]
pub fn encode_decode(
    x: &[f64],
    fs: u32,
    dsd_rate: u32,
    design: Option<(usize, f64)>,
    out_rate: u32,
    passband: f64,
    ctl: &dyn Control,
) -> Result<(Vec<f64>, EncodeInfo)> {
    encode_decode_h(x, fs, dsd_rate, design, 1.0, out_rate, passband, ctl)
}

/// [`encode_decode`] with the modulator's input scaled by `headroom`.
#[allow(clippy::too_many_arguments)]
pub fn encode_decode_h(
    x: &[f64],
    fs: u32,
    dsd_rate: u32,
    design: Option<(usize, f64)>,
    headroom: f64,
    out_rate: u32,
    passband: f64,
    ctl: &dyn Control,
) -> Result<(Vec<f64>, EncodeInfo)> {
    let reference = Reference::default();
    encode_decode_with(
        x, fs, dsd_rate, design, headroom, out_rate, passband, reference, ctl,
    )
}

/// [`encode_decode_h`] with this chain.
#[allow(clippy::too_many_arguments)]
pub fn encode_decode_with(
    x: &[f64],
    fs: u32,
    dsd_rate: u32,
    design: Option<(usize, f64)>,
    headroom: f64,
    out_rate: u32,
    passband: f64,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<(Vec<f64>, EncodeInfo)> {
    let mut work = Work::new(None)?;
    let path = work.path("floor.dsf");
    let n = x.len();
    let src = || -> Box<dyn Iterator<Item = Vec<f64>> + '_> {
        Box::new(x.chunks(1 << 16).map(|c| c.to_vec()))
    };
    let info = encode_to_file_by(
        reference.modulator,
        &src,
        n,
        fs,
        dsd_rate,
        design,
        headroom,
        Kind::Dsf,
        &path,
        ctl,
    )?;
    let out = DsdOut::from_one(DsdFile::open(&path)?).with_stop_band(reference.stop_band);
    let y = out.decode(0, out_rate, passband, ctl)?;
    drop(out);
    Ok((y, info))
}

/// `n` samples at `fs` of `sum of terms`, generated in pieces: `f(k)` is sample k.
fn gen_pieces<'a>(n: usize, f: impl Fn(usize) -> f64 + 'a) -> impl Iterator<Item = Vec<f64>> + 'a {
    let step = 1 << 20;
    (0..n)
        .step_by(step)
        .map(move |s| (s..(s + step).min(n)).map(&f).collect())
}

/// Decode an ideal signal at the DSD rate (no modulator).
fn decode_ideal(
    n: usize,
    dsd_rate: u32,
    out_rate: u32,
    stop_band: StopBand,
    f: impl Fn(usize) -> f64,
) -> Result<Vec<f64>> {
    let pieces = gen_pieces(n, f);
    let y = decode_stream_f64_with(pieces, n, dsd_rate, out_rate, 20000.0, stop_band)?;
    Ok(y.flatten().collect())
}

fn ideal_sine(f0: f64, level: f64, dsd_rate: u32) -> impl Fn(usize) -> f64 {
    let a = db_to_amp(level);
    let c = 2.0 * PI * f0;
    let fs = dsd_rate as f64;
    move |k| a * (c * (k as f64 / fs)).sin()
}

/// `run(n, gen)` gets `n` samples of the generator `gen(k)` at the chain's input rate.
type RunGen<'a> = &'a dyn Fn(usize, &dyn Fn(usize) -> f64) -> Result<Vec<f64>>;

fn imd_floors(run: RunGen, in_rate: u32, secs: f64) -> Result<Map<String, Value>> {
    let f_imd = [60.0, 7000.0, 19000.0, 20000.0];
    let n_in = (secs * in_rate as f64) as usize;
    let fsr = in_rate as f64;
    let cf = |f: f64| sg::coherent_freq(f, REF_FS as f64, NFFT);
    let (f1, f2, g1, g2) = (cf(f_imd[0]), cf(f_imd[1]), cf(f_imd[2]), cf(f_imd[3]));
    let amp = db_to_amp(ref_dbfs());
    let ys = run(n_in, &|k| {
        let t = k as f64 / fsr;
        (4.0 * (2.0 * PI * f1 * t).sin() + (2.0 * PI * f2 * t).sin()) / 5.0 * amp
    })?;
    let ys = slice(&ys, -(NFFT as isize) - 3000, -3000);
    let yc = run(n_in, &|k| {
        let t = k as f64 / fsr;
        ((2.0 * PI * g1 * t).sin() + (2.0 * PI * g2 * t).sin()) / 2.0 * amp
    })?;
    let yc = slice(&yc, -(NFFT as isize) - 3000, -3000);
    let mut o = Map::new();
    o.insert(
        "imd_smpte_db".into(),
        json!(pyround(
            an::imd_smpte(ys, REF_FS as f64, NFFT, f1, f2, 4)["imd_db"]
                .as_f64()
                .unwrap(),
            2
        )),
    );
    o.insert(
        "imd_ccif_db".into(),
        json!(pyround(
            an::imd_ccif(yc, REF_FS as f64, NFFT, g1, g2)["imd_db"]
                .as_f64()
                .unwrap(),
            2
        )),
    );
    Ok(o)
}

fn multitone_floor(
    run44: &dyn Fn(&[f64]) -> Result<Vec<f64>>,
    in_rate: u32,
    periods: usize,
) -> Result<f64> {
    let (x1, _, bins) = sg::multitone_standard(ref_dbfs(), None, Some(in_rate as f64));
    let mut x = vec![0.0; in_rate as usize];
    for _ in 0..periods + 2 {
        x.extend_from_slice(&x1);
    }
    let y = run44(&x)?;
    let n = 1usize << 17;
    let r = an::multitone_metrics(&y[n + 44100..], 44100.0, n, &bins, periods, None, 20000.0);
    Ok(pyround(
        r["averaged"]["distortion_free_range_db"].as_f64().unwrap(),
        1,
    ))
}

/// 32-bit-level dithered silence of `secs` seconds (the noise test's input): numpy `default_rng(7)`.
pub fn silence_dither(in_rate: u32, secs: f64) -> Vec<f64> {
    let n = (secs * in_rate as f64) as usize;
    let mut rng = crate::rng::Pcg64::seed(7);
    let a: Vec<f64> = (0..n).map(|_| rng.random()).collect();
    let b: Vec<f64> = (0..n).map(|_| rng.random()).collect();
    a.iter()
        .zip(&b)
        .map(|(x, y)| (x - y) * 2f64.powi(-31))
        .collect()
}

/// The floors by DSD rate, input rate and chain.
type Cache = std::sync::OnceLock<Mutex<HashMap<(u32, u32, Reference), Value>>>;

fn cache() -> &'static Mutex<HashMap<(u32, u32, Reference), Value>> {
    static C: Cache = Cache::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The floor of the reference chain with one modulator design at the peak level, as the median
/// and min-max range over [`DESIGN_FLOOR_RUNS`] (8) input-scaled realisations.
///
/// A single design-floor figure carries about ±1 dB of modulator variation (sensitivity of the
/// chaotic loop to last-bit NTF coefficient rounding and input scaling). Use [`design_floor_n`] to
/// vary the number of realisations (e.g. 4 for a quick CI check).
pub fn design_floor(
    dsd_rate: u32,
    order: usize,
    hinf: f64,
    in_rate: u32,
    ctl: &dyn Control,
) -> Result<Value> {
    design_floor_n(dsd_rate, order, hinf, in_rate, DESIGN_FLOOR_RUNS, ctl)
}

/// [`design_floor`] over `runs` realisations (input scaled by `1 + k * 1e-12` for `k = 0..runs`).
/// Runs sequentially to keep peak RSS flat.
pub fn design_floor_n(
    dsd_rate: u32,
    order: usize,
    hinf: f64,
    in_rate: u32,
    runs: usize,
    ctl: &dyn Control,
) -> Result<Value> {
    design_floor_with(
        dsd_rate,
        order,
        hinf,
        in_rate,
        runs,
        Reference::default(),
        ctl,
    )
}

/// [`design_floor_n`] with this chain.
///
/// A run that overloads is left out where others do not: the stability guard gives up such a run and takes the next design, so no
/// figure is ever read from one. Up to `runs` more are tried in its place, and `stable` is false then.
pub fn design_floor_with(
    dsd_rate: u32,
    order: usize,
    hinf: f64,
    in_rate: u32,
    runs: usize,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<Value> {
    let runs = runs.max(1);
    let mut thdns = Vec::with_capacity(runs);
    let mut thds = Vec::with_capacity(runs);
    let mut sinads = Vec::with_capacity(runs);
    let mut lobes = Vec::with_capacity(runs);
    let (rows, stable) = stable_runs(runs, |k| {
        let headroom = 1.0 + k as f64 * 1e-12;
        design_floor_one(dsd_rate, order, hinf, in_rate, headroom, reference, ctl)
    })?;
    let runs = rows.len();
    for g in rows {
        thdns.push(g["thdn_db"].as_f64().unwrap());
        thds.push(g["thd_db"].as_f64().unwrap());
        sinads.push(g["sinad_db"].as_f64().unwrap());
        lobes.push(g["lobe_noise_db"].as_f64().unwrap());
    }
    let stats = |v: &mut [f64], nd: usize| {
        let med = pyround(median(v), nd);
        (med, [v[0], v[v.len() - 1]])
    };
    let (thdn_db, thdn_r) = stats(&mut thdns, 2);
    let (thd_db, thd_r) = stats(&mut thds, 2);
    let (sinad_db, sinad_r) = stats(&mut sinads, 2);
    let (lobe_noise_db, lobe_r) = stats(&mut lobes, 1);
    let mut out = json!({
        "order": order,
        "hinf": hinf,
        "ntf": reference.modulator.text(order, hinf),
        "stable": stable,
        "level_dbfs": peak_dbfs(),
        "runs": runs,
        "thdn_db": thdn_db,
        "thd_db": thd_db,
        "sinad_db": sinad_db,
        "lobe_noise_db": lobe_noise_db,
        "ranges": {
            "thdn_db": thdn_r,
            "thd_db": thd_r,
            "sinad_db": sinad_r,
            "lobe_noise_db": lobe_r,
        }
    });
    let text = format_design_floor(&out);
    out.as_object_mut()
        .unwrap()
        .insert("text".into(), json!(text));
    Ok(out)
}

/// [`design_floor`] with the modulator's input scaled by `headroom` (another realisation of the chaotic loop).
pub fn design_floor_h(
    dsd_rate: u32,
    order: usize,
    hinf: f64,
    in_rate: u32,
    headroom: f64,
    ctl: &dyn Control,
) -> Result<Value> {
    let reference = Reference::default();
    design_floor_one(dsd_rate, order, hinf, in_rate, headroom, reference, ctl)
}

/// `runs` results of `one` that are `stable`, from at most twice as many tries, and whether all tries were. When none of the first
/// `runs` is, those are the answer: then the design always overloads, and its figures are what a converter gets.
fn stable_runs(runs: usize, one: impl Fn(usize) -> Result<Value>) -> Result<(Vec<Value>, bool)> {
    let (mut good, mut bad) = (vec![], vec![]);
    for k in 0..2 * runs {
        if good.len() == runs || bad.len() == runs && good.is_empty() {
            break;
        }
        let g = one(k)?;
        if g["stable"] == json!(true) {
            good.push(g);
        } else {
            bad.push(g);
        }
    }
    let stable = bad.is_empty();
    Ok((if good.is_empty() { bad } else { good }, stable))
}

fn design_floor_one(
    dsd_rate: u32,
    order: usize,
    hinf: f64,
    in_rate: u32,
    headroom: f64,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<Value> {
    let f0 = sg::coherent_freq(1000.0, REF_FS as f64, NFFT);
    let x = sg::sine(
        f0,
        peak_dbfs(),
        in_rate as f64,
        (2.2 * in_rate as f64) as usize,
        0.0,
    );
    let (y, info) = encode_decode_with(
        &x,
        in_rate,
        dsd_rate,
        Some((order, hinf)),
        headroom,
        REF_FS,
        20000.0,
        reference,
        ctl,
    )?;
    let row = tone_row(&y, f0);
    let (yn, _) = encode_decode_with(
        &silence_dither(in_rate, 4.2),
        in_rate,
        dsd_rate,
        Some((order, hinf)),
        headroom,
        REF_FS,
        20000.0,
        reference,
        ctl,
    )?;
    let yn = slice(&yn, (0.5 * REF_FS as f64) as isize, -3000);
    let pn = an::power_spectrum(
        slice(yn, -(NFFT as isize) - 3000, -3000),
        NFFT,
        an::Win::Bh7,
    );
    let lobe = an::db(an::lobe_power(
        &pn,
        an::tone_bin(f0, NFFT, REF_FS as f64),
        an::LOBE,
    )) - (ref_dbfs() - 3.0103);
    Ok(
        json!({"order": order, "hinf": hinf, "ntf": reference.modulator.text(order, hinf), "stable": info.overload_samples == 0,
              "level_dbfs": peak_dbfs(), "thdn_db": row["thdn_db"], "thd_db": row["thd_db"], "sinad_db": row["sinad_db"], "lobe_noise_db": pyround(lobe, 1)}),
    )
}

/// SINAD of the reference chain at the peak level, with the design the stability guard ends at.
pub(crate) fn peak_sinad(
    dsd_rate: u32,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<Option<f64>> {
    let fs = 88_200;
    let f0 = sg::coherent_freq(1000.0, REF_FS as f64, NFFT);
    let x = sg::sine(f0, peak_dbfs(), fs as f64, (2.2 * fs as f64) as usize, 0.0);
    let (y, _) = encode_decode_with(&x, fs, dsd_rate, None, 1.0, REF_FS, 20000.0, reference, ctl)?;
    Ok(tone_row(&y, f0)["sinad_db"].as_f64())
}

pub fn reference_floor(dsd_rate: u32, ctl: &dyn Control) -> Result<Value> {
    reference_floor_at(dsd_rate, 88200, ctl)
}

pub fn reference_floor_at(dsd_rate: u32, in_rate: u32, ctl: &dyn Control) -> Result<Value> {
    reference_floor_with(dsd_rate, in_rate, Reference::default(), ctl)
}

/// [`reference_floor_at`] with this chain.
pub fn reference_floor_with(
    dsd_rate: u32,
    in_rate: u32,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<Value> {
    let key = (dsd_rate, in_rate, reference);
    if let Some(v) = cache().lock().unwrap().get(&key) {
        return Ok(v.clone());
    }
    let v = compute_floor(dsd_rate, in_rate, reference, ctl)?;
    cache().lock().unwrap().insert(key, v.clone());
    Ok(v)
}

fn compute_floor(
    dsd_rate: u32,
    in_rate: u32,
    reference: Reference,
    ctl: &dyn Control,
) -> Result<Value> {
    let stop_band = reference.stop_band;
    let through = |x: &[f64], out_rate: u32, passband: f64| {
        encode_decode_with(
            x, in_rate, dsd_rate, None, 1.0, out_rate, passband, reference, ctl,
        )
    };
    let rf = REF_FS as f64;
    let f0 = sg::coherent_freq(1000.0, rf, NFFT);
    let secs = 2.2;
    let n_in = (secs * in_rate as f64) as usize;
    let mut out = Map::new();
    out.insert("dsd_rate".into(), json!(dsd_rate));
    out.insert("target_db".into(), json!(TARGET_DB));
    out.insert("margin_db".into(), json!(MARGIN_DB));
    // modulator + decoder
    let x = sg::sine(f0, ref_dbfs(), in_rate as f64, n_in, 0.0);
    let (y, info) = through(&x, REF_FS, 20000.0)?;
    let mut ch = tone_row(&y, f0);
    out.insert("ntf".into(), json!(info.ntf));
    out.insert("ntf_fallbacks".into(), json!(info.fallbacks));
    let x = sg::sine(f0, ref_dbfs() - 60.0, in_rate as f64, n_in, 0.0);
    let (y60, _) = through(&x, REF_FS, 20000.0)?;
    let dr = an::dynamic_range(
        slice(&y60, -(NFFT as isize) - 3000, -3000),
        rf,
        f0,
        NFFT,
        (20.0, 20000.0),
    );
    let (yn, _) = through(&silence_dither(in_rate, 4.2), REF_FS, 20000.0)?;
    let yn = slice(&yn, (0.5 * rf) as isize, -3000).to_vec();
    let (nz, _, _) = an::noise_floor(
        &yn,
        rf,
        NFFT,
        8,
        &[(20.0, 20000.0), (20000.0, 40000.0), (40000.0, 96000.0)],
    );
    let g = |v: &Value, k: &str| v[k].as_f64().unwrap();
    ch.insert(
        "noise_dbfs".into(),
        json!(pyround(g(&nz, "unweighted_dbfs"), 2)),
    );
    ch.insert(
        "noise_a_dbfs".into(),
        json!(pyround(g(&nz, "a_weighted_dbfs"), 2)),
    );
    ch.insert("dr_db".into(), json!(pyround(g(&dr, "dr_db"), 2)));
    ch.insert("dr_a_db".into(), json!(pyround(g(&dr, "dr_a_db"), 2)));
    let pn = an::power_spectrum(
        slice(&yn, -(NFFT as isize) - 3000, -3000),
        NFFT,
        an::Win::Bh7,
    );
    let k0 = an::tone_bin(f0, NFFT, rf);
    let lobe_noise = an::db(an::lobe_power(&pn, k0, an::LOBE)) - (ref_dbfs() - 3.0103);
    let mut mf = Map::new();
    mf.insert("lobe_noise_db".into(), json!(pyround(lobe_noise, 1)));
    let chain = |n: usize, g: &dyn Fn(usize) -> f64| -> Result<Vec<f64>> {
        let x: Vec<f64> = (0..n).map(g).collect();
        Ok(through(&x, REF_FS, 20000.0)?.0)
    };
    mf.extend(imd_floors(&chain, in_rate, 2.4)?);
    let chain44 = |x: &[f64]| -> Result<Vec<f64>> { Ok(through(x, 44100, 21500.0)?.0) };
    mf.insert(
        "multitone_dfr_db".into(),
        json!(multitone_floor(&chain44, in_rate, 3)?),
    );
    ch.insert("metric_floors".into(), Value::Object(mf));
    out.insert("chain".into(), Value::Object(ch.clone()));
    // decoder alone: an ideal sine at the DSD rate, no modulator
    let nd = (1.6 * dsd_rate as f64) as usize;
    let sine = ideal_sine(f0, ref_dbfs(), dsd_rate);
    let alone_y = decode_ideal(nd, dsd_rate, REF_FS, stop_band, sine)?;
    let mut alone = tone_row(&alone_y, f0);
    drop(alone_y);
    let sine = ideal_sine(f0, peak_dbfs(), dsd_rate);
    let pk = decode_ideal(nd, dsd_rate, REF_FS, stop_band, sine)?;
    alone.insert("peak".into(), Value::Object(tone_row(&pk, f0)));
    drop(pk);
    let sine = ideal_sine(f0, ref_dbfs() - 60.0, dsd_rate);
    let y60i = decode_ideal(nd, dsd_rate, REF_FS, stop_band, sine)?;
    let d60 = an::dynamic_range(
        slice(&y60i, -(NFFT as isize) - 3000, -3000),
        rf,
        f0,
        NFFT,
        (20.0, 20000.0),
    );
    drop(y60i);
    alone.insert(
        "noise_dbfs".into(),
        json!(pyround(g(&d60, "noise_dbfs"), 2)),
    );
    alone.insert(
        "noise_a_dbfs".into(),
        json!(pyround(g(&d60, "noise_a_dbfs"), 2)),
    );
    alone.insert("dr_db".into(), json!(pyround(g(&d60, "dr_db"), 2)));
    alone.insert("dr_a_db".into(), json!(pyround(g(&d60, "dr_a_db"), 2)));
    // decoder alias rejection: loud tones around the multiples of the output rate must not fold into the audio band
    let fs = dsd_rate as f64;
    let ups = move |k: usize| {
        let t = k as f64 / fs;
        ALIAS_TONES
            .iter()
            .map(|(m, d)| ALIAS_AMP * (2.0 * PI * (m * REF_FS as f64 + d) * t).sin())
            .sum()
    };
    let yu = decode_ideal(nd, dsd_rate, REF_FS, stop_band, ups)?;
    let inband = an::band_mask(NFFT, rf, 20.0, 20000.0);
    let worst = alias_rejection_db(slice(&yu, -(NFFT as isize) - 3000, -3000));
    drop(yu);
    alone.insert("alias_rejection_db".into(), json!(pyround(worst, 1)));
    let nbins = inband.iter().filter(|&&b| b).count() as f64;
    let lobe = g(&d60, "noise_dbfs") - an::SINE_REF_DB + an::db((2 * an::LOBE + 1) as f64 / nbins)
        - (ref_dbfs() - 3.0103);
    let mut amf = Map::new();
    amf.insert("lobe_noise_db".into(), json!(pyround(lobe, 1)));
    let ideal_run = |n: usize, g: &dyn Fn(usize) -> f64| -> Result<Vec<f64>> {
        let v = (0..n)
            .step_by(1 << 20)
            .map(|s| (s..(s + (1 << 20)).min(n)).map(g).collect::<Vec<f64>>());
        let y = decode_stream_f64_with(v, n, dsd_rate, REF_FS, 20000.0, stop_band)?;
        Ok(y.flatten().collect())
    };
    amf.extend(imd_floors(&ideal_run, dsd_rate, 1.6)?);
    alone.insert("metric_floors".into(), Value::Object(amf));
    out.insert("decoder_alone".into(), Value::Object(alone));
    out.insert(
        "meets_target".into(),
        json!(g(&Value::Object(ch), "thdn_db") <= TARGET_DB),
    );
    out.insert("chain_range".into(), chain_range_with(dsd_rate, reference));
    if stop_band != StopBand::Db160 {
        out.insert("decoder_stop_band_db".into(), json!(stop_band.db()));
    }
    if reference.modulator != Modulator::Usual {
        let name = reference.modulator.name();
        out.insert("reference_modulator".into(), json!(name));
    }
    Ok(Value::Object(out))
}

/// `{figure: [lowest, highest]}` of the chain when only the last bits of the modulator's coefficients change, as the
/// Python tool measured it (`data/chain_range.json`); null at a rate that was not measured.
pub fn chain_range(dsd_rate: u32) -> Value {
    let all: Value =
        serde_json::from_str(include_str!("../data/chain_range.json")).expect("chain_range.json");
    all["rates"][dsd_rate.to_string()].clone()
}

/// [`chain_range`], which was measured with the usual chain: null with another one.
pub(crate) fn chain_range_with(dsd_rate: u32, reference: Reference) -> Value {
    if reference == Reference::default() {
        chain_range(dsd_rate)
    } else {
        Value::Null
    }
}

/// The floor that limits a device of this class.
pub fn limit_for(klass: char, floor: &Value) -> &Value {
    if klass == 'A' || klass == 'C' {
        &floor["chain"]
    } else {
        &floor["decoder_alone"]
    }
}

/// The test tones of the alias rejection: a multiple of the output rate, and the distance from it in Hz. Every tone folds to a
/// frequency of its own. They once came in pairs at +5 and -5 kHz, which fold to the same frequency with opposite signs and
/// cancelled each other for the most part.
const ALIAS_TONES: [(f64, f64); 6] = [
    (1.0, -5000.0),
    (1.0, 7000.0),
    (2.0, -9000.0),
    (2.0, 11000.0),
    (3.0, -13000.0),
    (3.0, 15000.0),
];
const ALIAS_AMP: f64 = 0.1;

/// The worst of [`ALIAS_TONES`] in a decoded record, in dB against the tone that went in.
fn alias_rejection_db(y: &[f64]) -> f64 {
    let p = an::power_spectrum(y, NFFT, an::Win::Bh7);
    ALIAS_TONES
        .iter()
        .map(|(_, d)| {
            let k = an::tone_bin(d.abs(), NFFT, REF_FS as f64);
            an::db(an::lobe_power(&p, k, an::LOBE) / (ALIAS_AMP * ALIAS_AMP / 2.0))
        })
        .fold(f64::MIN, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run that overloads reads anything, up to +65 dB: it must not be in the range that a figure is compared with.
    #[test]
    fn a_run_that_overloads_is_not_in_the_floor_of_a_design() {
        let tries = |overload: &[usize]| {
            let one = |k: usize| Ok(json!({"k": k, "stable": !overload.contains(&k)}));
            let (rows, stable) = stable_runs(4, one).unwrap();
            let used: Vec<u64> = rows.iter().map(|r| r["k"].as_u64().unwrap()).collect();
            (used, stable)
        };
        assert_eq!(tries(&[]), (vec![0, 1, 2, 3], true));
        assert_eq!(tries(&[1]), (vec![0, 2, 3, 4], false));
        assert_eq!(tries(&[0, 1, 2, 4, 5, 6, 7]), (vec![3], false));
        // the design never holds: four runs of it, and no more tries
        assert_eq!(tries(&[0, 1, 2, 3]), (vec![0, 1, 2, 3], false));
    }

    /// Known answer: folded tones of known size, with the sign folding gives them. The worst one is the answer, whatever the
    /// others do.
    #[test]
    fn the_alias_rejection_is_that_of_the_worst_tone() {
        let sizes = [-90.0, -101.0, -97.0, -120.0, -99.0, -105.0];
        let y: Vec<f64> = (0..NFFT)
            .map(|k| {
                let t = k as f64 / REF_FS as f64;
                ALIAS_TONES
                    .iter()
                    .zip(sizes)
                    .map(|((_, d), db)| {
                        ALIAS_AMP * 10f64.powf(db / 20.0) * (2.0 * PI * d * t).sin()
                    })
                    .sum()
            })
            .collect();
        let got = alias_rejection_db(&y);
        assert!((got + 90.0).abs() < 0.01, "{got}");
    }

    /// The measured rejection of the built-in decoder against the one calculated from its filters: the size of every stage's
    /// response at the tone, which folds from stage to stage.
    #[test]
    fn the_alias_rejection_is_what_the_taps_give() {
        for rate in [2_822_400u32, 5_644_800] {
            let keep = crate::decode::keep_edge(REF_FS, 20_000.0);
            let calculated = ALIAS_TONES
                .iter()
                .map(|(m, d)| {
                    let mut f = m * REF_FS as f64 + d;
                    let (mut fs, mut size) = (rate, 1.0f64);
                    for q in crate::decode::stage_plan(rate, REF_FS).unwrap() {
                        let (taps, next) =
                            crate::decode::decimator(fs, q, keep, crate::decode::ATTEN_DB).unwrap();
                        let (mut re, mut im) = (0.0, 0.0);
                        for (n, h) in taps.iter().enumerate() {
                            let w = 2.0 * PI * f * n as f64 / fs as f64;
                            re += h * w.cos();
                            im += h * w.sin();
                        }
                        size *= re.hypot(im);
                        fs = next;
                        f -= (f / fs as f64).round() * fs as f64;
                    }
                    20.0 * size.log10()
                })
                .fold(f64::MIN, f64::max);
            let r = reference_floor(rate, &crate::control::NoControl).unwrap();
            let got = r["decoder_alone"]["alias_rejection_db"].as_f64().unwrap();
            println!("{rate}: measured {got:.1} dB, calculated {calculated:.2} dB");
            assert!(
                (got - calculated).abs() < 0.5,
                "{rate}: {got}, calculated {calculated}"
            );
        }
    }
}

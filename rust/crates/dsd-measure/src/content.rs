//! Content analysis of one track: dynamic range, loudness, peaks and clipping (port of `content.py`).
//!
//! The DR figure follows the published description of the "DR meter" method; loudness is
//! ITU-R BS.1770-4 / EBU R128 (K-weighting, 400 ms blocks, gates at -70 LUFS and -10 LU) and EBU
//! Tech 3342 for the loudness range. Everything is accumulated in blocks: DSD files are decoded a
//! chunk at a time; PCM files likewise (see [`crate::pcm`]).

use crate::control::Control;
use crate::decode::{decimator, keep_edge, stage_plan, ATTEN_DB};
use crate::dsd::DsdFile;
use crate::error::{Error, Result};
use crate::fileanalysis::{for_each_decoded, round2, StreamStats, DR_BLOCK_S};
use dsd_signal::iir::sosfilt_zi_inplace;
use dsd_signal::resample::{default_filter, resample_into};
use serde_json::{json, Map, Value};
use std::path::Path;

pub const TRUE_PEAK_OVERSAMPLE: usize = 4;
pub const CLIP_MIN_RUN: usize = 3;
pub const FULL_SCALE: f64 = 0.99997;
pub const DSD_BAND_HZ: f64 = 20000.0;
pub const DSD_PCM_RATE: u32 = 44100;

fn dbv(x: f64) -> f64 {
    if x <= 0.0 {
        f64::NEG_INFINITY
    } else {
        20.0 * x.log10()
    }
}

fn r2(v: Option<f64>) -> Value {
    match v {
        Some(x) if x.is_finite() => json!(round2(x)),
        _ => Value::Null,
    }
}

/// Second-order sections of the BS.1770 K-weighting filter for any sample rate.
pub fn k_filters(fs: f64) -> Vec<[f64; 6]> {
    let pi = std::f64::consts::PI;
    let (f0, g, q) = (
        1681.974450955533f64,
        3.999843853973347f64,
        0.7071752369554196f64,
    );
    let k = (pi * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let s1 = [
        (vh + vb * k / q + k * k) / a0,
        2.0 * (k * k - vh) / a0,
        (vh - vb * k / q + k * k) / a0,
        1.0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    let (f0, q) = (38.13547087602444f64, 0.5003270373238773f64);
    let k = (pi * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let s2 = [
        1.0,
        -2.0,
        1.0,
        1.0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    vec![s1, s2]
}

/// Mean square of the K-weighted signal in windows of `win_s` seconds every `step_s`, summed over
/// channels, from a signal that arrives in pieces. Needs the window to be a whole number of steps.
struct MsBlocks {
    sos: Vec<[f64; 6]>,
    zi: Vec<Vec<[f64; 2]>>,
    step: usize,
    per_win: usize,
    n: usize,
    sub: Vec<f64>,
    cur: Vec<f64>,
    cur_n: usize,
}

impl MsBlocks {
    fn new(channels: usize, fs: u32, win_s: f64, step_s: f64) -> Result<Self> {
        let n = (win_s * fs as f64).round_ties_even() as usize;
        let step = (step_s * fs as f64).round_ties_even() as usize;
        if step == 0 || n % step != 0 {
            return Err(Error::Invalid(format!(
                "sample rate {fs} Hz: the loudness window is not a whole number of steps"
            )));
        }
        let sos = k_filters(fs as f64);
        Ok(MsBlocks {
            zi: vec![vec![[0.0; 2]; sos.len()]; channels],
            sos,
            step,
            per_win: n / step,
            n,
            sub: vec![],
            cur: vec![0.0],
            cur_n: 0,
        })
    }

    fn update(&mut self, chunk: &[Vec<f64>]) {
        let len = chunk[0].len();
        let mut w: Vec<Vec<f64>> = chunk.to_vec();
        for (c, row) in w.iter_mut().enumerate() {
            sosfilt_zi_inplace(&self.sos, &mut self.zi[c], row);
        }
        for t in 0..len {
            let s: f64 = w.iter().map(|r| r[t] * r[t]).sum();
            self.cur[0] += s;
            self.cur_n += 1;
            if self.cur_n == self.step {
                self.sub.push(self.cur[0]);
                self.cur[0] = 0.0;
                self.cur_n = 0;
            }
        }
    }

    fn blocks(&self) -> Vec<f64> {
        if self.sub.len() < self.per_win {
            return vec![];
        }
        (0..=self.sub.len() - self.per_win)
            .map(|b| self.sub[b..b + self.per_win].iter().sum::<f64>() / self.n as f64)
            .collect()
    }
}

fn lufs(ms: f64) -> f64 {
    -0.691 + 10.0 * ms.max(1e-300).log10()
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// Gated integrated loudness in LUFS, or `None` when nothing passes the gate.
pub fn integrated_from_blocks(ms: &[f64]) -> Option<f64> {
    let g: Vec<f64> = ms.iter().cloned().filter(|&m| lufs(m) > -70.0).collect();
    if g.is_empty() {
        return None;
    }
    let rel = lufs(mean(&g)) - 10.0;
    let g2: Vec<f64> = g.into_iter().filter(|&m| lufs(m) > rel).collect();
    if g2.is_empty() {
        None
    } else {
        Some(lufs(mean(&g2)))
    }
}

/// `numpy.percentile(v, q)` (linear interpolation).
fn percentile(sorted: &[f64], q: f64) -> f64 {
    let pos = q / 100.0 * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

/// Loudness range in LU (EBU Tech 3342), or `None` for a track shorter than 3 s.
pub fn range_from_blocks(ms: &[f64]) -> Option<f64> {
    let g: Vec<f64> = ms.iter().cloned().filter(|&m| lufs(m) > -70.0).collect();
    if g.is_empty() {
        return None;
    }
    let rel = lufs(mean(&g)) - 20.0;
    let mut lv: Vec<f64> = g
        .iter()
        .cloned()
        .filter(|&m| lufs(m) > rel)
        .map(lufs)
        .collect();
    if lv.is_empty() {
        return None;
    }
    lv.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(percentile(&lv, 95.0) - percentile(&lv, 10.0))
}

/// The accumulators of one track.
pub struct Acc {
    fs: u32,
    channels: usize,
    maxabs: f64,
    sumsq: f64,
    count: usize,
    dr: StreamStats,
    loud: MsBlocks,
    lra: MsBlocks,
    tp: f64,
    tp_h: Vec<f64>,
    tp_half: usize,
    tp_tail: Vec<Vec<f64>>,
    tp_done: Vec<usize>,
    clip_run: Vec<usize>,
    clipped: usize,
}

impl Acc {
    pub fn new(channels: usize, fs: u32) -> Result<Self> {
        let (_, _, h) = default_filter(TRUE_PEAK_OVERSAMPLE, 1);
        let h: Vec<f64> = h.iter().map(|v| v * TRUE_PEAK_OVERSAMPLE as f64).collect();
        Ok(Acc {
            fs,
            channels,
            maxabs: 0.0,
            sumsq: 0.0,
            count: 0,
            dr: StreamStats::new(channels, fs, DR_BLOCK_S, 0.2),
            loud: MsBlocks::new(channels, fs, 0.4, 0.1)?,
            lra: MsBlocks::new(channels, fs, 3.0, 1.0)?,
            tp: 0.0,
            tp_half: (h.len() - 1) / 2,
            tp_h: h,
            tp_tail: vec![vec![]; channels],
            tp_done: vec![0; channels],
            clip_run: vec![0; channels],
            clipped: 0,
        })
    }

    /// Feed `chunk[channel][sample]`.
    pub fn update(&mut self, chunk: &[Vec<f64>], last: bool) {
        let len = chunk[0].len();
        self.count += len * self.channels;
        for (c, row) in chunk.iter().enumerate() {
            for &v in row {
                self.maxabs = self.maxabs.max(v.abs());
                self.sumsq += v * v;
                if v.abs() >= FULL_SCALE {
                    self.clip_run[c] += 1;
                } else {
                    if self.clip_run[c] >= CLIP_MIN_RUN {
                        self.clipped += 1;
                    }
                    self.clip_run[c] = 0;
                }
            }
            if last && self.clip_run[c] >= CLIP_MIN_RUN {
                self.clipped += 1;
            }
            self.true_peak_feed(c, row, last);
        }
        self.dr.update(chunk);
        self.loud.update(chunk);
        self.lra.update(chunk);
    }

    /// 4x oversampling with the default `resample_poly` filter, a piece at a time with context.
    fn true_peak_feed(&mut self, c: usize, row: &[f64], last: bool) {
        let up = TRUE_PEAK_OVERSAMPLE;
        let ctx = self.tp_half / up + 2; // inputs either side that an output sample still meets
        self.tp_tail[c].extend_from_slice(row);
        let buf_start = self.tp_done[c].saturating_sub(ctx); // signal index of tp_tail[0] is tracked below
        let _ = buf_start;
        // tp_tail holds inputs from signal index `base`; outputs for inputs [done, avail - ctx) are ready
        let base = self.tp_done[c] - self.tp_done[c].min(ctx);
        let avail = base + self.tp_tail[c].len();
        let ready_end = if last {
            avail
        } else {
            avail.saturating_sub(ctx)
        };
        if ready_end <= self.tp_done[c] {
            return;
        }
        let (a, b) = (self.tp_done[c], ready_end);
        let mut y = vec![0.0; (b - a) * up];
        // outputs a*up .. b*up of the signal; local x index 0 is signal index `base`
        resample_into(
            &self.tp_tail[c],
            up,
            1,
            &self.tp_h,
            self.tp_half,
            (a - base) * up,
            &mut y,
        );
        self.tp = y.iter().fold(self.tp, |m, v| m.max(v.abs()));
        self.tp_done[c] = b;
        let keep_from = b.saturating_sub(ctx);
        let drop = keep_from - base;
        self.tp_tail[c].drain(..drop);
    }

    pub fn finish(&self, path: &str, info: Map<String, Value>) -> Result<Value> {
        let blocks = self.dr.blocks();
        let nb = blocks[0].0.len();
        let mut per: Vec<Option<f64>> = vec![];
        for (rms, peak) in &blocks {
            if nb < 2 {
                per.push(None);
                continue;
            }
            let k = ((0.2 * nb as f64).ceil() as usize).max(1);
            let mut r = rms.to_vec();
            r.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let top = &r[r.len() - k..];
            let rms20 = (top.iter().map(|v| v * v).sum::<f64>() / k as f64).sqrt();
            let mut p = peak.to_vec();
            p.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let pk = p[p.len() - 2];
            per.push(if rms20 <= 0.0 || pk <= 0.0 {
                None
            } else {
                Some(dbv(pk) - dbv(rms20))
            });
        }
        let dr = if per.iter().any(|v| v.is_none()) {
            None
        } else {
            Some(
                ((per.iter().map(|v| v.unwrap()).sum::<f64>()) / per.len() as f64).round_ties_even()
                    as i64,
            )
        };
        let lufs_v = integrated_from_blocks(&self.loud.blocks());
        let lra = range_from_blocks(&self.lra.blocks());
        let n_per_ch = self.count / self.channels;
        let rms = (self.sumsq / self.count as f64).sqrt();
        let sample_peak = self.maxabs;
        let mut res = Map::new();
        res.insert(
            "file".into(),
            json!(Path::new(path)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())),
        );
        res.insert("rate_hz".into(), json!(self.fs));
        res.insert("channels".into(), json!(self.channels));
        res.insert(
            "duration_s".into(),
            json!(((n_per_ch as f64 / self.fs as f64) * 1000.0).round_ties_even() / 1000.0),
        );
        for (k, v) in info {
            res.insert(k, v);
        }
        res.insert("dr".into(), json!(dr));
        res.insert(
            "dr_channels_db".into(),
            Value::Array(per.iter().map(|v| r2(*v)).collect()),
        );
        res.insert("integrated_lufs".into(), r2(lufs_v));
        res.insert("loudness_range_lu".into(), r2(lra));
        res.insert("sample_peak_dbfs".into(), r2(Some(dbv(sample_peak))));
        res.insert("true_peak_dbtp".into(), r2(Some(dbv(self.tp))));
        res.insert(
            "plr_db".into(),
            match lufs_v {
                None => Value::Null,
                Some(l) => json!(round2(dbv(self.tp) - l)),
            },
        );
        res.insert(
            "crest_factor_db".into(),
            if rms > 0.0 {
                r2(Some(dbv(sample_peak) - dbv(rms)))
            } else {
                Value::Null
            },
        );
        res.insert("clipped_runs".into(), json!(self.clipped));
        Ok(Value::Object(res))
    }
}

/// `"keep 20000 Hz, 160 dB stopband; /8: N taps at 2822400 Hz; ..."`
pub fn total_taps_report(dsd_rate: u32, out_rate: u32) -> Result<String> {
    let keep = keep_edge(out_rate, DSD_BAND_HZ);
    let mut fs = dsd_rate;
    let mut parts = vec![];
    for q in stage_plan(dsd_rate, out_rate)? {
        let (taps, fs_out) = decimator(fs, q, keep, ATTEN_DB)?;
        parts.push(format!("/{q}: {} taps at {fs} Hz", taps.len()));
        fs = fs_out;
    }
    Ok(format!(
        "keep {keep} Hz, {ATTEN_DB} dB stopband; {}",
        parts.join("; ")
    ))
}

/// Analyse one WAV, AIFF, DSF or DFF track (mono or stereo).
///
/// DSD is decoded to 44.1 kHz a chunk at a time. WAV and AIFF are read a piece at a time ([`crate::pcm`]).
pub fn analyse(path: &Path, ctl: &dyn Control) -> Result<Value> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let name = path.to_string_lossy().into_owned();
    if !path.is_file() {
        return Err(Error::Invalid(format!("{name}: no such file")));
    }
    let map = |e: Error| Error::Invalid(format!("{name}: {e}"));
    match ext.as_str() {
        "wav" | "aif" | "aiff" | "aifc" => {
            let mut pcm = crate::pcm::PcmStream::open(path).map_err(map)?;
            if pcm.channels > 2 {
                return Err(Error::Invalid(format!(
                    "{name}: {} channels; content analysis takes mono or stereo",
                    pcm.channels
                )));
            }
            let n = pcm.frames as usize;
            if n == 0 {
                return Err(Error::Invalid(format!("{name}: no audio samples")));
            }
            let fmt = pcm.format;
            let mut acc = Acc::new(pcm.channels, pcm.rate)?;
            let mut chunk: Vec<Vec<f64>> = vec![Vec::new(); pcm.channels];
            let mut seen = 0usize;
            ctl.progress(0.0, "Analysing"); // a short file is one piece: without this its only report is the end
            while seen < n {
                if ctl.cancelled() {
                    return Err(Error::Cancelled);
                }
                chunk.iter_mut().for_each(|c| c.clear());
                let got = pcm
                    .read_frames((n - seen).min(1 << 18), &mut chunk)
                    .map_err(map)?;
                if got == 0 {
                    return Err(Error::Invalid(format!(
                        "{name}: the file ends before its declared length"
                    )));
                }
                seen += got;
                acc.update(&chunk, seen == n);
                ctl.progress(seen as f64 / n as f64, "Analysing");
            }
            let mut info = Map::new();
            info.insert("format".into(), json!(fmt));
            info.insert("level_reference".into(), json!("0 dBFS = full-scale PCM"));
            acc.finish(&name, info)
        }
        "dsf" | "dff" => {
            let f = DsdFile::open(path).map_err(map)?;
            if f.channels > 2 {
                return Err(Error::Invalid(format!(
                    "{name}: {} channels; content analysis takes mono or stereo",
                    f.channels
                )));
            }
            let mut acc = Acc::new(f.channels, DSD_PCM_RATE)?;
            // the last chunk is flagged by position: decode reports chunks in order, the final one ends the file
            let total = f.samples.div_ceil((f.rate / DSD_PCM_RATE) as usize);
            let mut seen = 0usize;
            for_each_decoded(&f, ctl, (0.0, 1.0), |chunk| {
                seen += chunk[0].len();
                acc.update(chunk, seen >= total);
                Ok(())
            })?;
            let mut info = Map::new();
            info.insert(
                "format".into(),
                json!(format!("{} {} Hz", ext.to_uppercase(), f.rate)),
            );
            info.insert("decoder".into(), json!("dsd-measure reference decoder"));
            info.insert(
                "decoder_filter".into(),
                json!(total_taps_report(f.rate, DSD_PCM_RATE)?),
            );
            info.insert(
                "band".into(),
                json!(format!("0-{DSD_BAND_HZ} Hz, output {DSD_PCM_RATE} Hz")),
            );
            info.insert(
                "level_reference".into(),
                json!("0 dB = full-scale DSD (all bits one), decoded value 1.0 = 0 dBFS"),
            );
            acc.finish(&name, info)
        }
        _ => Err(Error::Invalid(format!(
            "{name}: file type {} is not supported yet (WAV, AIFF, DSF and DFF are; FLAC is not)",
            if ext.is_empty() {
                "(none)".into()
            } else {
                format!(".{ext}")
            }
        ))),
    }
}

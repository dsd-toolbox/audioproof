// DEDUP: delta-sigma modulator and interpolation chain: also in dsd-upsample (dsd-upsample-rs); to be merged into one shared library after the audit.
//! The reference PCM -> DSD modulator (port of `encode.py` and `csrc/dsm.c`).
//!
//! * [`dsm_run`] is the C loop, operation for operation, without fused multiply-add: given the
//!   same input, coefficients and state it writes the same bits and counters (bit-identical).
//! * [`design_ntf`] takes the stored coefficients of the Python tool; [`compute_ntf`] reproduces their design
//!   (Legendre zeros, Butterworth poles bisected to a gain) within a few ulp of numpy/scipy, see `tests/m2.rs`.
//! * The interpolation chain runs in pieces ([`Upsampler`]); memory is a few pieces whatever the
//!   signal length. The FFT convolutions differ from scipy's in the last bits, so a whole
//!   [`encode`] agrees with the Python stream in distribution but not bit for bit (the loop is
//!   chaotic: one part in 1e14 at its input writes another stream).

use crate::control::{Control, NoControl};
use crate::error::{Error, Result};
use dsd_signal::conv::oaconvolve;
use dsd_signal::fft::{leggauss_nodes, poly_real};
use dsd_signal::fir::firwin_lowpass;
use dsd_signal::iir::{butter_zpk, freqz, Btype};
use dsd_signal::window::Window;
use dsd_signal::Complex64;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::OnceLock;

pub const DSD_BASE: u32 = 44100 * 64;
/// Overload limit on the quantiser input.
pub const OVERLOAD_LIMIT: f64 = 2.0;
/// Input samples per piece of an interpolation stage.
pub const PIECE: usize = 1 << 20;

/// In-band NTF zeros at the roots of the Legendre polynomial of degree `order`.
fn legendre_zeros(order: usize, fs: f64, band: f64) -> Vec<Complex64> {
    let roots = leggauss_nodes(order);
    let mut zeros = vec![];
    for &r in roots.iter().filter(|&&r| r > 1e-9) {
        let w = 2.0 * PI * r * band / fs;
        zeros.push(Complex64::new(w.cos(), w.sin()));
        zeros.push(Complex64::new(w.cos(), -w.sin()));
    }
    if order % 2 == 1 {
        zeros.push(Complex64::new(1.0, 0.0));
    }
    zeros
}

/// `(b, a)` of one design.
type Ntf = (Vec<f64>, Vec<f64>);

/// The stored designs, the same file as the Python tool's (`src/dsd_measure/data/ntf.json`): exact numbers as
/// C hexadecimal floats, keyed by (order, bits of the gain, rate).
fn stored_ntfs() -> &'static HashMap<(usize, u64, u64), Ntf> {
    static SET: OnceLock<HashMap<(usize, u64, u64), Ntf>> = OnceLock::new();
    SET.get_or_init(|| {
        let v: serde_json::Value =
            serde_json::from_str(include_str!("../data/ntf.json")).expect("ntf.json");
        let poly = |e: &serde_json::Value, k: &str| -> Vec<f64> {
            let c = e[k].as_array().expect("coefficients");
            c.iter()
                .map(|h| hex_f64(h.as_str().expect("hex")))
                .collect()
        };
        v["designs"]
            .as_array()
            .expect("designs")
            .iter()
            .map(|e| {
                let key = (
                    e["order"].as_u64().unwrap() as usize,
                    e["hinf"].as_f64().unwrap().to_bits(),
                    e["fs"].as_u64().unwrap(),
                );
                (key, (poly(e, "b"), poly(e, "a")))
            })
            .collect()
    })
}

/// A C hexadecimal float as Python writes a normal number: `-0x1.ffc3613330f37p+2`.
fn hex_f64(s: &str) -> f64 {
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let (mant, exp) = s
        .strip_prefix("0x1.")
        .and_then(|r| r.split_once('p'))
        .expect("a normal hexadecimal float");
    let frac = u64::from_str_radix(&format!("{mant:0<13}"), 16).expect("mantissa");
    let exp: i64 = exp.parse().expect("exponent");
    f64::from_bits((u64::from(neg) << 63) | (((exp + 1023) as u64) << 52) | frac)
}

/// The monic NTF polynomials `(b, a)` in z^-1 with maximum out-of-band gain `hinf`.
///
/// The designs the modulator uses are stored, so that every machine and the Python tool modulate with the same
/// numbers: the chain's distortion moves by several dB with the last bits of `b`. Any other design is computed.
pub fn design_ntf(order: usize, hinf: f64, fs: f64, band: f64) -> (Vec<f64>, Vec<f64>) {
    if band == 20000.0 && fs.fract() == 0.0 {
        if let Some(d) = stored_ntfs().get(&(order, hinf.to_bits(), fs as u64)) {
            return d.clone();
        }
    }
    compute_ntf(order, hinf, fs, band)
}

/// The arithmetic behind [`design_ntf`].
pub fn compute_ntf(order: usize, hinf: f64, fs: f64, band: f64) -> (Vec<f64>, Vec<f64>) {
    let b = poly_real(&legendre_zeros(order, fs, band));
    let make = |wn: f64| poly_real(&butter_zpk(order, wn, Btype::High).p);
    let gain = |wn: f64| {
        let a = make(wn);
        let (_, h) = freqz(&b, &a, 1 << 14);
        h.iter().map(|c| c.re.hypot(c.im)).fold(f64::MIN, f64::max)
    };
    let (mut lo, mut hi) = (1e-4, 0.9);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if gain(mid) > hinf {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let a = make(lo);
    (b, a)
}

/// Loop history carried between calls to [`dsm_run`].
#[derive(Clone, Debug)]
pub struct DsmState {
    pub ebuf: Vec<f64>,
    pub sbuf: Vec<f64>,
}

impl DsmState {
    pub fn new(order: usize) -> Self {
        DsmState {
            ebuf: vec![0.0; order],
            sbuf: vec![0.0; order],
        }
    }
}

/// `dsm_run` of `dsm.c`: `v[i] = +-1`; returns the number of samples with |w| above `limit`;
/// `wmax` is raised to the largest |w| seen.
pub fn dsm_run(
    u: &[f64],
    v: &mut [i8],
    b: &[f64],
    a: &[f64],
    st: &mut DsmState,
    limit: f64,
    wmax: &mut f64,
) -> u64 {
    let order = a.len() - 1;
    let mut over = 0u64;
    let mut wm = *wmax;
    for (i, &ui) in u.iter().enumerate() {
        let mut acc = 0.0f64;
        for k in 1..=order {
            // acc += (b_k - a_k) * e[n-k] - a_k * s[n-k], evaluated as the C expression is
            acc += (b[k] - a[k]) * st.ebuf[k - 1] - a[k] * st.sbuf[k - 1];
        }
        let s = acc;
        let w = ui + s;
        let q = if w >= 0.0 { 1.0 } else { -1.0 };
        let e = q - w;
        if w > limit || w < -limit {
            over += 1;
        }
        if w > wm {
            wm = w;
        }
        if -w > wm {
            wm = -w;
        }
        for k in (1..order).rev() {
            st.ebuf[k] = st.ebuf[k - 1];
            st.sbuf[k] = st.sbuf[k - 1];
        }
        st.ebuf[0] = e;
        st.sbuf[0] = s;
        v[i] = q as i8;
    }
    *wmax = wm;
    over
}

/// The factors of an integer interpolation ratio: x2 first, then 3, 5 and 7.
pub fn stages(ratio: usize) -> Result<Vec<usize>> {
    let mut out = vec![];
    let mut r = ratio;
    while r % 2 == 0 && r > 0 {
        out.push(2);
        r /= 2;
    }
    for p in [3, 5, 7] {
        while r % p == 0 {
            out.push(p);
            r /= p;
        }
    }
    if r != 1 {
        return Err(Error::Invalid(format!("unsupported ratio {ratio}")));
    }
    Ok(out)
}

/// `(L, taps)` of every stage: Kaiser-windowed, `atten_db` stopband.
pub fn stage_filters(stages: &[usize], atten_db: f64) -> Vec<(usize, Vec<f64>)> {
    let beta = 0.1102 * (atten_db - 8.7);
    stages
        .iter()
        .enumerate()
        .map(|(i, &l)| {
            let ntaps = if i == 0 { 2047 } else { 255 };
            let frac = if i == 0 { 0.93 } else { 1.0 };
            (
                l,
                firwin_lowpass(ntaps, frac / l as f64, Window::Kaiser(beta)),
            )
        })
        .collect()
}

/// One interpolation stage as a stream: takes the input in any chunks, yields the output a piece at a time.
pub struct Upsampler<'c, I: Iterator<Item = Vec<f64>>> {
    chunks: I,
    ctl: &'c dyn Control,
    n: usize,
    l: usize,
    branches: Vec<(usize, Vec<f64>)>,
    ahead: usize,
    buf: Vec<f64>,
    base: usize,
    s: usize,
}

impl<'c, I: Iterator<Item = Vec<f64>>> Upsampler<'c, I> {
    /// `n` is the total input length; `h` the stage's taps. Once `ctl` is cancelled the stream ends: the caller has
    /// to ask `ctl` itself whether the end is the real one.
    pub fn new(chunks: I, n: usize, l: usize, h: &[f64], ctl: &'c dyn Control) -> Self {
        let half = (h.len() - 1) / 2;
        let hs: Vec<f64> = h.iter().map(|v| v * l as f64).collect();
        let branches: Vec<(usize, Vec<f64>)> = (0..l)
            .map(|p| {
                let r = (p + half) % l;
                (
                    ((p + half - r) / l),
                    hs.iter().skip(r).step_by(l).cloned().collect(),
                )
            })
            .collect();
        let ahead = branches.iter().map(|b| b.0).max().unwrap();
        Upsampler {
            chunks,
            ctl,
            n,
            l,
            branches,
            ahead,
            buf: vec![],
            base: 0,
            s: 0,
        }
    }
}

impl<I: Iterator<Item = Vec<f64>>> Iterator for Upsampler<'_, I> {
    type Item = Vec<f64>;
    fn next(&mut self) -> Option<Vec<f64>> {
        if self.s >= self.n {
            return None;
        }
        let (s, n, l) = (self.s, self.n, self.l);
        let e = n.min(s + PIECE);
        while self.base + self.buf.len() < n.min(e + self.ahead) {
            match self.chunks.next() {
                Some(c) => self.buf.extend(c),
                None => break,
            }
        }
        let mut y = vec![0.0; (e - s) * l];
        for (p, (off, hp)) in self.branches.iter().enumerate() {
            // a stage above may have stopped in the pull, and one branch is one long convolution
            if self.ctl.cancelled() {
                self.s = self.n;
                return None;
            }
            let lo = (s + off).saturating_sub(hp.len() - 1);
            let hi = n.min(e + off);
            let c = if hi > lo {
                oaconvolve(&self.buf[lo - self.base..hi - self.base], hp)
            } else {
                vec![]
            };
            let from = (s + off - lo).min(c.len());
            let to = (e + off - lo).min(c.len());
            let seg = &c[from..to];
            for (j, &v) in seg.iter().enumerate() {
                y[p + j * l] = v;
            }
        }
        let keep = self
            .branches
            .iter()
            .map(|(off, hp)| (e + off).saturating_sub(hp.len() - 1))
            .min()
            .unwrap();
        self.buf.drain(..(keep - self.base).min(self.buf.len()));
        self.base = keep;
        self.s = e;
        Some(y)
    }
}

/// `interpolate(x, ratio)`: the chain of stages as a stream of pieces of `len(x) * ratio` samples.
pub fn interpolate_pieces<'a>(
    x: &'a [f64],
    ratio: usize,
    atten_db: f64,
) -> Result<Box<dyn Iterator<Item = Vec<f64>> + 'a>> {
    let mut n = x.len();
    let mut it: Box<dyn Iterator<Item = Vec<f64>> + 'a> = Box::new(std::iter::once(x.to_vec()));
    for (l, h) in stage_filters(&stages(ratio)?, atten_db) {
        it = Box::new(Upsampler::new(it, n, l, &h, &NoControl));
        n *= l;
    }
    Ok(it)
}

/// The whole interpolated signal (for tests and small inputs).
pub fn interpolate(x: &[f64], ratio: usize) -> Result<Vec<f64>> {
    Ok(interpolate_pieces(x, ratio, 160.0)?.flatten().collect())
}

/// The NTF ladders of the stability guard, best first, per rate multiple.
pub fn ladder(mult: u32) -> Vec<(usize, f64)> {
    match mult {
        1 => vec![(8, 1.45), (8, 1.4), (7, 1.4), (8, 1.3), (7, 1.3), (5, 1.3)],
        _ => vec![(7, 1.4), (8, 1.3), (7, 1.3), (5, 1.3)],
    }
}

/// What `encode` reports about the design it used.
#[derive(Clone, Debug)]
pub struct EncodeInfo {
    pub order: usize,
    pub hinf: f64,
    pub ntf: String,
    pub overload_samples: u64,
    pub fallbacks: usize,
    pub max_w: f64,
    pub dsd_rate: u32,
    pub peak_input: f64,
}

/// Where [`encode_stream`] puts the bits. `reset` is called when a design of the ladder overloads
/// after some of its bits were already delivered: start the output again.
pub trait BitSink {
    fn push(&mut self, bits: &[i8]) -> Result<()>;
    fn reset(&mut self) -> Result<()>;
}

impl BitSink for Vec<i8> {
    fn push(&mut self, bits: &[i8]) -> Result<()> {
        self.extend_from_slice(bits);
        Ok(())
    }
    fn reset(&mut self) -> Result<()> {
        self.clear();
        Ok(())
    }
}

/// A source of PCM chunks that can be replayed (the stability guard may need a second design).
pub type ChunkSource<'a> = &'a dyn Fn() -> Box<dyn Iterator<Item = Vec<f64>> + 'a>;

/// PCM at `fs` to DSD bits (+-1) at `dsd_rate`, with the stability guard, held in memory.
pub fn encode(
    x: &[f64],
    fs: u32,
    dsd_rate: u32,
    design: Option<(usize, f64)>,
    headroom: f64,
) -> Result<(Vec<i8>, EncodeInfo)> {
    let mut bits = Vec::with_capacity(x.len() * (dsd_rate / fs) as usize);
    let src =
        || -> Box<dyn Iterator<Item = Vec<f64>> + '_> { Box::new(std::iter::once(x.to_vec())) };
    let info = encode_stream(
        &src,
        x.len(),
        fs,
        dsd_rate,
        design,
        headroom,
        &mut bits,
        &NoControl,
    )?;
    Ok((bits, info))
}

/// The streaming encoder: PCM comes from `source` in chunks (`n` samples in all), bits go to `sink`
/// a piece at a time. Memory is a few pieces of 2^20 input samples whatever `n` is; the bits are
/// only as large as the sink makes them. `ctl` is asked for a cancel before every convolution and every
/// 2^16 bits of the modulator loop, not only between pieces.
#[allow(clippy::too_many_arguments)] // mirrors the reference signature
pub fn encode_stream(
    source: ChunkSource,
    n: usize,
    fs: u32,
    dsd_rate: u32,
    design: Option<(usize, f64)>,
    headroom: f64,
    sink: &mut dyn BitSink,
    ctl: &dyn Control,
) -> Result<EncodeInfo> {
    let ratio = (dsd_rate / fs) as usize;
    if ratio as u32 * fs != dsd_rate {
        return Err(Error::Invalid(
            "dsd_rate must be an integer multiple of fs".into(),
        ));
    }
    let mult = (dsd_rate / DSD_BASE).max(1);
    let lad = match design {
        Some(d) => vec![d],
        None => ladder(mult),
    };
    for (i, &(o, h)) in lad.iter().enumerate() {
        let last = i == lad.len() - 1;
        let (b, a) = design_ntf(o, h, dsd_rate as f64, 20000.0);
        sink.reset()?;
        let (over, wmax, peak) = run_design(source(), n, ratio, &b, &a, headroom, last, sink, ctl)?;
        if over == 0 || last {
            return Ok(EncodeInfo {
                order: o,
                hinf: h,
                ntf: format!("order {o}, max gain {h}"),
                overload_samples: over,
                fallbacks: i,
                max_w: (wmax * 1000.0).round() / 1000.0,
                dsd_rate,
                peak_input: peak,
            });
        }
    }
    unreachable!()
}

#[allow(clippy::too_many_arguments)] // mirrors the reference signature
fn run_design<'a>(
    chunks: Box<dyn Iterator<Item = Vec<f64>> + 'a>,
    n: usize,
    ratio: usize,
    b: &[f64],
    a: &[f64],
    headroom: f64,
    run_on: bool,
    sink: &mut dyn BitSink,
    ctl: &'a dyn Control,
) -> Result<(u64, f64, f64)> {
    let mut st = DsmState::new(a.len() - 1);
    let (mut over, mut wmax, mut peak) = (0u64, 0.0f64, 0.0f64);
    let mut it: Box<dyn Iterator<Item = Vec<f64>> + 'a> = chunks;
    let mut len = n;
    for (l, h) in stage_filters(&stages(ratio)?, 160.0) {
        it = Box::new(Upsampler::new(it, len, l, &h, ctl));
        len *= l;
    }
    let mut blk = vec![];
    for mut up in it {
        for v in up.iter_mut() {
            *v *= headroom;
        }
        peak = up.iter().fold(peak, |m, v| m.max(v.abs()));
        blk.resize(up.len(), 0i8);
        for (u, v) in up.chunks(1 << 16).zip(blk.chunks_mut(1 << 16)) {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            over += dsm_run(u, v, b, a, &mut st, OVERLOAD_LIMIT, &mut wmax);
        }
        sink.push(&blk)?;
        if over > 0 && !run_on {
            break;
        }
    }
    if ctl.cancelled() {
        return Err(Error::Cancelled); // the interpolation ends early then, so the loop above may look finished
    }
    Ok((over, wmax, peak))
}

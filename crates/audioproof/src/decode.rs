//! The reference DSD decoder: a chain of Kaiser FIR decimators (160 dB stopband), streaming.
//! Port of `decode.py`; the filters equal scipy's to the `dsd-signal` tolerances and the
//! decimation is bit-identical to `resample_poly` given the same taps.

use crate::error::{Error, Result};
use dsd_signal::fir::firwin_lowpass;
use dsd_signal::resample::Decimate;
use dsd_signal::window::Window;

pub const ATTEN_DB: f64 = 160.0;

/// How far the decoder takes down what is above the band it keeps.
///
/// A one-bit stream has strong noise there, and what is left of it folds into the audio band. From DSD256 on that is more than a good
/// modulator leaves in the band itself, so the usual 160 dB are the floor of the figures there; 220 dB are not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StopBand {
    /// [`ATTEN_DB`], with which every published figure was read.
    #[default]
    Db160,
    /// Filters about 1.4 times as long.
    Db220,
}

impl StopBand {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "160" => Ok(StopBand::Db160),
            "220" => Ok(StopBand::Db220),
            _ => Err(Error::Invalid(format!(
                "the stop band of the decoder is 160 or 220 dB, not {s:?}"
            ))),
        }
    }
    pub fn db(self) -> u32 {
        match self {
            StopBand::Db160 => 160,
            StopBand::Db220 => 220,
        }
    }
}

/// The line of a report that names the decoder.
pub(crate) fn decoder_line(stop_band_db: u64) -> String {
    format!("Decoder: the reference decoder with a stop band of {stop_band_db} dB.")
}

pub fn keep_edge(out_rate: u32, passband: f64) -> f64 {
    if out_rate <= 176400 {
        passband
    } else {
        0.4 * out_rate as f64
    }
}

fn ntaps(fs: f64, width_hz: f64, atten: f64) -> usize {
    let n = ((atten - 8.0) / (2.285 * 2.0 * std::f64::consts::PI * width_hz / fs)).ceil() as usize;
    n | 1
}

/// FIR taps of one decimate-by-`q` stage and the stage's output rate.
pub fn decimator(fs_in: u32, q: u32, keep: f64, atten: f64) -> Result<(Vec<f64>, u32)> {
    let fs_out = fs_in / q;
    let stop = fs_out as f64 - keep;
    if stop <= keep {
        return Err(Error::Invalid(
            "keep edge is too high for this output rate".into(),
        ));
    }
    let beta = 0.1102 * (atten - 8.7);
    let taps = firwin_lowpass(
        ntaps(fs_in as f64, stop - keep, atten),
        0.5 * (keep + stop) / (fs_in as f64 / 2.0),
        Window::Kaiser(beta),
    );
    Ok((taps, fs_out))
}

/// The decimation factors from the DSD rate to `out_rate`: 8, then 4, 2 or the rest.
pub fn stage_plan(dsd_rate: u32, out_rate: u32) -> Result<Vec<u32>> {
    let total = dsd_rate / out_rate;
    if total * out_rate != dsd_rate {
        return Err(Error::Invalid("out_rate must divide the DSD rate".into()));
    }
    let mut plan = vec![];
    let mut r = total;
    while r > 1 {
        let q = if r % 8 == 0 {
            8
        } else if r % 4 == 0 {
            4
        } else if r % 2 == 0 {
            2
        } else {
            r
        };
        plan.push(q);
        r /= q;
    }
    Ok(plan)
}

/// DSD bits (+-1, in chunks of `i8`, `n` in all) to PCM at `out_rate` with a flat 0..`passband`
/// response, as a stream of pieces. Memory: a few pieces whatever `n` is.
pub fn decode_stream<'a, I: Iterator<Item = Vec<i8>> + 'a>(
    bits: I,
    n: usize,
    dsd_rate: u32,
    out_rate: u32,
    passband: f64,
) -> Result<Box<dyn Iterator<Item = Vec<f64>> + 'a>> {
    decode_stream_with(bits, n, dsd_rate, out_rate, passband, StopBand::Db160)
}

/// [`decode_stream`] with the stop band `stop_band`.
pub fn decode_stream_with<'a, I: Iterator<Item = Vec<i8>> + 'a>(
    bits: I,
    n: usize,
    dsd_rate: u32,
    out_rate: u32,
    passband: f64,
    stop_band: StopBand,
) -> Result<Box<dyn Iterator<Item = Vec<f64>> + 'a>> {
    decode_stream_f64_with(
        bits.map(|c| c.into_iter().map(|b| b as f64).collect::<Vec<f64>>()),
        n,
        dsd_rate,
        out_rate,
        passband,
        stop_band,
    )
}

/// [`decode_stream`] for samples at the DSD rate that are not +-1 (an ideal sine at the DSD rate).
pub fn decode_stream_f64<'a, I: Iterator<Item = Vec<f64>> + 'a>(
    samples: I,
    n: usize,
    dsd_rate: u32,
    out_rate: u32,
    passband: f64,
) -> Result<Box<dyn Iterator<Item = Vec<f64>> + 'a>> {
    decode_stream_f64_with(samples, n, dsd_rate, out_rate, passband, StopBand::Db160)
}

/// [`decode_stream_f64`] with the stop band `stop_band`.
pub fn decode_stream_f64_with<'a, I: Iterator<Item = Vec<f64>> + 'a>(
    samples: I,
    n: usize,
    dsd_rate: u32,
    out_rate: u32,
    passband: f64,
    stop_band: StopBand,
) -> Result<Box<dyn Iterator<Item = Vec<f64>> + 'a>> {
    let atten = f64::from(stop_band.db());
    let keep = keep_edge(out_rate, passband);
    let mut it: Box<dyn Iterator<Item = Vec<f64>> + 'a> = Box::new(samples);
    let (mut fs, mut len) = (dsd_rate, n);
    for q in stage_plan(dsd_rate, out_rate)? {
        let (taps, fs_out) = decimator(fs, q, keep, atten)?;
        it = Box::new(Decimate::new(it, len, taps, q as usize));
        fs = fs_out;
        len = len.div_ceil(q as usize);
    }
    Ok(it)
}

/// [`decode_stream`] for bits in memory; returns the whole PCM record.
pub fn decode(bits: &[i8], dsd_rate: u32, out_rate: u32, passband: f64) -> Result<Vec<f64>> {
    let step = 1 << 20;
    let chunks = bits.chunks(step).map(|c| c.to_vec());
    Ok(
        decode_stream(chunks, bits.len(), dsd_rate, out_rate, passband)?
            .flatten()
            .collect(),
    )
}

fn gcd_u32(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd_u32(b, a % b)
    }
}

/// Decimate or resample PCM from `fs_in` to `fs_out` with a 160 dB Kaiser low-pass filter
/// (used by class A `multitone` and class C `rate_null` to bring any output rate to 44.1 kHz).
pub fn to_rate(x: &[f64], fs_in: u32, fs_out: u32, passband: f64) -> Result<Vec<f64>> {
    to_rate_with(x, fs_in, fs_out, passband, StopBand::Db160)
}

/// [`to_rate`] with the stop band `stop_band`.
pub fn to_rate_with(
    x: &[f64],
    fs_in: u32,
    fs_out: u32,
    passband: f64,
    stop_band: StopBand,
) -> Result<Vec<f64>> {
    let atten = f64::from(stop_band.db());
    if fs_in == fs_out {
        return Ok(x.to_vec());
    }
    if fs_in % fs_out == 0 {
        let mut y = x.to_vec();
        let mut fs = fs_in;
        let keep = keep_edge(fs_out, passband);
        for q in stage_plan(fs_in, fs_out)? {
            let (taps, next_fs) = decimator(fs, q, keep, atten)?;
            y = dsd_signal::resample::resample_poly(&y, 1, q as usize, &taps);
            fs = next_fs;
        }
        return Ok(y);
    }
    let g = gcd_u32(fs_in, fs_out);
    let (up, down) = ((fs_out / g) as usize, (fs_in / g) as usize);
    let lo_rate = fs_in.min(fs_out) as f64;
    let keep = keep_edge(fs_out, passband).min(0.45 * lo_rate);
    let stop = 0.5 * lo_rate;
    let fs_design = fs_in as f64 * up as f64;
    let width = (stop - keep).max(500.0);
    let n = ((atten - 8.0) / (2.285 * 2.0 * std::f64::consts::PI * width / fs_design)).ceil()
        as usize
        | 1;
    let beta = 0.1102 * (atten - 8.7);
    let taps = firwin_lowpass(
        n,
        0.5 * (keep + stop) / (fs_design / 2.0),
        Window::Kaiser(beta),
    );
    Ok(dsd_signal::resample::resample_poly(x, up, down, &taps))
}

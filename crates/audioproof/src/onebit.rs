//! The impulse response of a DSD to PCM converter without the noise of a DSD stream.
//!
//! A stream is decoded twice: as it is, and with single bits turned round. Everything but the answer to those bits is the same in
//! both outputs, and goes when one is taken from the other. A DSD stream is far too noisy to read a filter through; this
//! difference is not.
//!
//! The bits that are turned round are far apart, and their distances to the samples of the output take every value there is. So the
//! response is read on the grid of the DSD rate, whatever the output rate. Every point of it is read more than once. How far those
//! readings differ is the error, and it holds whatever makes them differ: the word length, dither, or a converter that is not
//! linear.

use crate::control::Control;
use crate::dsd::{DsdFile, DsdWriter, Kind};
use crate::encodefile::encode_to_file;
use crate::error::{Error, Result};
use crate::levels::ref_dbfs;
use crate::signals::sine_piece;
use std::path::Path;

/// Bits between two turned bits, and the length of the response that can be seen, at DSD64: 23 ms.
const SPACING: usize = 1 << 16;
/// The stream under the bits: a 1 kHz tone 40 dB below 0 dB SACD, so that a converter which mutes silence does not mute it.
const UNDER_DB: f64 = -40.0;
/// PCM rate of that tone. Every DSD rate of both families is a multiple of its own.
const TONE_RATES: [u32; 2] = [88_200, 96_000];

/// Bits that are read and written at a time; whole bytes.
const PIECE: usize = 1 << 22;
/// Samples of the tone that are made at a time.
const TONE_PIECE: usize = 1 << 16;

/// Which bits are turned round for one output rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub dsd_rate: u32,
    pub out_rate: u32,
    /// `out_step` output samples last exactly `bits` DSD samples.
    bits: usize,
    out_step: usize,
    spacing: usize,
    /// How often every point of the response is read.
    repeats: usize,
}

impl Plan {
    pub fn new(dsd_rate: u32, out_rate: u32) -> Result<Self> {
        if out_rate == 0 || dsd_rate <= out_rate {
            return Err(Error::Invalid(format!(
                "an output rate of {out_rate} Hz does not fit DSD at {dsd_rate} Hz"
            )));
        }
        let g = gcd(dsd_rate, out_rate);
        let (bits, out_step) = ((dsd_rate / g) as usize, (out_rate / g) as usize);
        if bits > 4096 {
            return Err(Error::Invalid(format!(
                "the output rate of {out_rate} Hz has no short common period with DSD at {dsd_rate} Hz"
            )));
        }
        Ok(Plan {
            dsd_rate,
            out_rate,
            bits,
            out_step,
            // a multiple of `bits`, so that the distances to the output samples take every value
            spacing: (SPACING * (dsd_rate as usize).div_ceil(3_072_000)).next_multiple_of(bits),
            repeats: if bits > 100 { 4 } else { 8.max(64 / bits) },
        })
    }
    /// The turned bits. The first and the last have a whole spacing before and after them.
    fn places(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.bits * self.repeats).map(|j| (j + 1) * self.spacing + j % self.bits)
    }
    pub fn len(&self) -> usize {
        (self.bits * self.repeats + 2) * self.spacing
    }
    pub fn is_empty(&self) -> bool {
        false
    }
    /// Write the two streams: `plain`, and `turned`, which is the same with the bits turned round. The answer is those bits as they
    /// are in `plain`. The tone and both files are made in pieces: the memory does not grow with the length of the streams.
    pub fn write(&self, plain: &Path, turned: &Path, ctl: &dyn Control) -> Result<Vec<i8>> {
        let fs = TONE_RATES
            .into_iter()
            .find(|r| self.dsd_rate % *r == 0)
            .ok_or_else(|| Error::Invalid(format!("{} Hz is no DSD rate", self.dsd_rate)))?;
        let n = self.len().div_ceil((self.dsd_rate / fs) as usize);
        let src = || -> Box<dyn Iterator<Item = Vec<f64>>> {
            Box::new((0..n).step_by(TONE_PIECE).map(move |from| {
                let to = (from + TONE_PIECE).min(n);
                sine_piece(1000.0, ref_dbfs() + UNDER_DB, fs as f64, from..to, 0.0)
            }))
        };
        encode_to_file(&src, n, fs, self.dsd_rate, Kind::Dsf, plain, ctl)?;
        let f = DsdFile::open(plain)?;
        let mut w = DsdWriter::create(turned, Kind::Dsf, 1, self.dsd_rate, f.samples)?;
        let mut places = self.places().peekable();
        let mut was = Vec::with_capacity(self.bits * self.repeats);
        for from in (0..f.samples).step_by(PIECE) {
            if ctl.cancelled() {
                return Err(Error::Cancelled);
            }
            let to = (from + PIECE).min(f.samples);
            let mut b = f.bits(0, from, to)?;
            while let Some(p) = places.next_if(|p| *p < to) {
                was.push(b[p - from]);
                b[p - from] = -b[p - from];
            }
            w.write(&[&b])?;
        }
        w.finish()?;
        Ok(was)
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// An impulse response on the grid of the DSD rate.
pub struct Response {
    /// Cut to the part that stands above the error, with some room; its sum is the gain of the converter at 0 Hz.
    pub h: Vec<f64>,
    pub fs: f64,
    /// Where `h` begins, in DSD samples after the bit.
    pub start: isize,
    /// Error of one value of `h`, as a standard deviation.
    pub error: f64,
}

impl Response {
    pub fn peak(&self) -> f64 {
        self.h.iter().fold(0.0, |m, v| m.max(v.abs()))
    }
    /// Below this level of the peak nothing can be said: four times the error. Minus infinity for zero error.
    pub fn floor_db(&self) -> f64 {
        let peak = self.peak();
        if peak == 0.0 {
            f64::INFINITY
        } else {
            20.0 * (4.0 * self.error / peak).log10()
        }
    }
    /// The same for the frequency response, against the gain at 0 Hz. Minus infinity for zero error.
    pub fn response_floor_db(&self) -> f64 {
        let dc = self.h.iter().sum::<f64>().abs();
        if dc == 0.0 {
            f64::INFINITY
        } else {
            20.0 * (4.0 * self.error * (self.h.len() as f64).sqrt() / dc).log10()
        }
    }
}

/// The response from the two outputs, both at the output rate of the plan. `bits` is the answer of [`Plan::write`], `delay_s` the
/// delay of the converter.
pub fn response(
    plan: &Plan,
    bits: &[i8],
    plain: &[f64],
    turned: &[f64],
    delay_s: f64,
) -> Result<Response> {
    let n = plan.spacing;
    let delay = (delay_s * plan.dsd_rate as f64).round() as isize;
    let from = delay - (n / 2) as isize;
    let have = plain.len().min(turned.len()) as isize;
    // for every point of the grid: mean, sum of the squared distances from it, number
    let mut acc = vec![(0.0f64, 0.0f64, 0u32); n];
    if bits.len() != plan.bits * plan.repeats {
        return Err(Error::Invalid("these bits belong to another plan".into()));
    }
    for (p, bit) in plan.places().zip(bits) {
        let sign = -2.0 * *bit as f64;
        // output sample `s * out_step` lies at DSD sample `s * bits`
        let first = -(-(p as isize + from)).div_euclid(plan.bits as isize); // rounded up
        for s in first.. {
            let k = s * plan.bits as isize - p as isize - from;
            if k >= n as isize {
                break;
            }
            let m = s * plan.out_step as isize;
            if k < 0 || m < 0 || m >= have {
                continue;
            }
            let v = (turned[m as usize] - plain[m as usize]) / sign;
            let a = &mut acc[k as usize];
            let (d, n) = (v - a.0, a.2 + 1);
            let mean = a.0 + d / n as f64;
            *a = (mean, a.1 + d * (v - mean), n);
        }
    }
    if acc.iter().any(|a| (a.2 as usize) < plan.repeats) {
        return Err(Error::Invalid(
            "the output ends before the response to the last bit".into(),
        ));
    }
    // one bit is one of `dsd_rate` samples a second, so the response of the converter sums to its gain as it is
    let h: Vec<f64> = acc.iter().map(|a| a.0).collect();
    // The scatter of the readings, over a part of the grid.
    let scatter = |a: usize, b: usize| {
        let (mut ss, mut free) = (0.0, 0.0);
        for x in &acc[a..=b] {
            ss += x.1;
            free += x.2 as f64 - 1.0;
        }
        (ss / free / plan.repeats as f64).sqrt()
    };
    let within = |error: f64| {
        let above = |v: &f64| v.abs() > 4.0 * error;
        (
            h.iter().position(above).unwrap_or(0),
            h.iter().rposition(above).unwrap_or(n - 1),
        )
    };
    // Where nothing comes through, two roundings without dither are the same, and their difference is exactly zero. Over the whole
    // grid the error would look far smaller than it is in the response, so it is taken there.
    let mut error = scatter(0, n - 1);
    // a value that is not a number would pass every comparison below
    if !error.is_finite() || h.iter().any(|v| !v.is_finite()) {
        return Err(Error::Invalid(
            "the output has values that are not finite, or too large to calculate with".into(),
        ));
    }
    for _ in 0..3 {
        let (a, b) = within(error);
        error = error.max(scatter(a, b));
    }
    let peak = h.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak == 0.0 || peak < 8.0 * error {
        return Err(Error::Invalid(
            "single bits do not come through this converter: its output does not follow them, or changes by itself from run to run"
                .into(),
        ));
    }
    let (a, b) = within(error);
    let room = ((b - a) / 4).max(64);
    let (a, b) = (a.saturating_sub(room), (b + room + 1).min(n));
    Ok(Response {
        h: h[a..b].to_vec(),
        fs: plan.dsd_rate as f64,
        start: from + a as isize,
        error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_error_floor_is_minus_infinity() {
        let r = Response {
            h: vec![1.0],
            fs: 2_822_400.0,
            start: 0,
            error: 0.0,
        };
        assert_eq!(r.floor_db(), f64::NEG_INFINITY);
        assert_eq!(r.response_floor_db(), f64::NEG_INFINITY);
        let zero = Response {
            h: vec![0.0],
            fs: 2_822_400.0,
            start: 0,
            error: 0.0,
        };
        assert_eq!(zero.floor_db(), f64::INFINITY);
        assert_eq!(zero.response_floor_db(), f64::INFINITY);
    }
}

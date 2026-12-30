//! The floor of the reference decoder alone: what it adds to a one-bit stream whose content is known exactly.
//!
//! A block of bits from the reference modulator is repeated without end. A repeated block has a spectrum of single lines, and one
//! Fourier transform of the bits themselves gives each of them, without a filter and without a window. The decoder should give the same
//! lines in the audio band. What differs is its own error, whatever the modulator left there. `docs/known-answers.md` has the figures.

use audioproof::analyse as an;
use audioproof::decode::{decimator, decode_stream_f64_with, StopBand};
use audioproof::modulator::encode;
use dsd_signal::fft::rfft;
use dsd_signal::resample::Decimate;
use std::f64::consts::PI;

/// The rate the decoder writes, the length of the block at that rate, and the periods of the tone in it (1001.3 Hz).
const OUT: u32 = 352_800;
const M: usize = 1 << 16;
const TONE: usize = 186;
const IN: u32 = 88_200;
const DSD64: u32 = 2_822_400;
const DSD1024: u32 = 45_158_400;
const BOTH: [StopBand; 2] = [StopBand::Db160, StopBand::Db220];

/// One block of the bits of a tone at 0 dB SACD, after the start of the modulator. `run` changes the last digits of the input, so
/// that the modulator takes another course.
fn block(rate: u32, run: usize) -> Vec<f64> {
    let period = M / (OUT / IN) as usize;
    let lead = 4096;
    let x: Vec<f64> = (0..period + 2 * lead)
        .map(|k| 0.5 * (2.0 * PI * ((TONE * k) % period) as f64 / period as f64).sin())
        .collect();
    let scale = 1.0 + run as f64 * 1e-12;
    let bits = encode(&x, IN, rate, None, scale).unwrap().0;
    let ratio = (rate / IN) as usize;
    let b = &bits[lead * ratio..(lead + period) * ratio];
    b.iter().map(|&v| f64::from(v)).collect()
}

/// The block between its own end and its own start, so that a filter finds what it would find in the middle of an endless stream.
fn repeated(x: &[f64], pad: usize) -> Vec<f64> {
    [&x[x.len() - pad..], x, &x[..pad]].concat()
}

/// The endless stream of `x` at `rate`, decoded: one block.
fn decoded(x: &[f64], rate: u32, stop_band: StopBand) -> Vec<f64> {
    let q = (rate / OUT) as usize;
    let pad = 1024;
    let all = repeated(x, pad * q);
    let n = all.len();
    let y = decode_stream_f64_with(std::iter::once(all), n, rate, OUT, 20_000.0, stop_band);
    let y: Vec<f64> = y.unwrap().flatten().collect();
    y[pad..pad + M].to_vec()
}

/// The same content at a lower rate, with many bits, through one filter with a stop band of 220 dB.
fn brought_down(x: &[f64], rate: u32, to: u32) -> Vec<f64> {
    let q = rate / to;
    let (taps, _) = decimator(rate, q, 200_000.0, 220.0).unwrap();
    let pad = taps.len().div_ceil(q as usize);
    let all = repeated(x, pad * q as usize);
    let n = all.len();
    let y: Vec<f64> = Decimate::new(std::iter::once(all), n, taps, q as usize)
        .flatten()
        .collect();
    y[pad..pad + x.len() / q as usize].to_vec()
}

/// In dB re the tone, from 20 Hz to 20 kHz without the lines of the tone: the difference between what was decoded and the lines of
/// the stream itself.
fn error(y: &[f64], x: &[f64]) -> f64 {
    let (got, want) = (rfft(y, y.len()), rfft(x, x.len()));
    let scale = y.len() as f64 / x.len() as f64;
    let line = f64::from(OUT) / M as f64;
    let (lo, hi) = ((20.0 / line).ceil() as usize, (20_000.0 / line) as usize);
    let mut error = 0.0;
    for k in (lo..=hi).filter(|k| k.abs_diff(TONE) > 10) {
        let own = want[k] * scale;
        error += (got[k] - own).norm_sqr();
    }
    let tone = (want[TONE] * scale).norm_sqr();
    an::db(error / tone)
}

/// The table of `docs/known-answers.md`: with 160 dB the floor of each rate within 0.5 dB, with 220 dB at least 40 dB below it.
#[test]
fn the_floor_of_the_decoder_alone() {
    let table = [-185.5, -180.4, -178.1, -186.9, -182.0];
    for (k, want) in table.into_iter().enumerate() {
        let rate = DSD64 << k;
        for run in 0..4 {
            let x = block(rate, run);
            let [usual, deep] = BOTH.map(|stop| error(&decoded(&x, rate, stop), &x));
            println!("{rate} Hz, run {run}: 160 dB {usual:.2} dB, 220 dB {deep:.2} dB");
            assert!((usual - want).abs() < 0.5, "{rate}: {usual}, not {want}");
            assert!(deep < -230.0, "{rate}: {deep}");
        }
    }
}

/// One stream of DSD1024, brought down with many bits: with little noise left above the audio band, the decoder adds less than to
/// one bit at the same rate, and its calculation is no limit.
#[test]
fn one_known_stream_is_read_at_every_rate() {
    let x = block(DSD1024, 0);
    for (k, limit) in [-210.0, -205.0, -185.0].into_iter().enumerate() {
        let rate = DSD64 << k;
        let low = brought_down(&x, DSD1024, rate);
        let [usual, deep] = BOTH.map(|stop| error(&decoded(&low, rate, stop), &x));
        println!("DSD1024 at {rate} Hz: 160 dB {usual:.2} dB, 220 dB {deep:.2} dB");
        assert!(usual < limit, "{rate}: {usual}");
        assert!(deep < -230.0, "{rate}: {deep}");
    }
}

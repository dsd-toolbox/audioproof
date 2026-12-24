//! Output word length: what a converter wrote, and what that format alone can hide (port of `outformat.py`).
//!
//! Floating-point output is not limited. For integer PCM of any width below 32 bits, rounding noise
//! adds (LSB^2)/12 over Nyquist (4.77 dB more with TPDF dither).

use crate::error::{Error, Result};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The analysis band of SINAD, THD+N and dynamic range (Hz).
pub const BAND_HZ: f64 = 20000.0;
/// The test tone's RMS (0 dB SACD = -6.02 dBFS, amplitude 0.5).
pub const TONE_RMS: f64 = 0.5 / std::f64::consts::SQRT_2;
/// TPDF dither of two LSB peak to peak adds LSB^2 / 6 to rounding noise of LSB^2 / 12: 4.77 dB.
pub const TPDF_COST_DB: f64 = 4.771212547196624; // 10 * log10(3)

/// Metadata about an audio file written by a converter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub container: String,
    pub kind: String, // "int" or "float"
    pub bits: u16,
    pub rate: u32,
    pub channels: u16,
}

impl AudioFormat {
    pub fn name(&self) -> String {
        let kind = if self.kind == "int" {
            "integer"
        } else {
            &self.kind
        };
        format!("{}-bit {kind}", self.bits)
    }

    pub fn limits_result(&self) -> bool {
        self.kind == "int" && self.bits < 32
    }

    pub fn to_json(&self) -> Value {
        json!({
            "container": self.container,
            "kind": self.kind,
            "bits": self.bits,
            "rate": self.rate,
            "channels": self.channels,
        })
    }
}

/// Inspect a WAV file header and return its format.
pub fn wav_format(path: &Path) -> Result<AudioFormat> {
    wav_format_of(File::open(path)?)
}

/// [`wav_format`] of an open file.
pub fn wav_format_of(mut f: impl Read + Seek) -> Result<AudioFormat> {
    let mut head = [0u8; 12];
    f.read_exact(&mut head)
        .map_err(|_| Error::Format("not a WAV file".into()))?;
    if &head[..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err(Error::Format("not a WAV file".into()));
    }
    loop {
        let mut hdr = [0u8; 8];
        if f.read_exact(&mut hdr).is_err() {
            return Err(Error::Format("WAV: missing fmt chunk".into()));
        }
        let cid = &hdr[..4];
        let size = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as u64;
        if cid == b"fmt " {
            let take = size.min(64) as usize;
            if take < 16 {
                return Err(Error::Format("WAV: short fmt chunk".into()));
            }
            let mut body = vec![0u8; take];
            f.read_exact(&mut body)?;
            let mut tag = u16::from_le_bytes(body[0..2].try_into().unwrap());
            let ch = u16::from_le_bytes(body[2..4].try_into().unwrap());
            let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            let mut bits = u16::from_le_bytes(body[14..16].try_into().unwrap());
            if tag == 0xFFFE && body.len() >= 26 {
                tag = u16::from_le_bytes(body[24..26].try_into().unwrap());
                let valid = u16::from_le_bytes(body[18..20].try_into().unwrap());
                if valid > 0 && valid < bits {
                    bits = valid;
                }
            }
            if rate == 0 {
                return Err(Error::Format("WAV: sample rate 0 in the header".into()));
            }
            return Ok(AudioFormat {
                container: "wav".into(),
                kind: if tag == 3 { "float" } else { "int" }.into(),
                bits,
                rate,
                channels: ch,
            });
        }
        f.seek(SeekFrom::Current((size + (size & 1)) as i64))?;
    }
}

/// Inspect a FLAC file's STREAMINFO block.
pub fn flac_format(path: &Path) -> Result<AudioFormat> {
    flac_format_of(File::open(path)?)
}

/// [`flac_format`] of an open file.
pub fn flac_format_of(mut f: impl Read) -> Result<AudioFormat> {
    let mut head = [0u8; 42];
    f.read_exact(&mut head)
        .map_err(|_| Error::Format("not a FLAC file".into()))?;
    if &head[..4] != b"fLaC" {
        return Err(Error::Format("not a FLAC file".into()));
    }
    let v = u64::from_be_bytes(head[18..26].try_into().unwrap());
    let rate = (v >> 44) as u32;
    let channels = (((v >> 41) & 0x7) + 1) as u16;
    let bits = (((v >> 36) & 0x1F) + 1) as u16;
    Ok(AudioFormat {
        container: "flac".into(),
        kind: "int".into(),
        bits,
        rate,
        channels,
    })
}

pub fn audio_format(path: &Path) -> Result<AudioFormat> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "flac" {
        flac_format(path)
    } else {
        wav_format(path)
    }
}

/// SINAD (dB) allowed by rounding to `bits` integer bits for the 0 dB SACD tone.
pub fn quantisation_sinad_db(
    bits: u16,
    rate: u32,
    band_hz: f64,
    tone_shift_db: f64,
    dithered: bool,
) -> f64 {
    let lsb = 2f64.powi(1 - bits as i32);
    let noise = lsb / 12f64.sqrt() * (band_hz / (rate as f64 / 2.0)).min(1.0).sqrt();
    20.0 * (TONE_RMS / noise).log10() + tone_shift_db - if dithered { TPDF_COST_DB } else { 0.0 }
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round_ties_even() / 10.0
}

/// JSON summary placed in `metrics.output_format`.
pub fn summary(fmt: &AudioFormat, tone_shift_db: f64) -> Value {
    let mut out = json!({
        "container": fmt.container,
        "kind": fmt.kind,
        "bits": fmt.bits,
        "rate": fmt.rate,
        "text": fmt.name(),
    });
    if fmt.kind == "int" {
        let obj = out.as_object_mut().unwrap();
        obj.insert(
            "quantisation_sinad_db".into(),
            json!(round1(quantisation_sinad_db(
                fmt.bits,
                fmt.rate,
                BAND_HZ,
                tone_shift_db,
                false
            ))),
        );
        obj.insert(
            "quantisation_sinad_dithered_db".into(),
            json!(round1(quantisation_sinad_db(
                fmt.bits,
                fmt.rate,
                BAND_HZ,
                tone_shift_db,
                true
            ))),
        );
        obj.insert("tone_shift_db".into(), json!(round1(tone_shift_db)));
    }
    out
}

pub fn bound_text(fmt: &AudioFormat) -> String {
    let hi = quantisation_sinad_db(fmt.bits, fmt.rate, BAND_HZ, 0.0, false);
    let lo = quantisation_sinad_db(fmt.bits, fmt.rate, BAND_HZ, 0.0, true);
    format!("{hi:.1} dB with plain rounding or {lo:.1} dB with TPDF dither")
}

pub fn warning(fmt: &AudioFormat, command: &str) -> Option<String> {
    if !fmt.limits_result() {
        return None;
    }
    let mut msg = format!(
        "the tool wrote {} PCM at {} kHz, which alone limits SINAD to about {} whatever the decoder does, so a figure near that cannot be told from the file format. Ask the tool for floating-point output",
        fmt.name(),
        fmt.rate as f64 / 1000.0,
        bound_text(fmt)
    );
    if command
        .split_whitespace()
        .next()
        .and_then(|w| Path::new(w).file_name())
        .and_then(|s| s.to_str())
        == Some("ffmpeg")
    {
        msg.push_str(" (for ffmpeg, add -c:a pcm_f32le before the output file)");
    }
    msg.push('.');
    Some(msg)
}

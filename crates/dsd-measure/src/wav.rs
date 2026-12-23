// DEDUP: wav reader/writer: also in dsd2pcm's PCM writers and dsd-toolbox-app core engine/convert.rs; to be merged into one shared library after the audit.
//! WAV writer: 16/24/32-bit integer and 32/64-bit float, any channel count.
//! Reading is [`crate::pcm::PcmStream`] (the header through dsd2pcm).

use crate::error::{Error, Result};
use std::path::Path;

/// Sample format for [`write_wav`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subtype {
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
    Float64,
}

impl Subtype {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "pcm16" => Self::Pcm16,
            "pcm24" => Self::Pcm24,
            "pcm32" => Self::Pcm32,
            "float32" => Self::Float32,
            "float64" => Self::Float64,
            _ => return Err(Error::Invalid(format!("unknown subtype {s}"))),
        })
    }
}

/// Write `data[channel][sample]` as WAV, byte for byte what the Python writes.
pub fn write_wav(path: &Path, data: &[Vec<f64>], fs: u32, subtype: Subtype) -> Result<()> {
    let ch = data.len();
    let n = data[0].len();
    let (fmt, bits) = match subtype {
        Subtype::Float32 => (3u16, 32u16),
        Subtype::Float64 => (3, 64),
        Subtype::Pcm16 => (1, 16),
        Subtype::Pcm24 => (1, 24),
        Subtype::Pcm32 => (1, 32),
    };
    let mut raw = Vec::with_capacity(n * ch * bits as usize / 8);
    for i in 0..n {
        for c in data {
            let v = c[i];
            match subtype {
                Subtype::Float32 => raw.extend_from_slice(&(v as f32).to_le_bytes()),
                Subtype::Float64 => raw.extend_from_slice(&v.to_le_bytes()),
                _ => {
                    let scale = (1u64 << (bits - 1)) as f64;
                    let q = (v * scale).round_ties_even().clamp(-scale, scale - 1.0) as i64;
                    match bits {
                        16 => raw.extend_from_slice(&(q as i16).to_le_bytes()),
                        32 => raw.extend_from_slice(&(q as i32).to_le_bytes()),
                        _ => raw.extend_from_slice(&(q as i32).to_le_bytes()[..3]),
                    }
                }
            }
        }
    }
    let block = (ch as u32) * bits as u32 / 8;
    let ext = fmt == 3;
    let mut fmt_body = vec![];
    fmt_body.extend_from_slice(&fmt.to_le_bytes());
    fmt_body.extend_from_slice(&(ch as u16).to_le_bytes());
    fmt_body.extend_from_slice(&fs.to_le_bytes());
    fmt_body.extend_from_slice(&(fs * block).to_le_bytes());
    fmt_body.extend_from_slice(&(block as u16).to_le_bytes());
    fmt_body.extend_from_slice(&bits.to_le_bytes());
    if ext {
        fmt_body.extend_from_slice(&[0, 0]);
    }
    let mut hdr = b"fmt ".to_vec();
    hdr.extend_from_slice(&(fmt_body.len() as u32).to_le_bytes());
    hdr.extend(fmt_body);
    if ext {
        hdr.extend_from_slice(b"fact");
        hdr.extend_from_slice(&4u32.to_le_bytes());
        hdr.extend_from_slice(&(n as u32).to_le_bytes());
    }
    hdr.extend_from_slice(b"data");
    hdr.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((4 + hdr.len() + raw.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend(hdr);
    out.extend(raw);
    std::fs::write(path, out)?;
    Ok(())
}

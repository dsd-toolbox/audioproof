//! Minimal WAV reader and writer; the behaviour of `src/dsd_measure/wavio.py`:
//! 16/24/32-bit integer and 32/64-bit float, any channel count.
use std::path::Path;

use crate::error::{Error, Result};

/// Sample format written by [`write`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subtype {
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
    Float64,
}

/// Decoded audio: `data[c][i]` in -1..1, as f64.
#[derive(Debug, Clone, PartialEq)]
pub struct Wav {
    pub data: Vec<Vec<f64>>,
    pub rate: u32,
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Parse a whole WAV file image.
pub fn parse(buf: &[u8]) -> Result<Wav> {
    if buf.len() < 12 || &buf[..4] != b"RIFF" || &buf[8..12] != b"WAVE" {
        return Err(Error::Format("not a WAV file".into()));
    }
    let mut pos = 12usize;
    let mut fmt: Option<(u16, u16, u32, u16)> = None; // tag, channels, rate, bits
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= buf.len() {
        let cid = &buf[pos..pos + 4];
        let size = le32(buf, pos + 4) as usize;
        let end = (pos + 8 + size).min(buf.len());
        let body = &buf[pos + 8..end];
        if cid == b"fmt " {
            if body.len() < 16 {
                return Err(Error::Truncated(format!("WAV fmt chunk: {} bytes, need 16", body.len())));
            }
            let mut tag = le16(body, 0);
            if tag == 0xFFFE && body.len() >= 26 {
                tag = le16(body, 24); // WAVE_FORMAT_EXTENSIBLE: the sub-format tag
            }
            fmt = Some((tag, le16(body, 2), le32(body, 4), le16(body, 14)));
        } else if cid == b"data" {
            data = Some(body);
        }
        pos += 8 + size + (size & 1);
    }
    let ((tag, ch, rate, bits), data) = match (fmt, data) {
        (Some(f), Some(d)) => (f, d),
        _ => return Err(Error::Format("missing fmt or data chunk".into())),
    };
    if ch < 1 || rate < 1 {
        return Err(Error::Format(format!("not a usable WAV header: {ch} channels, rate {rate}")));
    }
    let ch = ch as usize;
    let width = match (tag, bits) {
        (3, 32) | (1, 32) => 4,
        (3, 64) => 8,
        (1, 16) => 2,
        (1, 24) => 3,
        _ => return Err(Error::Format(format!("unsupported WAV format tag={tag} bits={bits}"))),
    };
    let total = data.len() / width;
    let frames = total / ch;
    let mut out = vec![Vec::with_capacity(frames); ch];
    for i in 0..frames * ch {
        let s = &data[i * width..(i + 1) * width];
        let v = match (tag, bits) {
            (3, 32) => f32::from_le_bytes(s.try_into().unwrap()) as f64,
            (3, 64) => f64::from_le_bytes(s.try_into().unwrap()),
            (1, 16) => i16::from_le_bytes(s.try_into().unwrap()) as f64 / 32768.0,
            (1, 24) => {
                let u = s[0] as i32 | (s[1] as i32) << 8 | (s[2] as i32) << 16;
                (if u & 0x80_0000 != 0 { u - 0x100_0000 } else { u }) as f64 / 8_388_608.0
            }
            _ => i32::from_le_bytes(s.try_into().unwrap()) as f64 / 2_147_483_648.0,
        };
        out[i % ch].push(v);
    }
    Ok(Wav { data: out, rate })
}

pub fn read(path: &Path) -> Result<Wav> {
    parse(&std::fs::read(path)?)
}

/// Encode `data` (one slice per channel, all of the same length) as a WAV file image. Integer formats
/// round half to even and clip, as numpy does; float formats carry the extended fmt chunk and a fact chunk.
pub fn encode(data: &[&[f64]], rate: u32, sub: Subtype) -> Result<Vec<u8>> {
    let ch = data.len();
    if ch == 0 || ch > 0xffff {
        return Err(Error::Argument("1 to 65535 channels".into()));
    }
    let n = data[0].len();
    if data.iter().any(|d| d.len() != n) {
        return Err(Error::Argument("channels differ in length".into()));
    }
    let (tag, bits): (u16, u16) = match sub {
        Subtype::Pcm16 => (1, 16),
        Subtype::Pcm24 => (1, 24),
        Subtype::Pcm32 => (1, 32),
        Subtype::Float32 => (3, 32),
        Subtype::Float64 => (3, 64),
    };
    let width = bits as usize / 8;
    let mut raw = Vec::with_capacity(n * ch * width);
    for i in 0..n {
        for d in data {
            let x = d[i];
            match sub {
                Subtype::Float32 => raw.extend_from_slice(&(x as f32).to_le_bytes()),
                Subtype::Float64 => raw.extend_from_slice(&x.to_le_bytes()),
                _ => {
                    let scale = (1u64 << (bits - 1)) as f64;
                    // NaN becomes 0 (the clamp keeps it, the cast maps it to 0)
                    let q = (x * scale).round_ties_even().clamp(-scale, scale - 1.0) as i64;
                    raw.extend_from_slice(&(q as i32).to_le_bytes()[..width]);
                }
            }
        }
    }
    let block = (ch * width) as u32;
    let ext = tag == 3;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&tag.to_le_bytes());
    fmt.extend_from_slice(&(ch as u16).to_le_bytes());
    fmt.extend_from_slice(&rate.to_le_bytes());
    fmt.extend_from_slice(&rate.wrapping_mul(block).to_le_bytes());
    fmt.extend_from_slice(&(block as u16).to_le_bytes());
    fmt.extend_from_slice(&bits.to_le_bytes());
    if ext {
        fmt.extend_from_slice(&[0, 0]);
    }
    let mut hdr = b"fmt ".to_vec();
    hdr.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    hdr.extend(fmt);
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
    Ok(out)
}

pub fn write(path: &Path, data: &[&[f64]], rate: u32, sub: Subtype) -> Result<()> {
    Ok(std::fs::write(path, encode(data, rate, sub)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_round_trip_and_layout() {
        let l = [0.0, 0.5, -0.25];
        let r = [1.0, -1.0, 0.125];
        let f = encode(&[&l, &r], 44_100, Subtype::Float32).unwrap();
        assert_eq!(&f[..4], b"RIFF");
        assert_eq!(&f[38..42], b"fact");
        let w = parse(&f).unwrap();
        assert_eq!(w.rate, 44_100);
        assert_eq!(w.data, vec![l.to_vec(), r.to_vec()]);
        let f = encode(&[&l], 48_000, Subtype::Float64).unwrap();
        assert_eq!(parse(&f).unwrap().data[0], l.to_vec());
    }

    #[test]
    fn pcm_rounds_half_even_and_clips() {
        // 2.5 / 32768 -> 2 (half to even), 3.5 / 32768 -> 4, +1.0 clips to 32767, -1.0 stays -32768
        let x = [2.5 / 32768.0, 3.5 / 32768.0, 1.0, -1.0];
        let f = encode(&[&x], 44_100, Subtype::Pcm16).unwrap();
        let d = &f[f.len() - 8..];
        let v: Vec<i16> = d.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(v, vec![2, 4, 32767, -32768]);
    }

    #[test]
    fn pcm24_and_pcm32_round_trip() {
        let x = [0.0, 0.5, -0.5, -1.0];
        for sub in [Subtype::Pcm24, Subtype::Pcm32] {
            let w = parse(&encode(&[&x], 96_000, sub).unwrap()).unwrap();
            assert_eq!(w.data[0], x.to_vec());
        }
    }

    #[test]
    fn typed_errors() {
        assert!(matches!(parse(b"nope"), Err(Error::Format(_))));
        assert!(matches!(parse(b"RIFF\0\0\0\0WAVE"), Err(Error::Format(_))));
        let mut f = encode(&[&[0.0f64; 2]], 44_100, Subtype::Pcm16).unwrap();
        f[20] = 9; // unknown format tag
        assert!(matches!(parse(&f), Err(Error::Format(_))));
        assert!(matches!(encode(&[], 1, Subtype::Pcm16), Err(Error::Argument(_))));
    }
}

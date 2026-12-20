//! AIFF / AIFF-C reader; the behaviour of `src/dsd_measure/aiffio.py`: 1 to 32-bit integer PCM
//! (big endian, or little endian as AIFF-C "sowt"), and 32/64-bit float ("fl32", "fl64").
use std::path::Path;

use crate::error::{Error, Result};

/// Far above any real sample rate; keeps hostile headers from overflowing.
const MAX_RATE: f64 = (1u64 << 24) as f64;

/// Decoded audio: `data[c][i]` in -1..1, as f64.
#[derive(Debug, Clone, PartialEq)]
pub struct Aiff {
    pub data: Vec<Vec<f64>>,
    pub rate: u32,
}

fn be16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}
fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

/// An IEEE 754 80-bit extended number, big endian (10 bytes).
fn ext80(b: &[u8]) -> Result<f64> {
    let se = be16(b, 0);
    let mant = u64::from_be_bytes(b[2..10].try_into().unwrap());
    let exp = (se & 0x7fff) as i32;
    if exp == 0 && mant == 0 {
        return Ok(0.0);
    }
    let bad = || Error::Format("bad AIFF sample rate".into());
    if exp == 0x7fff {
        return Err(bad());
    }
    let e = exp - 16383 - 63;
    if e > 64 {
        return Err(bad());
    }
    // mant * 2^e: both factors are exact in f64 range checks below
    let v = (mant as f64) * 2f64.powi(e);
    if !v.is_finite() || v > MAX_RATE {
        return Err(bad());
    }
    Ok(if se & 0x8000 != 0 { -v } else { v })
}

/// Parse a whole AIFF or AIFF-C file image.
pub fn parse(buf: &[u8]) -> Result<Aiff> {
    if buf.len() < 12 || &buf[..4] != b"FORM" || (&buf[8..12] != b"AIFF" && &buf[8..12] != b"AIFC") {
        return Err(Error::Format("not an AIFF file".into()));
    }
    let aifc = &buf[8..12] == b"AIFC";
    let mut pos = 12usize;
    let mut comm: Option<(usize, usize, u16, f64)> = None; // channels, frames, bits, rate
    let mut comp: [u8; 4] = *b"NONE";
    let mut sound: Option<&[u8]> = None;
    while pos + 8 <= buf.len() {
        let cid = &buf[pos..pos + 4];
        let size = be32(buf, pos + 4) as usize;
        let end = (pos + 8).saturating_add(size).min(buf.len());
        let body = &buf[pos + 8..end];
        if cid == b"COMM" {
            if body.len() < 18 || (aifc && body.len() < 22) {
                return Err(Error::Truncated("AIFF COMM chunk".into()));
            }
            comm = Some((be16(body, 0) as usize, be32(body, 2) as usize, be16(body, 6), ext80(&body[8..18])?));
            if aifc {
                comp = body[18..22].try_into().unwrap();
            }
        } else if cid == b"SSND" {
            if body.len() < 8 {
                return Err(Error::Truncated("AIFF SSND chunk".into()));
            }
            let offset = be32(body, 0) as usize;
            sound = Some(body.get(8usize.saturating_add(offset)..).unwrap_or(&[]));
        }
        pos = pos.saturating_add(8).saturating_add(size).saturating_add(size & 1);
    }
    let ((ch, frames, bits, fs), sound) = match (comm, sound) {
        (Some(c), Some(s)) => (c, s),
        _ => return Err(Error::Format("missing COMM or SSND chunk".into())),
    };
    if ch < 1 || fs < 1.0 || bits < 1 {
        return Err(Error::Format(format!("not a usable AIFF header: {ch} channels, rate {fs}, {bits} bits")));
    }
    let x: Vec<f64> = match (&comp, bits) {
        (b"fl32" | b"FL32", 32) => sound
            .chunks_exact(4)
            .map(|s| f32::from_be_bytes(s.try_into().unwrap()) as f64)
            .collect(),
        (b"fl64" | b"FL64", 64) => sound.chunks_exact(8).map(|s| f64::from_be_bytes(s.try_into().unwrap())).collect(),
        (b"NONE" | b"sowt" | b"twos", 1..=32) => {
            let width = (bits as usize + 7) / 8;
            let little = &comp == b"sowt";
            let sign = (1i64 << (8 * width - 1)) as f64;
            sound
                .chunks_exact(width)
                .map(|s| {
                    let mut v = 0i64;
                    for k in 0..width {
                        let byte = if little { s[k] } else { s[width - 1 - k] };
                        v |= (byte as i64) << (8 * k);
                    }
                    if v & (1 << (8 * width - 1)) != 0 {
                        v -= 1 << (8 * width);
                    }
                    v as f64 / sign // samples are left-justified in their container
                })
                .collect()
        }
        _ => {
            return Err(Error::Format(format!(
                "unsupported AIFF format: compression {:?}, {bits} bits",
                String::from_utf8_lossy(&comp)
            )))
        }
    };
    let mut n = x.len() / ch;
    if frames != 0 {
        n = n.min(frames);
    }
    let mut data = vec![Vec::with_capacity(n); ch];
    for i in 0..n * ch {
        data[i % ch].push(x[i]);
    }
    Ok(Aiff { data, rate: fs.round_ties_even() as u32 })
}

pub fn read(path: &Path) -> Result<Aiff> {
    parse(&std::fs::read(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ext(rate: u32) -> [u8; 10] {
        let lz = rate.leading_zeros();
        let exp = 16383 + 31 - lz as u16;
        let mant = (rate as u64) << (32 + lz);
        let mut o = [0u8; 10];
        o[..2].copy_from_slice(&exp.to_be_bytes());
        o[2..].copy_from_slice(&mant.to_be_bytes());
        o
    }

    fn file(form: &[u8; 4], comp: Option<&[u8; 4]>, ch: u16, bits: u16, rate: u32, frames: u32, pcm: &[u8]) -> Vec<u8> {
        let mut comm = Vec::new();
        comm.extend_from_slice(&ch.to_be_bytes());
        comm.extend_from_slice(&frames.to_be_bytes());
        comm.extend_from_slice(&bits.to_be_bytes());
        comm.extend_from_slice(&ext(rate));
        if let Some(c) = comp {
            comm.extend_from_slice(c);
            comm.extend_from_slice(&[0, 0]); // empty pascal string, padded to even
        }
        let mut body = form.to_vec();
        body.extend_from_slice(b"COMM");
        body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
        body.extend(comm);
        body.extend_from_slice(b"SSND");
        body.extend_from_slice(&(pcm.len() as u32 + 8).to_be_bytes());
        body.extend_from_slice(&[0; 8]);
        body.extend_from_slice(pcm);
        if pcm.len() & 1 == 1 {
            body.push(0);
        }
        let mut out = b"FORM".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn ext80_rates() {
        for r in [8000u32, 44_100, 48_000, 96_000, 352_800] {
            assert_eq!(ext80(&ext(r)).unwrap(), r as f64);
        }
        assert_eq!(ext80(&[0; 10]).unwrap(), 0.0);
        assert!(ext80(&[0x7f, 0xff, 0x80, 0, 0, 0, 0, 0, 0, 0]).is_err());
        assert!(ext80(&[0x40, 0x40, 0x80, 0, 0, 0, 0, 0, 0, 0]).is_err()); // 2^65: above the cap
    }

    #[test]
    fn pcm16_big_endian_stereo() {
        // frames: (16384, -32768), (0, 8192)
        let pcm = [0x40, 0x00, 0x80, 0x00, 0x00, 0x00, 0x20, 0x00];
        let a = parse(&file(b"AIFF", None, 2, 16, 44_100, 2, &pcm)).unwrap();
        assert_eq!(a.rate, 44_100);
        assert_eq!(a.data, vec![vec![0.5, 0.0], vec![-1.0, 0.25]]);
    }

    #[test]
    fn sowt_24_bit_and_frame_limit() {
        // little endian 24-bit: 0x400000 = 0.5, 0xC00000 (= -0.5); the third sample lies past `frames`
        let pcm = [0x00, 0x00, 0x40, 0x00, 0x00, 0xC0, 0x01, 0x00, 0x00];
        let a = parse(&file(b"AIFC", Some(b"sowt"), 1, 24, 96_000, 2, &pcm)).unwrap();
        assert_eq!(a.data, vec![vec![0.5, -0.5]]);
    }

    #[test]
    fn float32_aifc() {
        let mut pcm = Vec::new();
        pcm.extend_from_slice(&0.25f32.to_be_bytes());
        pcm.extend_from_slice(&(-0.5f32).to_be_bytes());
        let a = parse(&file(b"AIFC", Some(b"fl32"), 1, 32, 48_000, 2, &pcm)).unwrap();
        assert_eq!(a.data, vec![vec![0.25, -0.5]]);
    }

    #[test]
    fn typed_errors() {
        assert!(matches!(parse(b"nope"), Err(Error::Format(_))));
        assert!(matches!(parse(b"FORM\0\0\0\x04AIFF"), Err(Error::Format(_))));
        let f = file(b"AIFC", Some(b"ima4"), 1, 16, 44_100, 0, &[0, 0]);
        assert!(matches!(parse(&f), Err(Error::Format(_))));
        let f = file(b"AIFF", None, 0, 16, 44_100, 0, &[0, 0]);
        assert!(matches!(parse(&f), Err(Error::Format(_))));
        let mut f = file(b"AIFF", None, 1, 16, 44_100, 0, &[0, 0]);
        f.truncate(12 + 8 + 10); // COMM chunk cut short
        assert!(matches!(parse(&f), Err(Error::Truncated(_))));
    }
}

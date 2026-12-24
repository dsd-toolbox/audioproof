// DEDUP: AIFF reader/writer: also in dsd-toolbox-app core engine/convert.rs (writer) and dsd2pcm 0.3.0 (reader, in progress); to be merged into one shared library.
//! Streaming AIFF / AIFF-C reader: 8 to 32-bit integer PCM (big endian, or little endian `sowt`) and float.
//! The header is walked by seeking; samples are read a piece at a time, never the whole file.

use crate::error::{Error, Result};
use std::io::{Read, Seek, SeekFrom};

fn ext80(b: &[u8]) -> Result<f64> {
    let se = u16::from_be_bytes([b[0], b[1]]);
    let mant = u64::from_be_bytes(b[2..10].try_into().unwrap());
    let exp = (se & 0x7FFF) as i32;
    if exp == 0 && mant == 0 {
        return Ok(0.0);
    }
    if exp == 0x7FFF {
        return Err(Error::Format("bad AIFF sample rate".into()));
    }
    let v = mant as f64 * 2f64.powi(exp - 16383 - 63);
    if !v.is_finite() {
        // a huge exponent overflows to inf (and 0 * inf is NaN): not a sample rate
        return Err(Error::Format("bad AIFF sample rate".into()));
    }
    Ok(if se & 0x8000 != 0 { -v } else { v })
}

#[derive(Clone, Copy)]
enum Enc {
    F32,
    F64,
    Int { width: usize, little: bool },
}

pub struct AiffReader<R> {
    r: R,
    pub channels: usize,
    pub rate: u32,
    pub frames: u64,
    enc: Enc,
    remaining: u64,
    buf: Vec<u8>,
}

impl<R: Read + Seek> AiffReader<R> {
    pub fn new(mut r: R) -> Result<Self> {
        let len = r.seek(SeekFrom::End(0))?;
        r.seek(SeekFrom::Start(0))?;
        let mut hdr = [0u8; 12];
        r.read_exact(&mut hdr)
            .map_err(|_| Error::Format("not an AIFF file".into()))?;
        if &hdr[..4] != b"FORM" || (&hdr[8..12] != b"AIFF" && &hdr[8..12] != b"AIFC") {
            return Err(Error::Format("not an AIFF file".into()));
        }
        let aifc = &hdr[8..12] == b"AIFC";
        let (mut pos, mut comm, mut sound, mut comp) = (12u64, None, None, *b"NONE");
        while pos + 8 <= len {
            r.seek(SeekFrom::Start(pos))?;
            let mut ck = [0u8; 8];
            r.read_exact(&mut ck)?;
            let size = u32::from_be_bytes(ck[4..8].try_into().unwrap()) as u64;
            let body = size.min(len - pos - 8);
            if &ck[..4] == b"COMM" {
                if body < 18 || (aifc && body < 22) {
                    return Err(Error::Format("truncated AIFF COMM chunk".into()));
                }
                let mut b = vec![0u8; body.min(64) as usize];
                r.read_exact(&mut b)?;
                let ch = u16::from_be_bytes([b[0], b[1]]) as usize;
                let frames = u32::from_be_bytes(b[2..6].try_into().unwrap()) as u64;
                let bits = u16::from_be_bytes([b[6], b[7]]) as usize;
                comm = Some((ch, frames, bits, ext80(&b[8..18])?));
                if aifc {
                    comp = b[18..22].try_into().unwrap();
                }
            } else if &ck[..4] == b"SSND" {
                if body < 8 {
                    return Err(Error::Format("truncated AIFF SSND chunk".into()));
                }
                let mut b = [0u8; 8];
                r.read_exact(&mut b)?;
                let off = u32::from_be_bytes(b[..4].try_into().unwrap()) as u64;
                let skip = off.min(body - 8);
                sound = Some((pos + 16 + skip, body - 8 - skip));
            }
            pos += 8 + size + (size & 1);
        }
        let ((ch, frames, bits, fs), (start, bytes)) = match (comm, sound) {
            (Some(c), Some(s)) => (c, s),
            _ => return Err(Error::Format("missing COMM or SSND chunk".into())),
        };
        if ch < 1 || !fs.is_finite() || fs < 1.0 || bits < 1 {
            return Err(Error::Format(format!(
                "not a usable AIFF header: {ch} channels, rate {fs}, {bits} bits"
            )));
        }
        let enc = if (&comp == b"fl32" || &comp == b"FL32") && bits == 32 {
            Enc::F32
        } else if (&comp == b"fl64" || &comp == b"FL64") && bits == 64 {
            Enc::F64
        } else if (&comp == b"NONE" || &comp == b"sowt" || &comp == b"twos") && bits <= 32 {
            Enc::Int {
                width: bits.div_ceil(8),
                little: &comp == b"sowt",
            }
        } else {
            return Err(Error::Format(format!(
                "unsupported AIFF format: compression {:?}, {bits} bits",
                String::from_utf8_lossy(&comp)
            )));
        };
        let width = match enc {
            Enc::F32 => 4,
            Enc::F64 => 8,
            Enc::Int { width, .. } => width,
        } as u64;
        let mut n = bytes / (width * ch as u64);
        if frames > 0 {
            n = n.min(frames);
        }
        r.seek(SeekFrom::Start(start))?;
        Ok(AiffReader {
            r,
            channels: ch,
            rate: fs.round() as u32,
            frames: n,
            enc,
            remaining: n,
            buf: vec![],
        })
    }

    /// Appends up to `max_frames` frames to `out[ch]`; returns the number appended (0 at the end).
    pub fn read_frames(&mut self, max_frames: usize, out: &mut [Vec<f64>]) -> Result<usize> {
        let n = (max_frames as u64).min(self.remaining) as usize;
        if n == 0 {
            return Ok(0);
        }
        let ch = self.channels;
        let width = match self.enc {
            Enc::F32 => 4,
            Enc::F64 => 8,
            Enc::Int { width, .. } => width,
        };
        self.buf.resize(n * ch * width, 0);
        self.r.read_exact(&mut self.buf)?;
        for (i, b) in self.buf.chunks_exact(width).enumerate() {
            let v = match self.enc {
                Enc::F32 => f32::from_be_bytes(b.try_into().unwrap()) as f64,
                Enc::F64 => f64::from_be_bytes(b.try_into().unwrap()),
                Enc::Int { width, little } => {
                    let sign: i64 = 1 << (8 * width - 1);
                    let mut v: i64 = 0;
                    for k in 0..width {
                        let j = if little { k } else { width - 1 - k };
                        v |= (b[j] as i64) << (8 * k);
                    }
                    if v & sign != 0 {
                        v -= sign << 1;
                    }
                    v as f64 / sign as f64
                }
            };
            out[i % ch].push(v);
        }
        self.remaining -= n as u64;
        Ok(n)
    }
}

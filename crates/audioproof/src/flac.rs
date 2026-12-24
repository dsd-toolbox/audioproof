//! A strict FLAC reader: 8 to 24-bit integer PCM, 1 to 8 channels, the whole file in memory.
//!
//! It is the reference of [`crate::verify`]. Frame headers (CRC-8), frames (CRC-16) and the MD5 of the audio in STREAMINFO are
//! checked. Written from the format description (RFC 9639), not from any implementation's code.

use crate::error::{Error, Result};
use md5::{Digest, Md5};

/// Most samples (channels times length) one file may hold: a few bytes can claim a whole block of equal samples.
const MAX_SAMPLES: usize = 1 << 28;

/// Predictors of the fixed subframes, newest sample first.
pub(crate) const FIXED: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];

/// Decoded audio: `data[channel][sample]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Flac {
    pub rate: u32,
    pub bits: u32,
    pub data: Vec<Vec<i32>>,
}

fn bad<T>(what: &str) -> Result<T> {
    Err(Error::Format(format!("FLAC: {what}")))
}

pub(crate) fn crc8(b: &[u8]) -> u8 {
    b.iter().fold(0, |c, x| {
        (0..8).fold(c ^ x, |c: u8, _| {
            if c & 0x80 != 0 {
                (c << 1) ^ 0x07
            } else {
                c << 1
            }
        })
    })
}

const CRC16: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u16) << 8;
        let mut k = 0;
        while k < 8 {
            c = if c & 0x8000 != 0 {
                (c << 1) ^ 0x8005
            } else {
                c << 1
            };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

pub(crate) fn crc16(b: &[u8]) -> u16 {
    b.iter()
        .fold(0, |c, x| (c << 8) ^ CRC16[((c >> 8) as u8 ^ x) as usize])
}

struct Bits<'a> {
    buf: &'a [u8],
    /// In bits.
    pos: usize,
}

impl Bits<'_> {
    /// Up to 32 bits, most significant first.
    fn bits(&mut self, n: u32) -> Result<u32> {
        if n == 0 {
            return Ok(0);
        }
        let end = self.pos + n as usize;
        if end > self.buf.len() * 8 {
            return bad("truncated frame");
        }
        let (a, b) = (self.pos >> 3, end.div_ceil(8));
        let v = self.buf[a..b]
            .iter()
            .fold(0u64, |v, x| (v << 8) | *x as u64);
        self.pos = end;
        Ok(((v >> (b * 8 - end)) & ((1u64 << n) - 1)) as u32)
    }
    fn signed(&mut self, n: u32) -> Result<i64> {
        let v = self.bits(n)? as i64;
        Ok(if n > 0 && v >> (n - 1) != 0 {
            v - (1i64 << n)
        } else {
            v
        })
    }
    /// The number of zeros before the next one.
    fn unary(&mut self) -> Result<u32> {
        let mut n = 0;
        loop {
            let i = self.pos >> 3;
            if i >= self.buf.len() {
                return bad("truncated frame");
            }
            let k = (self.pos & 7) as u32;
            let b = self.buf[i] & (0xFF >> k);
            if b != 0 {
                let z = b.leading_zeros() - k;
                self.pos += z as usize + 1;
                return Ok(n + z);
            }
            n += 8 - k;
            self.pos = (i + 1) << 3;
        }
    }
}

fn residual(br: &mut Bits, block: usize, order: usize, x: &mut Vec<i64>) -> Result<()> {
    let method = br.bits(2)?;
    if method > 1 {
        return bad("unknown residual coding");
    }
    let (width, escape) = if method == 0 { (4, 15) } else { (5, 31) };
    let parts = 1usize << br.bits(4)?;
    if block / parts < order || block % parts != 0 {
        return bad("bad partition order");
    }
    for p in 0..parts {
        let n = block / parts - if p == 0 { order } else { 0 };
        let k = br.bits(width)?;
        if k == escape {
            let raw = br.bits(5)?;
            for _ in 0..n {
                x.push(br.signed(raw)?);
            }
            continue;
        }
        for _ in 0..n {
            let u = ((br.unary()? as u64) << k) | br.bits(k)? as u64;
            x.push((u >> 1) as i64 ^ -((u & 1) as i64));
        }
    }
    Ok(())
}

fn subframe(br: &mut Bits, block: usize, bps: u32) -> Result<Vec<i64>> {
    if br.bits(1)? != 0 {
        return bad("bad subframe header");
    }
    let kind = br.bits(6)? as usize;
    let wasted = if br.bits(1)? != 0 { br.unary()? + 1 } else { 0 };
    if wasted >= bps {
        return bad("bad number of wasted bits");
    }
    let bps = bps - wasted;
    let mut x: Vec<i64> = Vec::with_capacity(block);
    match kind {
        0 => x.resize(block, br.signed(bps)?),
        1 => {
            for _ in 0..block {
                x.push(br.signed(bps)?);
            }
        }
        8..=12 | 32..=63 => {
            let lpc = kind >= 32;
            let order = if lpc { kind - 31 } else { kind - 8 };
            if order > block {
                return bad("bad predictor order");
            }
            for _ in 0..order {
                x.push(br.signed(bps)?);
            }
            let (mut shift, mut coefs) = (0, vec![]);
            if lpc {
                let precision = br.bits(4)? + 1;
                if precision == 16 {
                    return bad("bad coefficient precision");
                }
                shift = br.signed(5)?;
                if shift < 0 {
                    return bad("negative predictor shift");
                }
                for _ in 0..order {
                    coefs.push(br.signed(precision)?);
                }
            } else {
                coefs.extend_from_slice(FIXED[order]);
            }
            residual(br, block, order, &mut x)?;
            for i in order..block {
                let p = coefs.iter().enumerate().fold(0i64, |s, (j, c)| {
                    s.wrapping_add(c.wrapping_mul(x[i - 1 - j]))
                });
                x[i] = x[i].wrapping_add(p >> shift);
            }
        }
        _ => return bad("reserved subframe type"),
    }
    if wasted > 0 {
        x.iter_mut().for_each(|v| *v = v.wrapping_shl(wasted));
    }
    Ok(x)
}

/// Skip the frame or sample number, coded like UTF-8.
fn skip_number(b: &[u8]) -> Result<usize> {
    let n = match b.first() {
        Some(x) if *x < 0x80 => 1,
        Some(x) if (2..=7).contains(&x.leading_ones()) => x.leading_ones() as usize,
        _ => return bad("bad frame number"),
    };
    if b.len() < n || b[1..n].iter().any(|x| x & 0xC0 != 0x80) {
        return bad("bad frame number");
    }
    Ok(n)
}

/// One frame at the start of `b`: its channels, and its length in bytes.
fn frame(b: &[u8], stream_bits: u32) -> Result<(Vec<Vec<i64>>, usize)> {
    if b.len() < 6 || b[0] != 0xFF || b[1] & 0xFC != 0xF8 {
        return bad("lost the frame sync");
    }
    if b[3] & 1 != 0 {
        return bad("bad frame header");
    }
    let mut p = 4 + skip_number(&b[4..])?;
    let block = match b[2] >> 4 {
        1 => 192,
        c @ 2..=5 => 576 << (c - 2),
        6 => {
            p += 1;
            *b.get(p - 1).unwrap_or(&0) as usize + 1
        }
        7 => {
            p += 2;
            let v = b.get(p - 2..p).unwrap_or(&[0, 0]);
            (((v[0] as usize) << 8) | v[1] as usize) + 1
        }
        c @ 8..=15 => 256 << (c - 8),
        _ => return bad("reserved block size"),
    };
    p += match b[2] & 15 {
        12 => 1,
        13 | 14 => 2,
        15 => return bad("bad sample rate"),
        _ => 0,
    };
    if p >= b.len() || crc8(&b[..p]) != b[p] {
        return bad("frame header CRC mismatch");
    }
    p += 1;
    let bps = match (b[3] >> 1) & 7 {
        0 => stream_bits,
        1 => 8,
        2 => 12,
        4 => 16,
        5 => 20,
        6 => 24,
        _ => return bad("unsupported sample size"),
    };
    if bps != stream_bits {
        return bad("the sample size changes inside the stream");
    }
    let code = b[3] >> 4;
    let channels = match code {
        0..=7 => code as usize + 1,
        8..=10 => 2,
        _ => return bad("reserved channel assignment"),
    };
    let mut br = Bits { buf: b, pos: p * 8 };
    let mut ch = Vec::with_capacity(channels);
    for c in 0..channels {
        let side = matches!((code, c), (8, 1) | (9, 0) | (10, 1));
        ch.push(subframe(&mut br, block, bps + side as u32)?);
    }
    let end = br.pos.div_ceil(8);
    if end + 2 > b.len() || crc16(&b[..end]) != u16::from_be_bytes([b[end], b[end + 1]]) {
        return bad("frame CRC mismatch");
    }
    if code >= 8 {
        let (left, right) = ch.split_at_mut(1);
        for (l, r) in left[0].iter_mut().zip(&mut right[0]) {
            match code {
                8 => *r = l.wrapping_sub(*r),
                9 => *l = l.wrapping_add(*r),
                _ => {
                    let (mid, side) = (l.wrapping_shl(1) | (*r & 1), *r);
                    *l = mid.wrapping_add(side) >> 1;
                    *r = mid.wrapping_sub(side) >> 1;
                }
            }
        }
    }
    Ok((ch, end + 2))
}

/// The MD5 that STREAMINFO holds: every sample little-endian in whole bytes, channels interleaved.
pub(crate) fn md5_of(data: &[Vec<i32>], bits: u32) -> [u8; 16] {
    let width = bits.div_ceil(8) as usize;
    let mut h = Md5::new();
    let mut buf = Vec::with_capacity(1 << 16);
    for i in 0..data.first().map_or(0, Vec::len) {
        for c in data {
            buf.extend_from_slice(&c[i].to_le_bytes()[..width]);
        }
        if buf.len() >= (1 << 16) - 64 {
            h.update(&buf);
            buf.clear();
        }
    }
    h.update(&buf);
    h.finalize().into()
}

/// Decode a whole FLAC file.
pub fn read(b: &[u8]) -> Result<Flac> {
    read_limited(b, MAX_SAMPLES)
}

/// [`read`] that refuses a file with more than `max_samples` samples, all channels counted.
pub fn read_limited(b: &[u8], max_samples: usize) -> Result<Flac> {
    if b.get(..4) != Some(b"fLaC") {
        return bad("not a FLAC file");
    }
    let (mut p, mut info) = (4usize, None);
    loop {
        let Some(h) = b.get(p..p + 4) else {
            return bad("truncated metadata");
        };
        let size = u32::from_be_bytes([0, h[1], h[2], h[3]]) as usize;
        let last = h[0] & 0x80 != 0;
        if h[0] & 0x7F == 0 {
            let Some(s) = b.get(p + 4..p + 4 + size).filter(|s| s.len() >= 34) else {
                return bad("truncated STREAMINFO");
            };
            info = Some(s);
        }
        p += 4 + size;
        if last {
            break;
        }
    }
    let Some(s) = info else {
        return bad("no STREAMINFO");
    };
    let v = u64::from_be_bytes(s[10..18].try_into().unwrap());
    let (rate, channels) = ((v >> 44) as u32, ((v >> 41) & 7) as usize + 1);
    let (bits, total) = (((v >> 36) & 31) as u32 + 1, (v & ((1 << 36) - 1)) as usize);
    if rate == 0 || !(4..=24).contains(&bits) {
        return bad("unsupported stream (4 to 24 bits are read)");
    }
    let mut data: Vec<Vec<i32>> = vec![vec![]; channels];
    while p < b.len() {
        let (ch, n) = frame(&b[p..], bits)?;
        if ch.len() != channels {
            return bad("the number of channels changes inside the stream");
        }
        if (data[0].len() + ch[0].len()) * channels > max_samples {
            return bad("too many samples");
        }
        for (d, c) in data.iter_mut().zip(&ch) {
            for &x in c {
                // the stated sample size, not only what fits a variable: a prediction can leave it
                if x >> (bits - 1) != 0 && x >> (bits - 1) != -1 {
                    return bad("a sample is outside the range");
                }
                d.push(x as i32);
            }
        }
        p += n;
    }
    if data[0].is_empty() {
        return bad("no audio");
    }
    if total != 0 && total != data[0].len() {
        return bad("the length differs from STREAMINFO");
    }
    if s[18..34].iter().any(|x| *x != 0) && md5_of(&data, bits) != s[18..34] {
        return bad("the audio does not match the MD5 in STREAMINFO");
    }
    Ok(Flac { rate, bits, data })
}

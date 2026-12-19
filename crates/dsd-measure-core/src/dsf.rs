//! DSF (DSD Stream File) reader and writer; the layout of `src/dsd_measure/dsf.py`.
use std::io::Write;
use std::path::Path;

use crate::error::{Error, Result};
use crate::progress::Progress;

/// Bytes per channel in one block, as the writer lays them out.
pub const BLOCK: usize = 4096;
const HEAD: usize = 28 + 52 + 12;
/// DSD idle pattern (repeating 01101001, LSB first), used to pad the last block.
const IDLE: u8 = 0x69;

/// A DSF file held packed: one bit per sample, bytes in file bit order.
#[derive(Debug, Clone, PartialEq)]
pub struct Dsf {
    /// `channels[c]` holds `ceil(n / 8)` bytes.
    pub channels: Vec<Vec<u8>>,
    /// Samples (bits) per channel.
    pub n: u64,
    pub rate: u32,
    /// True when bit 0 of a byte is the first sample (bits per sample 1 in the header).
    pub lsb_first: bool,
}

impl Dsf {
    /// Sample `i` of channel `c` as +1 / -1.
    pub fn bit(&self, c: usize, i: u64) -> i8 {
        let byte = self.channels[c][(i / 8) as usize];
        let k = (i % 8) as u32;
        let b = if self.lsb_first { (byte >> k) & 1 } else { (byte >> (7 - k)) & 1 };
        b as i8 * 2 - 1
    }
}

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64le(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Parse a whole DSF file image.
pub fn parse(buf: &[u8]) -> Result<Dsf> {
    if buf.len() < 4 || &buf[..4] != b"DSD " {
        return Err(Error::Format("not a DSF file".into()));
    }
    if buf.len() < HEAD {
        return Err(Error::Truncated("DSF header".into()));
    }
    let ch = u32le(buf, 28 + 24) as usize;
    let rate = u32le(buf, 28 + 28);
    let bps = u32le(buf, 28 + 32);
    let mut n = u64le(buf, 28 + 36);
    let block = u32le(buf, 28 + 44) as usize;
    if !(1..=255).contains(&ch) || block < 1 || rate < 1 || !(bps == 1 || bps == 8) {
        return Err(Error::Format(format!(
            "not a usable DSF header: {ch} channels, block size {block}, rate {rate}, {bps} bits per sample"
        )));
    }
    let pos = 28 + 52;
    if &buf[pos..pos + 4] != b"data" {
        return Err(Error::Format("missing data chunk".into()));
    }
    let size = u64le(buf, pos + 4);
    if size < 12 {
        return Err(Error::Format("corrupt DSF data chunk size".into()));
    }
    let avail = (buf.len() - HEAD) as u64;
    let raw = &buf[HEAD..HEAD + (size - 12).min(avail) as usize];
    let per = block * ch;
    let nblocks = raw.len() / per;
    n = n.min(nblocks as u64 * block as u64 * 8);
    let nb = ((n + 7) / 8) as usize;
    let mut channels = vec![vec![0u8; nb]; ch];
    for k in 0..nblocks {
        let lo = k * block;
        if lo >= nb {
            break;
        }
        let hi = (lo + block).min(nb);
        for (c, out) in channels.iter_mut().enumerate() {
            let src = &raw[k * per + c * block..];
            out[lo..hi].copy_from_slice(&src[..hi - lo]);
        }
    }
    Ok(Dsf { channels, n, rate, lsb_first: bps == 1 })
}

pub fn read(path: &Path) -> Result<Dsf> {
    parse(&std::fs::read(path)?)
}

/// Write `bits` (one slice per channel, +1 / -1 as int8, all of the same length) as DSF, LSB first,
/// padded to whole blocks with the idle pattern. Reports progress per group of blocks.
pub fn write<W: Write>(out: &mut W, bits: &[&[i8]], rate: u32, p: &mut Progress) -> Result<()> {
    let ch = bits.len();
    if ch == 0 || ch > 255 {
        return Err(Error::Argument("1 to 255 channels".into()));
    }
    let n = bits[0].len();
    if bits.iter().any(|b| b.len() != n) {
        return Err(Error::Argument("channels differ in length".into()));
    }
    let span = BLOCK * 8;
    let nblocks = (n + span - 1) / span;
    let size = (nblocks * BLOCK * ch) as u64;
    let mut head = Vec::with_capacity(HEAD);
    head.extend_from_slice(b"DSD ");
    head.extend_from_slice(&28u64.to_le_bytes());
    head.extend_from_slice(&(28 + 52 + 12 + size).to_le_bytes());
    head.extend_from_slice(&0u64.to_le_bytes());
    head.extend_from_slice(b"fmt ");
    head.extend_from_slice(&52u64.to_le_bytes());
    for v in [1u32, 0, if ch <= 6 { ch as u32 } else { 7 }, ch as u32, rate, 1] {
        head.extend_from_slice(&v.to_le_bytes());
    }
    head.extend_from_slice(&(n as u64).to_le_bytes());
    head.extend_from_slice(&(BLOCK as u32).to_le_bytes());
    head.extend_from_slice(&[0u8; 4]);
    head.extend_from_slice(b"data");
    head.extend_from_slice(&(12 + size).to_le_bytes());
    out.write_all(&head)?;
    let mut buf = vec![0u8; BLOCK];
    for k in 0..nblocks {
        if k % 256 == 0 {
            p.step((k * span) as u64, n as u64, "write")?;
        }
        for b in bits {
            for (j, byte) in buf.iter_mut().enumerate() {
                let base = k * span + j * 8;
                let mut x = 0u8;
                for bit in 0..8 {
                    let i = base + bit;
                    let set = if i < n { b[i] > 0 } else { (IDLE >> (i % 8)) & 1 == 1 };
                    x |= (set as u8) << bit;
                }
                *byte = x;
            }
            out.write_all(&buf)?;
        }
    }
    p.step(n as u64, n as u64, "write")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(n: usize, seed: usize) -> Vec<i8> {
        (0..n).map(|i| if (i * seed + i / 3) % 5 < 2 { 1 } else { -1 }).collect()
    }

    #[test]
    fn round_trip_stereo() {
        let (l, r) = (bits(40_000, 7), bits(40_000, 11));
        let mut f = Vec::new();
        write(&mut f, &[&l, &r], 2_822_400, &mut Progress::none()).unwrap();
        // 40000 bits = 2 blocks of 32768 bits, 2 channels, 4096 bytes each
        assert_eq!(f.len(), HEAD + 2 * 2 * BLOCK);
        let d = parse(&f).unwrap();
        assert_eq!((d.n, d.rate, d.channels.len()), (40_000, 2_822_400, 2));
        for i in 0..40_000u64 {
            assert_eq!(d.bit(0, i), l[i as usize]);
            assert_eq!(d.bit(1, i), r[i as usize]);
        }
    }

    #[test]
    fn padding_is_the_idle_pattern() {
        let mut f = Vec::new();
        write(&mut f, &[&[1i8; 8]], 2_822_400, &mut Progress::none()).unwrap();
        assert_eq!(f[HEAD], 0xff);
        assert_eq!(f[HEAD + 1], 0x69);
    }

    #[test]
    fn typed_errors() {
        assert!(matches!(parse(b"RIFF"), Err(Error::Format(_))));
        assert!(matches!(parse(b"DSD 1234"), Err(Error::Truncated(_))));
        let mut f = Vec::new();
        write(&mut f, &[&[1i8; 8]], 2_822_400, &mut Progress::none()).unwrap();
        f[28 + 24] = 0; // zero channels
        assert!(matches!(parse(&f), Err(Error::Format(_))));
    }

    #[test]
    fn cancel_stops_the_writer() {
        let t = crate::progress::CancelToken::new();
        t.cancel();
        let r = write(&mut Vec::new(), &[&[1i8; 8]], 1, &mut Progress::with_token(t));
        assert!(matches!(r, Err(Error::Cancelled)));
    }
}

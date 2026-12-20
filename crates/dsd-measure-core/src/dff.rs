//! DFF (DSDIFF, uncompressed) reader and writer; the layout of `write_dff` in `src/dsd_measure/dsf.py`
//! and the reader in `dsdstream.py`. Bytes are MSB first, one byte per channel in turn.
use std::io::Write;
use std::path::Path;

use crate::dsf::Dsf;
use crate::error::{Error, Result};
use crate::progress::Progress;

/// DSD idle pattern (01101001, MSB first), used to pad the last byte.
const IDLE: u8 = 0x69;

fn be32(b: &[u8], at: usize) -> Result<u32> {
    let s = b.get(at..at + 4).ok_or_else(|| Error::Truncated("DFF chunk".into()))?;
    Ok(u32::from_be_bytes(s.try_into().unwrap()))
}
fn be16(b: &[u8], at: usize) -> Result<u16> {
    let s = b.get(at..at + 2).ok_or_else(|| Error::Truncated("DFF chunk".into()))?;
    Ok(u16::from_be_bytes(s.try_into().unwrap()))
}
fn be64(b: &[u8], at: usize) -> Result<u64> {
    let s = b.get(at..at + 8).ok_or_else(|| Error::Truncated("DFF chunk".into()))?;
    Ok(u64::from_be_bytes(s.try_into().unwrap()))
}

/// Parse a whole DFF file image. DST-compressed files are refused with a [`Error::Format`].
pub fn parse(buf: &[u8]) -> Result<Dsf> {
    if buf.len() < 4 || &buf[..4] != b"FRM8" {
        return Err(Error::Format("not a DFF file".into()));
    }
    if buf.len() < 16 {
        return Err(Error::Truncated("DFF header".into()));
    }
    let total = be64(buf, 4)?.saturating_add(12).min(buf.len() as u64) as usize;
    let (mut channels, mut rate, mut cmpr) = (0u16, 0u32, [b'D', b'S', b'D', b' ']);
    let mut data: Option<(usize, usize)> = None;
    let mut pos = 16usize;
    while pos + 12 <= total {
        let cid = &buf[pos..pos + 4];
        let size = usize::try_from(be64(buf, pos + 4)?).unwrap_or(usize::MAX);
        let body = pos + 12;
        if cid == b"PROP" {
            let end = body.saturating_add(size).min(buf.len());
            let mut p = body + 4; // skips the "SND " property type
            while p + 12 <= end {
                let sid = &buf[p..p + 4];
                let ssize = usize::try_from(be64(buf, p + 4)?).unwrap_or(usize::MAX);
                match sid {
                    b"FS  " => rate = be32(buf, p + 12)?,
                    b"CHNL" => channels = be16(buf, p + 12)?,
                    b"CMPR" => cmpr = be32(buf, p + 12)?.to_be_bytes(),
                    _ => {}
                }
                p = p.saturating_add(12).saturating_add(ssize).saturating_add(ssize & 1);
            }
        } else if cid == b"DSD " {
            data = Some((body, size));
        }
        pos = body.saturating_add(size).saturating_add(size & 1);
    }
    if &cmpr != b"DSD " {
        return Err(Error::Format(
            "DFF holds DST-compressed audio; decode it to plain DSD first".into(),
        ));
    }
    let (d0, dsize) = match data {
        Some(d) if channels > 0 && rate > 0 && d.0 <= buf.len() => d,
        _ => return Err(Error::Format("DFF: missing data, channel or rate chunk".into())),
    };
    let ch = channels as usize;
    let avail = dsize.min(buf.len() - d0);
    let nb = avail / ch;
    let raw = &buf[d0..d0 + nb * ch];
    let mut out = vec![vec![0u8; nb]; ch];
    for (i, frame) in raw.chunks_exact(ch).enumerate() {
        for (c, &v) in frame.iter().enumerate() {
            out[c][i] = v;
        }
    }
    Ok(Dsf { channels: out, n: nb as u64 * 8, rate, lsb_first: false })
}

pub fn read(path: &Path) -> Result<Dsf> {
    parse(&std::fs::read(path)?)
}

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + body.len() + 1);
    v.extend_from_slice(id);
    v.extend_from_slice(&(body.len() as u64).to_be_bytes());
    v.extend_from_slice(body);
    if body.len() % 2 == 1 {
        v.push(0);
    }
    v
}

/// Write `bits` (one slice per channel, +1 / -1 as int8, all of the same length) as uncompressed DFF,
/// the last byte padded with the idle pattern.
pub fn write<W: Write>(out: &mut W, bits: &[&[i8]], rate: u32, p: &mut Progress) -> Result<()> {
    let ch = bits.len();
    if ch == 0 || ch > 0xffff {
        return Err(Error::Argument("1 to 65535 channels".into()));
    }
    let n = bits[0].len();
    if bits.iter().any(|b| b.len() != n) {
        return Err(Error::Argument("channels differ in length".into()));
    }
    let nbytes = (n + 7) / 8;
    let dsize = nbytes * ch;
    let mut chnl = (ch as u16).to_be_bytes().to_vec();
    for i in 0..ch {
        match (ch, i) {
            (1, _) | (2, 0) => chnl.extend_from_slice(b"SLFT"),
            (2, _) => chnl.extend_from_slice(b"SRGT"),
            _ => chnl.extend_from_slice(format!("C{i:03}").as_bytes()),
        }
    }
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &rate.to_be_bytes()));
    prop.extend(chunk(b"CHNL", &chnl));
    let mut cmpr = b"DSD ".to_vec();
    cmpr.push(14);
    cmpr.extend_from_slice(b"not compressed\0");
    prop.extend(chunk(b"CMPR", &cmpr));
    let mut head = b"DSD ".to_vec();
    head.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    head.extend(chunk(b"PROP", &prop));
    let form = head.len() as u64 + 12 + dsize as u64 + (dsize % 2) as u64;
    let mut all = b"FRM8".to_vec();
    all.extend_from_slice(&form.to_be_bytes());
    all.extend(head);
    all.extend_from_slice(b"DSD ");
    all.extend_from_slice(&(dsize as u64).to_be_bytes());
    out.write_all(&all)?;
    const GROUP: usize = 1 << 16; // bytes per channel between two progress steps
    let mut buf = Vec::with_capacity(GROUP * ch);
    let mut k = 0;
    while k < nbytes {
        p.step((k * 8) as u64, n as u64, "write")?;
        let hi = (k + GROUP).min(nbytes);
        buf.clear();
        for j in k..hi {
            for b in bits {
                let mut x = 0u8;
                for bit in 0..8 {
                    let i = j * 8 + bit;
                    let set = if i < n { b[i] > 0 } else { (IDLE >> (7 - bit)) & 1 == 1 };
                    x |= (set as u8) << (7 - bit);
                }
                buf.push(x);
            }
        }
        out.write_all(&buf)?;
        k = hi;
    }
    if dsize % 2 == 1 {
        out.write_all(&[0])?;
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
    fn round_trip_stereo_whole_bytes() {
        let (l, r) = (bits(4096, 7), bits(4096, 11));
        let mut f = Vec::new();
        write(&mut f, &[&l, &r], 2_822_400, &mut Progress::none()).unwrap();
        let d = parse(&f).unwrap();
        assert_eq!((d.n, d.rate, d.channels.len(), d.lsb_first), (4096, 2_822_400, 2, false));
        for i in 0..4096u64 {
            assert_eq!(d.bit(0, i), l[i as usize]);
            assert_eq!(d.bit(1, i), r[i as usize]);
        }
    }

    #[test]
    fn partial_byte_is_padded_with_idle() {
        let mut f = Vec::new();
        write(&mut f, &[&[1i8; 4]], 2_822_400, &mut Progress::none()).unwrap();
        let d = parse(&f).unwrap();
        assert_eq!(d.n, 8);
        // first four bits +1 (1111), then the tail of 01101001 from bit 4: 1001
        assert_eq!(d.channels[0][0], 0b1111_1001);
    }

    #[test]
    fn odd_data_size_is_padded() {
        let mut f = Vec::new();
        write(&mut f, &[&[1i8; 8]], 2_822_400, &mut Progress::none()).unwrap();
        let form = u64::from_be_bytes(f[4..12].try_into().unwrap());
        assert_eq!(form as usize + 12, f.len());
        assert_eq!(f.len() % 2, 0);
        assert_eq!(parse(&f).unwrap().n, 8);
    }

    #[test]
    fn typed_errors() {
        assert!(matches!(parse(b"RIFF"), Err(Error::Format(_))));
        assert!(matches!(parse(b"FRM8123"), Err(Error::Truncated(_)) | Err(Error::Format(_))));
        let mut f = Vec::new();
        write(&mut f, &[&[1i8; 8]], 2_822_400, &mut Progress::none()).unwrap();
        let cm = f.windows(4).position(|w| w == b"CMPR").unwrap();
        f[cm + 12..cm + 16].copy_from_slice(b"DST ");
        assert!(matches!(parse(&f), Err(Error::Format(_))));
        assert!(matches!(
            write(&mut Vec::new(), &[&[1i8; 8], &[1i8; 4]], 1, &mut Progress::none()),
            Err(Error::Argument(_))
        ));
    }

    #[test]
    fn truncated_data_is_read_as_far_as_it_goes() {
        let mut f = Vec::new();
        write(&mut f, &[&bits(64, 3), &bits(64, 5)], 2_822_400, &mut Progress::none()).unwrap();
        f.truncate(f.len() - 3);
        let d = parse(&f).unwrap();
        assert_eq!(d.n, 6 * 8); // 13 of 16 bytes left, whole frames of 2
    }

    #[test]
    fn cancel_stops_the_writer() {
        let t = crate::progress::CancelToken::new();
        t.cancel();
        let r = write(&mut Vec::new(), &[&[1i8; 8]], 1, &mut Progress::with_token(t));
        assert!(matches!(r, Err(Error::Cancelled)));
    }
}

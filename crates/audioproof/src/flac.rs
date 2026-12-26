//! A strict FLAC reader: 4 to 32-bit integer PCM, 1 to 8 channels, the whole file in memory.
//!
//! It is the reference of [`crate::verify`]. Frame headers (CRC-8), frames (CRC-16) and the MD5 of the audio in STREAMINFO are
//! checked. [`inspect`] also judges what a file says about itself, for [`crate::verify_encoder`]. Written from the format description (RFC 9639), not from any implementation's code.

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

/// Sample rates of the codes 1 to 11 of a frame header.
const RATES: [u32; 11] = [
    88_200, 176_400, 192_000, 8_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000,
];

/// The speakers of 1 to 8 channels in the order RFC 9639 gives them (section 9.1.3), as the channel masks of a WAV file. The
/// surround channels of 5 and 6 may be at the back or at the side.
pub(crate) const MASKS: [&[u32]; 8] = [
    &[0x4],
    &[0x3],
    &[0x7],
    &[0x33],
    &[0x37, 0x607],
    &[0x3F, 0x60F],
    &[0x70F],
    &[0x63F],
];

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
    /// Up to 33 bits (the side channel of 32-bit audio), most significant first.
    fn wide(&mut self, n: u32) -> Result<u64> {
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
        Ok((v >> (b * 8 - end)) & ((1u64 << n) - 1))
    }
    /// Up to 32 bits.
    fn bits(&mut self, n: u32) -> Result<u32> {
        Ok(self.wide(n)? as u32)
    }
    fn signed(&mut self, n: u32) -> Result<i64> {
        let v = self.wide(n)? as i64;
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

/// What a frame uses of the format: for the rules that a reader does not need.
#[derive(Default)]
struct Used {
    /// Highest order of a linear predictor.
    order: usize,
    /// Highest Rice partition order.
    partition: u32,
    /// A residual that does not fit the 32 bits RFC 9639 allows (section 9.2.7.3).
    wide_residual: bool,
}

fn residual(
    br: &mut Bits,
    block: usize,
    order: usize,
    x: &mut Vec<i64>,
    used: &mut Used,
) -> Result<()> {
    let method = br.bits(2)?;
    if method > 1 {
        return bad("unknown residual coding");
    }
    let (width, escape) = if method == 0 { (4, 15) } else { (5, 31) };
    let partition = br.bits(4)?;
    used.partition = used.partition.max(partition);
    let parts = 1usize << partition;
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

fn subframe(br: &mut Bits, block: usize, bps: u32, used: &mut Used) -> Result<Vec<i64>> {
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
                used.order = used.order.max(order);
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
            residual(br, block, order, &mut x, used)?;
            used.wide_residual |= x[order..]
                .iter()
                .any(|v| v.unsigned_abs() > i32::MAX as u64);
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

/// The frame or sample number, coded like UTF-8, and its length in bytes.
fn coded_number(b: &[u8]) -> Result<(u64, usize)> {
    let (first, n) = match b.first() {
        Some(x) if *x < 0x80 => (*x as u64, 1),
        Some(x) if (2..=7).contains(&x.leading_ones()) => {
            let n = x.leading_ones();
            (*x as u64 & (0x7F >> n), n as usize)
        }
        _ => return bad("bad frame number"),
    };
    if b.len() < n || b[1..n].iter().any(|x| x & 0xC0 != 0x80) {
        return bad("bad frame number");
    }
    let v = b[1..n]
        .iter()
        .fold(first, |v, x| (v << 6) | (x & 0x3F) as u64);
    Ok((v, n))
}

/// What the header of a frame says, and where the frame is.
struct Frame {
    /// The number of its first sample, counted by the reader.
    start: u64,
    /// Bytes from the first frame to this one.
    offset: usize,
    /// In bytes.
    len: usize,
    block: usize,
    variable: bool,
    /// The number of the frame, or of its first sample when the block size is variable.
    number: u64,
    /// `None`: the header leaves it to STREAMINFO.
    rate: Option<u32>,
    states_bits: bool,
    used: Used,
}

/// One frame at the start of `b`, and its channels. The caller fills in where it is.
fn frame(b: &[u8], stream_bits: u32) -> Result<(Vec<Vec<i64>>, Frame)> {
    if b.len() < 6 || b[0] != 0xFF || b[1] & 0xFE != 0xF8 {
        return bad("lost the frame sync");
    }
    if b[3] & 1 != 0 {
        return bad("bad frame header");
    }
    let (number, n) = coded_number(&b[4..])?;
    let mut p = 4 + n;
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
    let at = p;
    p += match b[2] & 15 {
        12 => 1,
        13 | 14 => 2,
        15 => return bad("bad sample rate"),
        _ => 0,
    };
    if p >= b.len() || crc8(&b[..p]) != b[p] {
        return bad("frame header CRC mismatch");
    }
    let rate = match b[2] & 15 {
        0 => None,
        c @ 1..=11 => Some(RATES[c as usize - 1]),
        12 => Some(b[at] as u32 * 1000),
        c => {
            let v = u16::from_be_bytes([b[at], b[at + 1]]) as u32;
            Some(if c == 13 { v } else { v * 10 })
        }
    };
    p += 1;
    let states_bits = (b[3] >> 1) & 7 != 0;
    let bps = match (b[3] >> 1) & 7 {
        0 => stream_bits,
        1 => 8,
        2 => 12,
        4 => 16,
        5 => 20,
        6 => 24,
        7 => 32,
        _ => return bad("reserved sample size"),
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
    let mut used = Used::default();
    for c in 0..channels {
        let side = matches!((code, c), (8, 1) | (9, 0) | (10, 1));
        ch.push(subframe(&mut br, block, bps + side as u32, &mut used)?);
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
    let header = Frame {
        start: 0,
        offset: 0,
        len: end + 2,
        block,
        variable: b[1] & 1 != 0,
        number,
        rate,
        states_bits,
        used,
    };
    Ok((ch, header))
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
    let Parsed { info, audio, .. } = parse(b, max_samples)?;
    if audio.data[0].is_empty() {
        return bad("no audio");
    }
    if info.total != 0 && info.total != audio.data[0].len() as u64 {
        return bad("the length differs from STREAMINFO");
    }
    if info.md5 != [0; 16] && md5_of(&audio.data, audio.bits) != info.md5 {
        return bad("the audio does not match the MD5 in STREAMINFO");
    }
    Ok(audio)
}

/// STREAMINFO without the rate and the sample size, which are in [`Flac`].
struct Info {
    min_block: usize,
    max_block: usize,
    min_frame: usize,
    max_frame: usize,
    total: u64,
    md5: [u8; 16],
}

struct Parsed<'a> {
    info: Info,
    /// Type and content of each metadata block.
    blocks: Vec<(u8, &'a [u8])>,
    frames: Vec<Frame>,
    audio: Flac,
}

/// Every block and frame. The length and the MD5 are left to the caller.
fn parse(b: &[u8], max_samples: usize) -> Result<Parsed<'_>> {
    if b.get(..4) != Some(b"fLaC") {
        return bad("not a FLAC file");
    }
    let (mut p, mut blocks) = (4usize, vec![]);
    loop {
        let Some(h) = b.get(p..p + 4) else {
            return bad("truncated metadata");
        };
        let size = u32::from_be_bytes([0, h[1], h[2], h[3]]) as usize;
        let Some(content) = b.get(p + 4..p + 4 + size) else {
            return bad("truncated metadata");
        };
        blocks.push((h[0] & 0x7F, content));
        p += 4 + size;
        if h[0] & 0x80 != 0 {
            break;
        }
    }
    let Some(&(_, s)) = blocks.iter().rev().find(|x| x.0 == 0) else {
        return bad("no STREAMINFO");
    };
    if s.len() < 34 {
        return bad("truncated STREAMINFO");
    }
    let be = |r: std::ops::Range<usize>| s[r].iter().fold(0, |v, x| (v << 8) | *x as usize);
    let v = u64::from_be_bytes(s[10..18].try_into().unwrap());
    let (rate, channels) = ((v >> 44) as u32, ((v >> 41) & 7) as usize + 1);
    let bits = ((v >> 36) & 31) as u32 + 1;
    let info = Info {
        min_block: be(0..2),
        max_block: be(2..4),
        min_frame: be(4..7),
        max_frame: be(7..10),
        total: v & ((1 << 36) - 1),
        md5: s[18..34].try_into().unwrap(),
    };
    if rate == 0 || bits < 4 {
        return bad("unsupported stream (audio of 4 to 32 bits is read)");
    }
    let mut data: Vec<Vec<i32>> = vec![vec![]; channels];
    let (first, mut frames) = (p, vec![]);
    while p < b.len() {
        let (ch, mut f) = frame(&b[p..], bits)?;
        if ch.len() != channels {
            return bad("the number of channels changes inside the stream");
        }
        if (data[0].len() + ch[0].len()) * channels > max_samples {
            return bad("too many samples");
        }
        (f.start, f.offset) = (data[0].len() as u64, p - first);
        for (d, c) in data.iter_mut().zip(&ch) {
            for &x in c {
                // the stated sample size, not only what fits a variable: a prediction can leave it
                if x >> (bits - 1) != 0 && x >> (bits - 1) != -1 {
                    return bad("a sample is outside the range");
                }
                d.push(x as i32);
            }
        }
        p += f.len;
        frames.push(f);
    }
    Ok(Parsed {
        info,
        blocks,
        frames,
        audio: Flac { rate, bits, data },
    })
}

/// A file that can be read, and what is wrong with it all the same.
pub struct Stream {
    /// May be empty: a file without a sample is a valid one.
    pub audio: Flac,
    /// Where the file breaks RFC 9639 or says something untrue about itself: `md5`, `header`, `frames`, `seek-points` or
    /// `tags`, and a sentence.
    pub faults: Vec<(&'static str, String)>,
    /// The rules of the streamable subset (RFC 9639, section 7) that the file does not keep.
    pub outside_subset: Vec<&'static str>,
    /// Seek points, without placeholders.
    pub seek_points: usize,
    /// `NAME=content`
    pub tags: Vec<String>,
}

/// Read a whole FLAC file and check what it says about itself. An error is a file that cannot be read; a wrong or missing MD5 or
/// length is a fault in the result.
pub fn inspect(b: &[u8]) -> Result<Stream> {
    inspect_limited(b, MAX_SAMPLES)
}

/// [`inspect`] that refuses a file with more than `max_samples` samples, all channels counted.
pub fn inspect_limited(b: &[u8], max_samples: usize) -> Result<Stream> {
    let p = parse(b, max_samples)?;
    let mut faults = info_faults(&p);
    faults.extend(frame_fault(&p).map(|t| ("frames", t)));
    let (mut seek_points, mut tags) = (0, vec![]);
    for (kind, content) in &p.blocks {
        match kind {
            3 => match check_seek_table(content, &p.frames) {
                Ok(n) => seek_points += n,
                Err(t) => faults.push(("seek-points", t)),
            },
            4 => match read_tags(content) {
                Some(t) => tags.extend(t),
                None => faults.push(("tags", "the tags cannot be read".into())),
            },
            127 => faults.push((
                "header",
                "a metadata block of the forbidden type 127".into(),
            )),
            _ => {}
        }
    }
    for (kind, name, what) in [
        (3, "seek-points", "seek table"),
        (4, "tags", "block of tags"),
    ] {
        if p.blocks.iter().filter(|x| x.0 == kind).count() > 1 {
            faults.push((name, format!("more than one {what}")));
        }
    }
    Ok(Stream {
        outside_subset: outside_subset(&p, &tags),
        audio: p.audio,
        faults,
        seek_points,
        tags,
    })
}

fn info_faults(p: &Parsed) -> Vec<(&'static str, String)> {
    let (i, mut out) = (&p.info, vec![]);
    if i.md5 == [0; 16] {
        out.push(("md5", "the header holds no MD5 of the samples".to_string()));
    } else if i.md5 != md5_of(&p.audio.data, p.audio.bits) {
        let t = "the MD5 in the header is not that of the samples in the file";
        out.push(("md5", t.into()));
    }
    let mut header = |t: String| out.push(("header", t));
    let infos: Vec<usize> = (0..p.blocks.len())
        .filter(|&k| p.blocks[k].0 == 0)
        .collect();
    if infos != [0] || p.blocks[0].1.len() != 34 {
        header("STREAMINFO is not the first block, not the only one, or not 34 bytes long".into());
    }
    let n = p.audio.data[0].len() as u64;
    if i.total != n {
        header(format!(
            "the header states {} samples, the file holds {n}",
            i.total
        ));
    }
    let (min, max) = (i.min_block, i.max_block);
    if min < 16 || max < min {
        header(format!("block sizes from {min} to {max} are not allowed"));
    }
    // the last block may be shorter than the smallest
    let whole = &p.frames[..p.frames.len().saturating_sub(1)];
    if p.frames.iter().any(|f| f.block > max) || whole.iter().any(|f| f.block < min) {
        header(format!(
            "a block is outside the stated {min} to {max} samples"
        ));
    }
    let (min, max) = (i.min_frame, i.max_frame);
    let outside = |f: &Frame| (min != 0 && f.len < min) || (max != 0 && f.len > max);
    if p.frames.iter().any(outside) {
        header(format!(
            "a frame is outside the stated {min} to {max} bytes"
        ));
    }
    out
}

/// The first frame whose header does not fit its place in the stream.
fn frame_fault(p: &Parsed) -> Option<String> {
    let first = p.frames.first()?;
    p.frames.iter().enumerate().find_map(|(k, f)| {
        let number = if f.variable { f.start } else { k as u64 };
        let last = k + 1 == p.frames.len();
        if f.variable != first.variable {
            Some(format!(
                "frame {k} changes between fixed and variable block size"
            ))
        } else if f.number != number {
            Some(format!(
                "frame {k} has the number {}, not {number}",
                f.number
            ))
        } else if f.rate.is_some_and(|r| r != p.audio.rate) {
            Some(format!(
                "frame {k} states another sample rate than the header"
            ))
        } else if !f.variable && (f.block > first.block || (f.block < first.block && !last)) {
            Some(format!(
                "frame {k} has another length, but the block size is fixed"
            ))
        } else if f.used.wide_residual {
            Some(format!("frame {k} holds a residual of more than 32 bits"))
        } else {
            None
        }
    })
}

/// The number of seek points, without placeholders.
fn check_seek_table(b: &[u8], frames: &[Frame]) -> std::result::Result<usize, String> {
    if b.len() % 18 != 0 {
        return Err("the seek table is not a whole number of points".into());
    }
    let (mut before, mut n, mut placeholder) = (None, 0, false);
    for (k, point) in b.chunks_exact(18).enumerate() {
        let sample = u64::from_be_bytes(point[..8].try_into().unwrap());
        let offset = u64::from_be_bytes(point[8..16].try_into().unwrap());
        let block = u16::from_be_bytes([point[16], point[17]]) as usize;
        if sample == u64::MAX {
            placeholder = true;
            continue;
        }
        if placeholder || before.is_some_and(|x| x >= sample) {
            return Err(format!("seek point {k} is out of order"));
        }
        before = Some(sample);
        let right = frames
            .binary_search_by_key(&sample, |f| f.start)
            .is_ok_and(|i| frames[i].offset as u64 == offset && frames[i].block == block);
        if !right {
            return Err(format!(
                "seek point {k} (sample {sample}, byte {offset}, {block} samples) fits no frame"
            ));
        }
        n += 1;
    }
    Ok(n)
}

/// A length in four bytes and that many bytes of UTF-8, taken from the front of `b`.
fn text(b: &mut &[u8]) -> Option<String> {
    let all = *b;
    let n = u32::from_le_bytes(all.get(..4)?.try_into().ok()?) as usize;
    let end = n.checked_add(4)?;
    let t = std::str::from_utf8(all.get(4..end)?).ok()?;
    *b = &all[end..];
    Some(t.into())
}

/// The fields of a Vorbis comment, `None` when something in it is not as it has to be.
fn read_tags(mut b: &[u8]) -> Option<Vec<String>> {
    text(&mut b)?; // the name of the program
    let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?);
    b = &b[4..];
    let mut out = vec![];
    for _ in 0..n {
        let t = text(&mut b)?;
        let (name, _) = t.split_once('=')?;
        if !name.bytes().all(|c| (0x20..=0x7E).contains(&c)) {
            return None;
        }
        out.push(t);
    }
    b.is_empty().then_some(out)
}

fn outside_subset(p: &Parsed, tags: &[String]) -> Vec<&'static str> {
    let any = |f: &dyn Fn(&Frame) -> bool| p.frames.iter().any(f);
    let low = p.audio.rate <= 48_000;
    // a mask that names the usual order is not needed, and does no harm
    let usual = MASKS[p.audio.data.len() - 1];
    let mask = tags.iter().any(|t| match t.split_once('=') {
        Some((name, v)) if name.eq_ignore_ascii_case("WAVEFORMATEXTENSIBLE_CHANNEL_MASK") => {
            let hex = v.trim_start_matches("0x").trim_start_matches("0X");
            !u32::from_str_radix(hex, 16).is_ok_and(|m| usual.contains(&m))
        }
        _ => false,
    });
    [
        (
            any(&|f| f.rate.is_none()),
            "a frame does not state the sample rate",
        ),
        (
            any(&|f| !f.states_bits),
            "a frame does not state the sample size",
        ),
        (
            any(&|f| f.block > 16_384),
            "a block has more than 16384 samples",
        ),
        (
            low && any(&|f| f.block > 4608),
            "a block has more than 4608 samples, at 48 kHz or less",
        ),
        (
            low && any(&|f| f.used.order > 12),
            "a predictor has an order above 12, at 48 kHz or less",
        ),
        (
            any(&|f| f.used.partition > 8),
            "a Rice partition order is above 8",
        ),
        (mask, "a tag gives another order of the channels"),
    ]
    .into_iter()
    .filter_map(|(broken, rule)| broken.then_some(rule))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAMINFO: &[u8] = &[0; 34];

    /// Two frames of 4096 and 100 samples, mono, 16 bits, 44.1 kHz, with nothing wrong.
    fn stream() -> Parsed<'static> {
        let frame = |number: u64, block, offset| Frame {
            start: number * 4096,
            offset,
            len: 500,
            block,
            variable: false,
            number,
            rate: Some(44_100),
            states_bits: true,
            used: Used::default(),
        };
        let audio = Flac {
            rate: 44_100,
            bits: 16,
            data: vec![vec![1; 4196]],
        };
        Parsed {
            info: Info {
                min_block: 4096,
                max_block: 4096,
                min_frame: 500,
                max_frame: 500,
                total: 4196,
                md5: md5_of(&audio.data, 16),
            },
            blocks: vec![(0, STREAMINFO)],
            frames: vec![frame(0, 4096, 0), frame(1, 100, 500)],
            audio,
        }
    }

    /// The name of the fault a change makes.
    fn fault(change: impl Fn(&mut Parsed)) -> Option<&'static str> {
        let mut p = stream();
        change(&mut p);
        let frames = frame_fault(&p).map(|_| "frames");
        info_faults(&p).first().map(|f| f.0).or(frames)
    }

    #[test]
    fn an_untrue_header_is_a_fault() {
        assert_eq!(fault(|_| {}), None);
        // unknown frame sizes are allowed, an unknown length or MD5 is not what an encoder should leave behind
        assert_eq!(
            fault(|p| (p.info.min_frame, p.info.max_frame) = (0, 0)),
            None
        );
        assert_eq!(fault(|p| p.info.total = 0), Some("header"));
        assert_eq!(fault(|p| p.info.md5 = [0; 16]), Some("md5"));
        assert_eq!(fault(|p| p.info.md5[3] ^= 1), Some("md5"));
        assert_eq!(fault(|p| p.info.min_frame = 501), Some("header"));
        assert_eq!(fault(|p| p.info.max_frame = 499), Some("header"));
        assert_eq!(fault(|p| p.info.max_block = 4095), Some("header"));
        assert_eq!(fault(|p| p.info.min_block = 15), Some("header"));
        assert_eq!(fault(|p| p.blocks.push((0, STREAMINFO))), Some("header"));
        assert_eq!(
            fault(|p| p.blocks.insert(0, (1, STREAMINFO))),
            Some("header")
        );
    }

    #[test]
    fn a_frame_that_does_not_fit_its_place_is_a_fault() {
        assert_eq!(fault(|p| p.frames[1].number = 2), Some("frames"));
        assert_eq!(fault(|p| p.frames[1].variable = true), Some("frames"));
        assert_eq!(fault(|p| p.frames[1].rate = Some(48_000)), Some("frames"));
        assert_eq!(fault(|p| p.frames[1].rate = None), None);
        assert_eq!(
            fault(|p| p.frames[0].used.wide_residual = true),
            Some("frames")
        );
        // with a variable block size the number is that of the first sample
        let variable = |p: &mut Parsed| p.frames.iter_mut().for_each(|f| f.variable = true);
        assert_eq!(fault(variable), Some("frames"));
        assert_eq!(
            fault(|p| {
                variable(p);
                p.frames[1].number = 4096;
            }),
            None
        );
    }

    #[test]
    fn each_rule_of_the_streamable_subset_is_seen() {
        let broken = |change: &dyn Fn(&mut Parsed), tags: &[&str]| {
            let mut p = stream();
            change(&mut p);
            let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
            outside_subset(&p, &tags).len()
        };
        let low = |p: &mut Parsed| p.audio.rate = 48_000;
        let high = |p: &mut Parsed| p.audio.rate = 96_000;
        assert_eq!(broken(&low, &["TITLE=x"]), 0);
        assert_eq!(broken(&|p| p.frames[1].rate = None, &[]), 1);
        assert_eq!(broken(&|p| p.frames[0].states_bits = false, &[]), 1);
        for (block, order, partition, at_low, at_high) in [
            (4608, 12, 8, 0, 0),
            (4609, 0, 0, 1, 0),
            (16_384, 0, 0, 1, 0),
            (16_385, 0, 0, 2, 1),
            (4096, 13, 0, 1, 0),
            (4096, 0, 9, 1, 1),
        ] {
            let set = |p: &mut Parsed| {
                p.frames[0].block = block;
                (p.frames[0].used.order, p.frames[0].used.partition) = (order, partition);
            };
            let at = |rate: &dyn Fn(&mut Parsed)| {
                broken(
                    &|p| {
                        set(p);
                        rate(p);
                    },
                    &[],
                )
            };
            assert_eq!((at(&low), at(&high)), (at_low, at_high), "{block} {order}");
        }
        // front centre is what one channel is; front left is not
        let mask = |v| format!("waveformatextensible_channel_mask={v}");
        assert_eq!(broken(&low, &[&mask("0x0004")]), 0);
        assert_eq!(broken(&low, &[&mask("0x0001")]), 1);
        assert_eq!(broken(&low, &[&mask("left")]), 1);
    }

    #[test]
    fn seek_points_have_to_fit_a_frame() {
        let frames = stream().frames;
        let table = |points: &[(u64, u64, u16)]| {
            let mut b = vec![];
            for (sample, offset, block) in points {
                b.extend(sample.to_be_bytes());
                b.extend(offset.to_be_bytes());
                b.extend(block.to_be_bytes());
            }
            check_seek_table(&b, &frames).ok()
        };
        let (a, b, none) = ((0, 0, 4096), (4096, 500, 100), (u64::MAX, 7, 7));
        assert_eq!(table(&[]), Some(0));
        assert_eq!(table(&[a, b, none, none]), Some(2));
        assert_eq!(table(&[a, none, b]), None);
        assert_eq!(table(&[b, a]), None);
        assert_eq!(table(&[a, a]), None);
        assert_eq!(table(&[(4095, 500, 100)]), None);
        assert_eq!(table(&[(4096, 499, 100)]), None);
        assert_eq!(table(&[(4096, 500, 4096)]), None);
        assert!(check_seek_table(&[0; 17], &frames).is_err());
    }

    #[test]
    fn tags_are_read_whole_or_not_at_all() {
        let block = |fields: &[&[u8]], count: u32| {
            let mut b = b"\x02\0\0\0me".to_vec();
            b.extend(count.to_le_bytes());
            for f in fields {
                b.extend((f.len() as u32).to_le_bytes());
                b.extend(*f);
            }
            read_tags(&b)
        };
        assert_eq!(block(&[], 0), Some(vec![]));
        let two: [&[u8]; 2] = [b"TITLE=a=b", "ARTIST=\u{e9}".as_bytes()];
        let want = ["TITLE=a=b", "ARTIST=\u{e9}"].map(String::from);
        assert_eq!(block(&two, 2), Some(want.to_vec()));
        assert_eq!(block(&two, 1), None, "bytes are left over");
        assert_eq!(block(&two, 3), None, "a field is missing");
        assert_eq!(block(&[b"no sign"], 1), None);
        assert_eq!(block(&[b"T\xE9=x"], 1), None);
        assert_eq!(block(&[b"T=\xFF"], 1), None);
        assert_eq!(read_tags(&[0xFF; 8]), None);
    }
}

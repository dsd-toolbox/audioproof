// DEDUP: DSF/DFF reader and writer: also in dsd2pcm (dsd2pcm-rs) and the app core's dsf tag reader (dsd-toolbox-app/crates/core/src/engine/tags.rs); to be merged into one shared library after the audit.
//! DSF and DSDIFF (DFF) files: ranged reads that never hold more than the range asked for, and
//! streaming writers. Bits are `i8` +1 / -1 on the way out; nothing here unpacks a whole file.

use crate::control::{Control, NoControl};
use crate::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// DSF block size in bytes per channel.
pub const BLOCK: usize = 4096;
/// The DSD idle pattern used to pad the last byte or block (0x69: 01101001).
const IDLE: u8 = 0x69;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Dsf,
    Dff,
}

/// A DSF or DFF file opened for reading in ranges.
pub struct DsdFile {
    pub path: PathBuf,
    pub kind: Kind,
    pub channels: usize,
    pub rate: u32,
    /// Samples (bits) per channel.
    pub samples: usize,
    /// Samples the header claims (DSF), before limiting to the blocks on disk.
    pub declared_samples: usize,
    /// Payload bytes on disk after the data header.
    pub data_bytes: u64,
    pub data_offset: u64,
    block: usize,
    lsb_first: bool,
    data0: u64,
    file: RefCell<File>,
}

/// True when `len` bytes at `pos` end at or before `limit` (no overflow on hostile sizes).
fn fits(pos: u64, len: u64, limit: u64) -> bool {
    pos.checked_add(len).is_some_and(|e| e <= limit)
}

fn rd<const N: usize>(f: &mut File, off: u64) -> Result<[u8; N]> {
    let mut b = [0u8; N];
    f.seek(SeekFrom::Start(off))?;
    f.read_exact(&mut b).map_err(|_| {
        Error::Format(format!(
            "truncated or corrupt header: need {N} bytes at offset {off}"
        ))
    })?;
    Ok(b)
}

impl DsdFile {
    pub fn open(path: &Path) -> Result<Self> {
        let mut f = File::open(path)?;
        let len = f.metadata()?.len();
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let head: [u8; 4] =
            rd(&mut f, 0).map_err(|_| Error::Format(format!("{name}: not a DSF or DFF file")))?;
        let mut me = DsdFile {
            path: path.to_path_buf(),
            kind: Kind::Dsf,
            channels: 0,
            rate: 0,
            samples: 0,
            declared_samples: 0,
            data_bytes: 0,
            data_offset: 0,
            block: BLOCK,
            lsb_first: true,
            data0: 0,
            file: RefCell::new(f),
        };
        match &head {
            b"DSD " => me.open_dsf(len)?,
            b"FRM8" => me.open_dff(len)?,
            _ => return Err(Error::Format(format!("{name}: not a DSF or DFF file"))),
        }
        Ok(me)
    }

    fn open_dsf(&mut self, len: u64) -> Result<()> {
        let mut f = self.file.borrow_mut();
        let u32at = |f: &mut File, o: u64| -> Result<u32> { Ok(u32::from_le_bytes(rd(f, o)?)) };
        let ch = u32at(&mut f, 28 + 4 + 8 + 4 + 4 + 4)? as usize;
        let rate = u32at(&mut f, 28 + 4 + 8 + 4 + 4 + 4 + 4)?;
        let bps = u32at(&mut f, 28 + 4 + 8 + 4 + 4 + 4 + 4 + 4)?;
        let samples = u64::from_le_bytes(rd(&mut f, 28 + 4 + 8 + 4 + 4 + 4 + 4 + 4 + 4)?) as usize;
        let block = u32at(&mut f, 28 + 4 + 8 + 4 + 4 + 4 + 4 + 4 + 4 + 8)? as usize;
        if !(1..=255).contains(&ch) || block < 1 || rate < 1 || !(bps == 1 || bps == 8) {
            return Err(Error::Format(format!("DSF: not a usable header ({ch} channels, block size {block}, rate {rate}, {bps} bits per sample)")));
        }
        let pos = 28 + 52;
        if &rd::<4>(&mut f, pos)? != b"data" {
            return Err(Error::Format("DSF: missing data chunk".into()));
        }
        let size = u64::from_le_bytes(rd(&mut f, pos + 4)?).saturating_sub(12);
        self.kind = Kind::Dsf;
        self.channels = ch;
        self.rate = rate;
        self.block = block;
        self.lsb_first = bps == 1;
        self.data0 = pos + 12;
        self.data_bytes = size.min(len.saturating_sub(self.data0));
        // like the Python reader: no more samples than the blocks on disk hold
        let nblocks = (self.data_bytes as usize) / (block * ch);
        self.samples = samples.min(nblocks * block * 8);
        self.declared_samples = samples;
        self.data_offset = self.data0;
        Ok(())
    }

    fn open_dff(&mut self, len: u64) -> Result<()> {
        let mut f = self.file.borrow_mut();
        let total = u64::from_be_bytes(rd(&mut f, 4)?).saturating_add(12);
        let (mut pos, mut ch, mut rate, mut cmpr, mut data) = (16u64, 0usize, 0u32, *b"DSD ", None);
        while fits(pos, 12, total.min(len)) {
            let cid: [u8; 4] = rd(&mut f, pos)?;
            let size = u64::from_be_bytes(rd(&mut f, pos + 4)?);
            let body = pos + 12;
            if &cid == b"PROP" {
                let (mut p, end) = (body.saturating_add(4), body.saturating_add(size));
                while fits(p, 12, end) {
                    let sid: [u8; 4] = rd(&mut f, p)?;
                    let ssize = u64::from_be_bytes(rd(&mut f, p + 4)?);
                    match &sid {
                        b"FS  " => rate = u32::from_be_bytes(rd(&mut f, p + 12)?),
                        b"CHNL" => ch = u16::from_be_bytes(rd(&mut f, p + 12)?) as usize,
                        b"CMPR" => cmpr = rd(&mut f, p + 12)?,
                        _ => {}
                    }
                    p = p
                        .saturating_add(12)
                        .saturating_add(ssize)
                        .saturating_add(ssize & 1);
                }
            } else if &cid == b"DSD " {
                data = Some((body, size));
            }
            pos = body.saturating_add(size).saturating_add(size & 1);
        }
        if &cmpr != b"DSD " {
            return Err(Error::Format("DFF holds DST-compressed audio; decode it to plain DSD first (this tool does not read DST)".into()));
        }
        let (d0, dsize) = match data {
            Some(d) if ch > 0 && rate > 0 => d,
            _ => {
                return Err(Error::Format(
                    "DFF: missing data, channel or rate chunk".into(),
                ))
            }
        };
        self.kind = Kind::Dff;
        self.channels = ch;
        self.rate = rate;
        self.data0 = d0;
        self.data_bytes = dsize.min(len.saturating_sub(d0));
        self.samples = self.data_bytes as usize / ch * 8;
        self.declared_samples = ((dsize as usize) / ch).saturating_mul(8);
        self.data_offset = d0;
        self.lsb_first = false;
        Ok(())
    }

    /// The packed bytes `b0..b1` of channel `ch` (bit order as stored in the file).
    fn bytes(&self, ch: usize, b0: usize, b1: usize) -> Result<Vec<u8>> {
        let mut f = self.file.borrow_mut();
        let mut out = Vec::with_capacity(b1 - b0);
        match self.kind {
            Kind::Dsf => {
                let per = self.block;
                let mut b = b0;
                while b < b1 {
                    let blk = b / per;
                    let within = b % per;
                    let take = (per - within).min(b1 - b);
                    f.seek(SeekFrom::Start(
                        self.data0 + ((blk * self.channels + ch) * per + within) as u64,
                    ))?;
                    let start = out.len();
                    out.resize(start + take, 0);
                    f.read_exact(&mut out[start..])?;
                    b += take;
                }
            }
            Kind::Dff => {
                // one byte per channel in turn: read the interleaved span and pick the channel
                let n = b1 - b0;
                let mut buf = vec![0u8; n * self.channels];
                f.seek(SeekFrom::Start(self.data0 + (b0 * self.channels) as u64))?;
                f.read_exact(&mut buf)?;
                out.extend((0..n).map(|i| buf[i * self.channels + ch]));
            }
        }
        Ok(out)
    }

    /// Bits `start..stop` of channel `ch` as +1 / -1 (positions outside the file read as 0: silence is not +-1).
    pub fn bits(&self, ch: usize, start: usize, stop: usize) -> Result<Vec<i8>> {
        let mut out = vec![0i8; stop.saturating_sub(start)];
        let (lo, hi) = (start, stop.min(self.samples));
        if hi <= lo {
            return Ok(out);
        }
        let (b0, b1) = (lo / 8, hi.div_ceil(8));
        let raw = self.bytes(ch, b0, b1)?;
        for i in lo..hi {
            let byte = raw[i / 8 - b0];
            let bit = if self.lsb_first {
                (byte >> (i % 8)) & 1
            } else {
                (byte >> (7 - i % 8)) & 1
            };
            out[i - start] = bit as i8 * 2 - 1;
        }
        Ok(out)
    }

    /// SHA-256 of the file, read in 4 MiB pieces.
    /// The checks of the original `dsdinfo.inspect`: a DSD64..DSD1024 rate, 1 to 8 channels, and a file that holds the
    /// audio its header claims.
    pub fn validate(&self) -> Result<()> {
        let ratio = self.rate / 44100;
        if self.rate % 44100 != 0
            || ![64, 128, 256, 512, 1024].contains(&ratio)
            || !(1..=8).contains(&self.channels)
            || self.declared_samples == 0
        {
            return Err(Error::Format("unsupported or corrupt DSD header".into()));
        }
        let n = self.declared_samples as u64;
        let need = match self.kind {
            Kind::Dsf => (self.channels as u64)
                .saturating_mul(4096)
                .saturating_mul(n.div_ceil(4096 * 8)),
            Kind::Dff => (self.channels as u64).saturating_mul(n.div_ceil(8)),
        };
        if self.kind == Kind::Dsf && self.block != 4096 {
            return Err(Error::Format("unsupported DSF layout".into()));
        }
        let size = self.file.borrow().metadata()?.len();
        if self.data_bytes < need || size.saturating_sub(self.data_offset) < need {
            return Err(Error::Format(
                "the file is shorter than its header says".into(),
            ));
        }
        Ok(())
    }

    pub fn sha256(&self) -> Result<String> {
        sha256_path(&self.path)
    }
}

pub fn sha256_path(path: &Path) -> Result<String> {
    sha256_path_with(path, &NoControl)
}

/// [`sha256_path`] that asks `ctl` for a cancel before every 4 MiB piece: a long file takes seconds.
pub fn sha256_path_with(path: &Path, ctl: &dyn Control) -> Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 22];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if ctl.cancelled() {
            return Err(Error::Cancelled);
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn chunk(cid: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = cid.to_vec();
    v.extend_from_slice(&(body.len() as u64).to_be_bytes());
    v.extend_from_slice(body);
    if body.len() % 2 == 1 {
        v.push(0);
    }
    v
}

fn pack(bits: &[i8], lsb_first: bool, idle_from: usize, nbytes: usize) -> Vec<u8> {
    // bits beyond the end are the idle pattern at their absolute bit position
    let mut out = vec![0u8; nbytes];
    let idle_bit = |i: usize| {
        if lsb_first {
            (IDLE >> (i % 8)) & 1
        } else {
            (IDLE >> (7 - i % 8)) & 1
        }
    };
    for i in 0..nbytes * 8 {
        let b = if i < bits.len() {
            (bits[i] > 0) as u8
        } else {
            idle_bit(idle_from + i)
        };
        if lsb_first {
            out[i / 8] |= b << (i % 8);
        } else {
            out[i / 8] |= b << (7 - i % 8);
        }
    }
    out
}

/// Streaming DSF/DFF writer: feed it equal-length pieces of every channel; it keeps one piece in memory.
pub struct DsdWriter {
    out: BufWriter<File>,
    kind: Kind,
    ch: usize,
    written: usize,
    /// Per channel the bits of the partial last block, DSF only.
    pending: Vec<Vec<i8>>,
    total: usize,
    flushed: usize,
}

impl DsdWriter {
    /// `total` is the number of samples per channel that will be written.
    pub fn create(
        path: &Path,
        kind: Kind,
        channels: usize,
        rate: u32,
        total: usize,
    ) -> Result<Self> {
        let mut out = BufWriter::new(File::create(path)?);
        match kind {
            Kind::Dsf => {
                let pad = (BLOCK * 8 - total % (BLOCK * 8)) % (BLOCK * 8);
                let nblocks = (total + pad) / 8 / BLOCK;
                let size = nblocks * BLOCK * channels;
                out.write_all(b"DSD ")?;
                out.write_all(&28u64.to_le_bytes())?;
                out.write_all(&((28 + 52 + 12 + size) as u64).to_le_bytes())?;
                out.write_all(&0u64.to_le_bytes())?;
                out.write_all(b"fmt ")?;
                out.write_all(&52u64.to_le_bytes())?;
                for v in [
                    1u32,
                    0,
                    if channels <= 6 { channels as u32 } else { 7 },
                    channels as u32,
                    rate,
                    1,
                ] {
                    out.write_all(&v.to_le_bytes())?;
                }
                out.write_all(&(total as u64).to_le_bytes())?;
                out.write_all(&(BLOCK as u32).to_le_bytes())?;
                out.write_all(&[0u8; 4])?;
                out.write_all(b"data")?;
                out.write_all(&((12 + size) as u64).to_le_bytes())?;
            }
            Kind::Dff => {
                let nbytes = total.div_ceil(8);
                let ids: Vec<Vec<u8>> = match channels {
                    1 => vec![b"SLFT".to_vec()],
                    2 => vec![b"SLFT".to_vec(), b"SRGT".to_vec()],
                    n => (0..n).map(|i| format!("C{i:03}").into_bytes()).collect(),
                };
                let mut chnl = (channels as u16).to_be_bytes().to_vec();
                for i in &ids {
                    chnl.extend_from_slice(i);
                }
                let mut prop = b"SND ".to_vec();
                prop.extend(chunk(b"FS  ", &rate.to_be_bytes()));
                prop.extend(chunk(b"CHNL", &chnl));
                let mut cmpr = b"DSD ".to_vec();
                cmpr.push(14);
                cmpr.extend_from_slice(b"not compressed\x00");
                prop.extend(chunk(b"CMPR", &cmpr));
                let mut head = b"DSD ".to_vec();
                head.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
                head.extend(chunk(b"PROP", &prop));
                let data_len = nbytes * channels;
                let body_len = head.len() + 12 + data_len + (data_len & 1);
                out.write_all(b"FRM8")?;
                out.write_all(&(body_len as u64).to_be_bytes())?;
                out.write_all(&head)?;
                out.write_all(b"DSD ")?;
                out.write_all(&(data_len as u64).to_be_bytes())?;
            }
        }
        Ok(DsdWriter {
            out,
            kind,
            ch: channels,
            written: 0,
            pending: vec![vec![]; channels],
            total,
            flushed: 0,
        })
    }

    /// Append `pieces[c]` (all the same length, a multiple of 8 except for the last call) to every channel.
    pub fn write(&mut self, pieces: &[&[i8]]) -> Result<()> {
        assert_eq!(pieces.len(), self.ch);
        let n = pieces[0].len();
        match self.kind {
            Kind::Dff => {
                let nbytes = n.div_ceil(8);
                let packed: Vec<Vec<u8>> = pieces
                    .iter()
                    .map(|p| pack(p, false, self.written, nbytes))
                    .collect();
                let mut buf = Vec::with_capacity(nbytes * self.ch);
                for i in 0..nbytes {
                    for p in &packed {
                        buf.push(p[i]);
                    }
                }
                self.out.write_all(&buf)?;
            }
            Kind::Dsf => {
                for (c, p) in pieces.iter().enumerate() {
                    self.pending[c].extend_from_slice(p);
                }
                self.flush_blocks(false)?;
            }
        }
        self.written += n;
        Ok(())
    }

    fn flush_blocks(&mut self, last: bool) -> Result<()> {
        let bits_per_block = BLOCK * 8;
        loop {
            let have = self.pending[0].len();
            if have == 0 || (have < bits_per_block && !last) {
                break;
            }
            let take = have.min(bits_per_block);
            // absolute position of the first pending bit
            let at = self.flushed;
            for c in 0..self.ch {
                let seg: Vec<i8> = self.pending[c].drain(..take).collect();
                let bytes = pack(&seg, true, at, BLOCK);
                self.out.write_all(&bytes)?;
            }
            self.flushed += take;
            if take < bits_per_block {
                break;
            }
        }
        Ok(())
    }

    /// Write what is left (the padded last block of a DSF, the odd pad byte of a DFF) and flush.
    pub fn finish(mut self) -> Result<()> {
        if self.written != self.total {
            return Err(Error::Invalid(format!(
                "wrote {} samples, announced {}",
                self.written, self.total
            )));
        }
        match self.kind {
            Kind::Dsf => self.flush_blocks(true)?,
            Kind::Dff => {
                if (self.total.div_ceil(8) * self.ch) & 1 == 1 {
                    self.out.write_all(&[0])?;
                }
            }
        }
        self.out.flush()?;
        Ok(())
    }
}

/// Write whole channels in one go (tests and small files); streams in 1 Mibit pieces.
pub fn write_file(path: &Path, kind: Kind, bits: &[Vec<i8>], rate: u32) -> Result<()> {
    let n = bits[0].len();
    let mut w = DsdWriter::create(path, kind, bits.len(), rate, n)?;
    let step = 1 << 20;
    let mut s = 0;
    while s < n {
        let e = (s + step).min(n);
        let pieces: Vec<&[i8]> = bits.iter().map(|b| &b[s..e]).collect();
        w.write(&pieces)?;
        s = e;
    }
    w.finish()
}

/// Copy `src` to `dst` as `kind`, bit-exactly, a 4 Mibit piece at a time.
pub fn convert(src: &Path, dst: &Path, kind: Kind) -> Result<()> {
    let f = DsdFile::open(src)?;
    let mut w = DsdWriter::create(dst, kind, f.channels, f.rate, f.samples)?;
    let step = 1 << 22;
    let mut s = 0;
    while s < f.samples {
        let e = (s + step).min(f.samples);
        let v: Vec<Vec<i8>> = (0..f.channels)
            .map(|c| f.bits(c, s, e))
            .collect::<Result<_>>()?;
        let pieces: Vec<&[i8]> = v.iter().map(|b| b.as_slice()).collect();
        w.write(&pieces)?;
        s = e;
    }
    w.finish()
}

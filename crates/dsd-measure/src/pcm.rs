//! Streaming PCM files (WAV through `dsd2pcm::wav`, AIFF through [`crate::aiff::AiffReader`]):
//! frames come a piece at a time as f64 in -1..1, so memory does not depend on the file's length.
//!
//! A float WAV with a NaN or infinite sample is refused when that sample is read. `dsd2pcm` would
//! give 0 for it, so it parses the header only, and the sample bytes are read and checked here.

use crate::aiff::AiffReader;
use crate::error::{Error, Result};
use dsd2pcm::io::PcmRead;
use dsd2pcm::wav::{decode, WavFormat, WavReader, MAX_CHUNK};
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

pub trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

/// The samples of a WAV file; `r` stands at the first unread frame.
struct WavSamples {
    r: Box<dyn Source>,
    format: WavFormat,
    channels: usize,
    frames: u64,
    /// Frames read so far.
    done: u64,
    bytes: Vec<u8>,
    samples: Vec<f64>,
}

impl WavSamples {
    fn read_frames(&mut self, max_frames: usize, out: &mut [Vec<f64>]) -> Result<usize> {
        let ch = self.channels;
        if out.len() != ch {
            return Err(Error::Invalid("output channel count mismatch".into()));
        }
        let n = (max_frames.clamp(1, MAX_CHUNK) as u64).min(self.frames - self.done) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.bytes.resize(n * ch * self.format.bytes(), 0);
        self.r.read_exact(&mut self.bytes)?;
        if let Some((i, v)) = first_nonfinite(self.format, &self.bytes) {
            // the names Python prints, so that both tools give the same message
            let v = match (v.is_nan(), v > 0.0) {
                (true, _) => "nan",
                (_, true) => "inf",
                _ => "-inf",
            };
            return Err(Error::Format(format!(
                "WAV data holds {v} at sample {}, channel {}: not a finite number",
                self.done + (i / ch) as u64,
                i % ch
            )));
        }
        self.samples.clear();
        decode(self.format, &self.bytes, &mut self.samples);
        for (c, o) in out.iter_mut().enumerate() {
            o.extend(self.samples.iter().skip(c).step_by(ch));
        }
        self.done += n as u64;
        Ok(n)
    }
}

/// Index and value of the first NaN or infinite sample; integer formats have none.
fn first_nonfinite(format: WavFormat, bytes: &[u8]) -> Option<(usize, f64)> {
    let bad = |(_, v): &(usize, f64)| !v.is_finite();
    match format {
        WavFormat::F32 => bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64)
            .enumerate()
            .find(bad),
        WavFormat::F64 => bytes
            .chunks_exact(8)
            .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
            .enumerate()
            .find(bad),
        _ => None,
    }
}

enum Inner {
    Wav(Box<WavSamples>),
    Aiff(Box<AiffReader<Box<dyn Source>>>),
}

pub struct PcmStream {
    inner: Inner,
    pub channels: usize,
    pub rate: u32,
    /// Frames per channel.
    pub frames: u64,
    pub format: &'static str,
}

impl PcmStream {
    /// Opens a WAV or AIFF file (the header decides, not the extension).
    pub fn open(path: &Path) -> Result<Self> {
        let f = File::open(path)?;
        Self::new(Box::new(BufReader::with_capacity(1 << 20, f)))
    }

    pub fn new(mut r: Box<dyn Source>) -> Result<Self> {
        let mut magic = [0u8; 12];
        let got = r.read(&mut magic)?;
        r.rewind()?;
        if got >= 12 && &magic[..4] == b"FORM" {
            let a = AiffReader::new(r)?;
            Ok(PcmStream {
                channels: a.channels,
                rate: a.rate,
                frames: a.frames,
                format: "AIFF",
                inner: Inner::Aiff(Box::new(a)),
            })
        } else {
            // the header reader leaves `r` at the first sample
            let w = WavReader::new(&mut r).map_err(|e| Error::Format(e.to_string()))?;
            let (i, format) = (w.info(), w.format());
            Ok(PcmStream {
                channels: i.channels as usize,
                rate: i.sample_rate,
                frames: i.frames,
                format: "WAV",
                inner: Inner::Wav(Box::new(WavSamples {
                    r,
                    format,
                    channels: i.channels as usize,
                    frames: i.frames,
                    done: 0,
                    bytes: vec![],
                    samples: vec![],
                })),
            })
        }
    }

    /// Appends up to `max_frames` frames to `out[ch]`; 0 at the end.
    pub fn read_frames(&mut self, max_frames: usize, out: &mut [Vec<f64>]) -> Result<usize> {
        match &mut self.inner {
            Inner::Wav(w) => w.read_frames(max_frames, out),
            Inner::Aiff(a) => a.read_frames(max_frames, out),
        }
    }

    /// The whole file (tests and small files only: memory grows with the length).
    pub fn read_all(mut self) -> Result<(Vec<Vec<f64>>, u32)> {
        let mut out = vec![Vec::new(); self.channels];
        while self.read_frames(1 << 16, &mut out)? > 0 {}
        Ok((out, self.rate))
    }
}

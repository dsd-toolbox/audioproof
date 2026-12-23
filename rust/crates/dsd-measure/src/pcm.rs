//! Streaming PCM files (WAV through `dsd2pcm::wav::WavReader`, AIFF through [`crate::aiff::AiffReader`]):
//! frames come a piece at a time as f64 in -1..1, so memory does not depend on the file's length.

use crate::aiff::AiffReader;
use crate::error::{Error, Result};
use dsd2pcm::io::PcmRead;
use dsd2pcm::wav::WavReader;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

pub trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

enum Inner {
    Wav(Box<WavReader<Box<dyn Source>>>),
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
            let w = WavReader::new(r).map_err(|e| Error::Format(e.to_string()))?;
            let i = w.info();
            Ok(PcmStream {
                channels: i.channels as usize,
                rate: i.sample_rate,
                frames: i.frames,
                format: "WAV",
                inner: Inner::Wav(Box::new(w)),
            })
        }
    }

    /// Appends up to `max_frames` frames to `out[ch]`; 0 at the end.
    pub fn read_frames(&mut self, max_frames: usize, out: &mut [Vec<f64>]) -> Result<usize> {
        match &mut self.inner {
            Inner::Wav(w) => w
                .read_frames(max_frames, out)
                .map_err(|e| Error::Format(e.to_string())),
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

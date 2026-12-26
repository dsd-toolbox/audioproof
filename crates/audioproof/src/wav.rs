// DEDUP: wav reader/writer: also in dsd2pcm's PCM writers and dsd-toolbox-app core engine/convert.rs; to be merged into one shared library after the audit.
//! WAV writer: 16/24/32-bit integer and 32/64-bit float, any channel count.
//! Reading is [`crate::pcm::PcmStream`] (the header through dsd2pcm).

use crate::error::{Error, Result};
use std::io::Write;
use std::path::Path;

/// Sample format for [`write_wav`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Subtype {
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
    Float64,
}

impl Subtype {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "pcm16" => Self::Pcm16,
            "pcm24" => Self::Pcm24,
            "pcm32" => Self::Pcm32,
            "float32" => Self::Float32,
            "float64" => Self::Float64,
            _ => return Err(Error::Invalid(format!("unknown subtype {s}"))),
        })
    }
    /// The name [`Self::parse`] reads.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pcm16 => "pcm16",
            Self::Pcm24 => "pcm24",
            Self::Pcm32 => "pcm32",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
        }
    }
}

/// The header of a WAV file with `frames` samples in each of `ch` channels, up to and with the size of the data.
/// An error when a size does not fit its field: RIFF counts bytes in 32 bits.
fn header(ch: usize, frames: usize, fs: u32, fmt: u16, bits: u16) -> Result<Vec<u8>> {
    let too_big = |what: &str| Error::Invalid(format!("a WAV file cannot hold {what}"));
    let channels = u16::try_from(ch).map_err(|_| too_big("that many channels"))?;
    let block = u16::try_from(ch as u64 * u64::from(bits) / 8)
        .map_err(|_| too_big("that many channels"))?;
    let per_second = fs
        .checked_mul(u32::from(block))
        .ok_or_else(|| too_big("that many bytes per second"))?;
    let mut hdr = b"WAVEfmt ".to_vec();
    let float = fmt == 3;
    hdr.extend_from_slice(&(if float { 18u32 } else { 16 }).to_le_bytes());
    hdr.extend_from_slice(&fmt.to_le_bytes());
    hdr.extend_from_slice(&channels.to_le_bytes());
    hdr.extend_from_slice(&fs.to_le_bytes());
    hdr.extend_from_slice(&per_second.to_le_bytes());
    hdr.extend_from_slice(&block.to_le_bytes());
    hdr.extend_from_slice(&bits.to_le_bytes());
    let bytes = frames as u64 * u64::from(block);
    let riff = u32::try_from(hdr.len() as u64 + if float { 14 } else { 0 } + 8 + bytes)
        .map_err(|_| too_big("4 GiB or more"))?;
    if float {
        hdr.extend_from_slice(&[0, 0]);
        hdr.extend_from_slice(b"fact");
        hdr.extend_from_slice(&4u32.to_le_bytes());
        hdr.extend_from_slice(&(frames as u32).to_le_bytes());
    }
    hdr.extend_from_slice(b"data");
    hdr.extend_from_slice(&(bytes as u32).to_le_bytes());
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&riff.to_le_bytes());
    out.extend(hdr);
    Ok(out)
}

/// Write `data[channel][sample]` as WAV, byte for byte what the Python writes.
///
/// The file appears under its name only when it is complete: it is written beside it first. Data without a channel, channels of
/// different lengths and more than 4 GiB are errors, and then nothing is written.
pub fn write_wav(path: &Path, data: &[Vec<f64>], fs: u32, subtype: Subtype) -> Result<()> {
    let ch = data.len();
    let n = match data.first() {
        Some(c) => c.len(),
        None => return Err(Error::Invalid("no channel to write".into())),
    };
    if data.iter().any(|c| c.len() != n) {
        return Err(Error::Invalid("the channels differ in length".into()));
    }
    let (fmt, bits) = match subtype {
        Subtype::Float32 => (3u16, 32u16),
        Subtype::Float64 => (3, 64),
        Subtype::Pcm16 => (1, 16),
        Subtype::Pcm24 => (1, 24),
        Subtype::Pcm32 => (1, 32),
    };
    let hdr = header(ch, n, fs, fmt, bits)?;
    let mut raw = Vec::with_capacity(n * ch * bits as usize / 8);
    for i in 0..n {
        for c in data {
            let v = c[i];
            match subtype {
                Subtype::Float32 => raw.extend_from_slice(&(v as f32).to_le_bytes()),
                Subtype::Float64 => raw.extend_from_slice(&v.to_le_bytes()),
                _ => {
                    let scale = (1u64 << (bits - 1)) as f64;
                    let q = (v * scale).round_ties_even().clamp(-scale, scale - 1.0) as i64;
                    match bits {
                        16 => raw.extend_from_slice(&(q as i16).to_le_bytes()),
                        32 => raw.extend_from_slice(&(q as i32).to_le_bytes()),
                        _ => raw.extend_from_slice(&(q as i32).to_le_bytes()[..3]),
                    }
                }
            }
        }
    }
    // something that is no plain file, such as a pipe, cannot be replaced: it is written to directly
    if path.metadata().is_ok_and(|m| !m.is_file()) {
        let mut f = std::fs::OpenOptions::new().write(true).open(path)?;
        f.write_all(&hdr)?;
        f.write_all(&raw)?;
        return Ok(());
    }
    let folder = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut b = tempfile::Builder::new();
    #[cfg(unix)]
    {
        // the rights any new file gets, not the private ones of a temporary file
        use std::os::unix::fs::PermissionsExt;
        b.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let mut f = b.prefix(".wav-").tempfile_in(folder)?;
    f.write_all(&hdr)?;
    f.write_all(&raw)?;
    f.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_that_do_not_fit_are_errors() {
        // 4 GiB is counted without making the data: the last size that fits, and the first that does not
        let most = (u32::MAX as usize - 36) / 4;
        assert!(header(1, most, 44_100, 1, 32).is_ok());
        assert!(header(1, most + 1, 44_100, 1, 32).is_err());
        assert!(header(1, usize::MAX / 16, 44_100, 3, 64).is_err());
        assert!(header(70_000, 1, 44_100, 1, 16).is_err());
        assert!(header(20_000, 1, 44_100, 1, 32).is_err());
        assert!(header(2, 1, u32::MAX, 1, 16).is_err());
    }

    #[test]
    fn bad_data_is_an_error_and_leaves_the_file_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        write_wav(&p, &[vec![0.5; 3]], 44_100, Subtype::Pcm16).unwrap();
        let before = std::fs::read(&p).unwrap();
        assert!(write_wav(&p, &[], 44_100, Subtype::Pcm16).is_err());
        assert!(write_wav(&p, &[vec![0.0; 3], vec![0.0; 2]], 44_100, Subtype::Pcm16).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), before);
        // a new version replaces it, and no temporary file stays
        write_wav(&p, &[vec![0.25; 5]], 44_100, Subtype::Pcm16).unwrap();
        assert_ne!(std::fs::read(&p).unwrap(), before);
        write_wav(
            &dir.path().join("empty.wav"),
            &[vec![]],
            44_100,
            Subtype::Pcm16,
        )
        .unwrap();
        assert!(write_wav(
            &dir.path().join("none/a.wav"),
            &[vec![0.0]],
            44_100,
            Subtype::Pcm16
        )
        .is_err());
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["a.wav", "empty.wav"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let usual = dir.path().join("usual");
            std::fs::write(&usual, b"").unwrap();
            let mode = |p: &Path| p.metadata().unwrap().permissions().mode();
            assert_eq!(mode(&p), mode(&usual));
        }
    }
}

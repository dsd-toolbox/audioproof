//! Regression tests for headers that claim absurd sizes (found by reading the readers for the fuzz targets;
//! the inputs are also in the fuzz corpus' spirit: each must end in an error, never a panic or an overflow).

use dsd_measure::aiff::AiffReader;
use dsd_measure::dsd::DsdFile;
use std::io::Cursor;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("dsd-measure-hostile-{}-{name}", std::process::id()))
}

/// A minimal AIFF with the given 10-byte extended sample rate.
fn aiff_with_rate(rate: [u8; 10]) -> Vec<u8> {
    let mut comm = Vec::new();
    comm.extend_from_slice(&1u16.to_be_bytes());
    comm.extend_from_slice(&4u32.to_be_bytes());
    comm.extend_from_slice(&16u16.to_be_bytes());
    comm.extend_from_slice(&rate);
    let mut ssnd = vec![0u8; 8];
    ssnd.extend_from_slice(&[0u8; 8]);
    let mut body = b"AIFF".to_vec();
    body.extend_from_slice(b"COMM");
    body.extend_from_slice(&(comm.len() as u32).to_be_bytes());
    body.extend_from_slice(&comm);
    body.extend_from_slice(b"SSND");
    body.extend_from_slice(&(ssnd.len() as u32).to_be_bytes());
    body.extend_from_slice(&ssnd);
    let mut f = b"FORM".to_vec();
    f.extend_from_slice(&(body.len() as u32).to_be_bytes());
    f.extend_from_slice(&body);
    f
}

#[test]
fn aiff_rate_that_overflows_to_nan_is_refused() {
    // exponent 0x7000 with a zero mantissa: 0 * inf = NaN, which used to pass `fs < 1.0` and give rate 0
    let mut rate = [0u8; 10];
    rate[0] = 0x70;
    assert!(AiffReader::new(Cursor::new(aiff_with_rate(rate))).is_err());
    // a huge exponent with a mantissa is infinite
    let mut rate = [0u8; 10];
    rate[0] = 0x7F;
    rate[1] = 0xFE;
    rate[2] = 0x80;
    assert!(AiffReader::new(Cursor::new(aiff_with_rate(rate))).is_err());
}

#[test]
fn aiff_ordinary_rate_still_reads() {
    // 48000 = 0x BB80 * 2^0: exponent 16383 + 15, mantissa 48000 << 48
    let mut rate = [0u8; 10];
    rate[..2].copy_from_slice(&(16383u16 + 15).to_be_bytes());
    rate[2..].copy_from_slice(&(48000u64 << 48).to_be_bytes());
    let r = AiffReader::new(Cursor::new(aiff_with_rate(rate))).unwrap();
    assert_eq!(r.rate, 48000);
}

fn dff_with_chunk(size: u64, cid: &[u8; 4]) -> Vec<u8> {
    let mut f = b"FRM8".to_vec();
    f.extend_from_slice(&1000u64.to_be_bytes());
    f.extend_from_slice(b"DSD ");
    f.extend_from_slice(cid);
    f.extend_from_slice(&size.to_be_bytes());
    f.extend_from_slice(&[0u8; 64]);
    f
}

#[test]
fn dff_chunk_sizes_near_u64_max_do_not_overflow() {
    for (i, size) in [u64::MAX, u64::MAX - 1, u64::MAX - 11, 1 << 63]
        .into_iter()
        .enumerate()
    {
        for cid in [b"PROP", b"DSD ", b"FVER"] {
            let p = scratch(&format!("dff{i}"));
            std::fs::write(&p, dff_with_chunk(size, cid)).unwrap();
            let r = DsdFile::open(&p);
            if let Ok(f) = r {
                let _ = f.validate();
            }
            std::fs::remove_file(&p).unwrap();
        }
    }
}

#[test]
fn dff_form_size_near_u64_max_does_not_overflow() {
    let mut f = dff_with_chunk(8, b"FVER");
    f[4..12].copy_from_slice(&u64::MAX.to_be_bytes());
    let p = scratch("dffform");
    std::fs::write(&p, f).unwrap();
    assert!(DsdFile::open(&p).is_err());
    std::fs::remove_file(&p).unwrap();
}

#[test]
fn dsf_declaring_u64_max_samples_fails_validate_without_overflow() {
    let mut f = vec![0u8; 80 + 12 + 8192];
    f[..4].copy_from_slice(b"DSD ");
    f[4..12].copy_from_slice(&28u64.to_le_bytes());
    f[28..32].copy_from_slice(b"fmt ");
    f[32..40].copy_from_slice(&52u64.to_le_bytes());
    f[52..56].copy_from_slice(&2u32.to_le_bytes()); // channels
    f[56..60].copy_from_slice(&2_822_400u32.to_le_bytes());
    f[60..64].copy_from_slice(&1u32.to_le_bytes()); // bits per sample
    f[64..72].copy_from_slice(&u64::MAX.to_le_bytes());
    f[72..76].copy_from_slice(&4096u32.to_le_bytes());
    f[80..84].copy_from_slice(b"data");
    f[84..92].copy_from_slice(&(12u64 + 8192).to_le_bytes());
    let p = scratch("dsf");
    std::fs::write(&p, f).unwrap();
    let file = DsdFile::open(&p).unwrap();
    assert!(file.validate().is_err());
    // the readable range is limited to the blocks on disk
    assert_eq!(file.samples, 4096 * 8);
    std::fs::remove_file(&p).unwrap();
}

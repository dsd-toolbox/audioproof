//! The readers of a converter's output: the format in its header, and the integers of a WAV file.
#![no_main]

use dsd_measure::outformat::{flac_format_of, wav_format_of};
use dsd_measure::verify::wav_ints;
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    let _ = wav_format_of(Cursor::new(data));
    let _ = flac_format_of(Cursor::new(data));
    if let Ok(v) = wav_ints(data) {
        assert!(v.iter().all(|c| c.len() == v[0].len()));
    }
});

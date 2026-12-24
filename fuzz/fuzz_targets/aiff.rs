//! `aiff::AiffReader` on arbitrary bytes: no panic, no overflow, bounded memory.
//! Run with `-max_len=65536`: the reader's buffers are bounded by the bytes actually present.
#![no_main]

use dsd_measure::aiff::AiffReader;
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    let Ok(mut r) = AiffReader::new(Cursor::new(data)) else { return };
    assert!(r.channels >= 1 && r.rate >= 1, "accepted header must be usable");
    let mut out = vec![Vec::new(); r.channels];
    let mut total = 0u64;
    for _ in 0..64 {
        match r.read_frames(1024, &mut out) {
            Ok(0) | Err(_) => break,
            Ok(n) => total += n as u64,
        }
    }
    assert!(total <= r.frames);
    // frames read must fit the bytes of the input
    assert!(out.iter().map(Vec::len).sum::<usize>() as u64 <= data.len() as u64 * 8);
});

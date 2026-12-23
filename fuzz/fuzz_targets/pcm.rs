//! `pcm::PcmStream` (WAV through dsd2pcm, AIFF through `aiff`) on arbitrary bytes.
#![no_main]

use dsd_measure::pcm::PcmStream;
use libfuzzer_sys::fuzz_target;
use std::io::Cursor;

fuzz_target!(|data: &[u8]| {
    let Ok(mut s) = PcmStream::new(Box::new(Cursor::new(data.to_vec()))) else { return };
    // cap the declared sizes: never trust the header for an allocation
    if s.channels == 0 || s.channels > 256 {
        return;
    }
    let mut out = vec![Vec::new(); s.channels];
    for _ in 0..64 {
        match s.read_frames(1024, &mut out) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if out.iter().map(Vec::len).sum::<usize>() > 1 << 20 {
            break;
        }
    }
});

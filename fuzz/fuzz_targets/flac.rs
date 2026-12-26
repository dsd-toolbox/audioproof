//! `flac::read_limited` and `flac::inspect_limited`, the reference reader of `audio-verify`, on arbitrary bytes.
#![no_main]

use audioproof::flac::{inspect_limited, read_limited};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let whole = inspect_limited(data, 1 << 22);
    if let Ok(f) = read_limited(data, 1 << 22) {
        // what it accepts is a whole number of samples in every channel
        assert!(f.data.iter().all(|c| c.len() == f.data[0].len()));
        // the stricter look reads the same samples
        assert!(whole.unwrap().audio == f);
    }
});

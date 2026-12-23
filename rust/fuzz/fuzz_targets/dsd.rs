//! `dsd::DsdFile` (DSF and DFF) on arbitrary bytes: open, validate, ranged bit reads.
#![no_main]

use dsd_measure::dsd::DsdFile;
use libfuzzer_sys::fuzz_target;
use std::path::PathBuf;

fn scratch() -> PathBuf {
    std::env::temp_dir().join(format!("dsd-measure-fuzz-{}.bin", std::process::id()))
}

fuzz_target!(|data: &[u8]| {
    let path = scratch();
    if std::fs::write(&path, data).is_err() {
        return;
    }
    let Ok(f) = DsdFile::open(&path) else { return };
    let _ = f.validate();
    // cap the declared sizes: read at most 64 Ki bits of the first four channels, from three places
    let ch = f.channels.min(4);
    let span = f.samples.min(1 << 16);
    for c in 0..ch {
        for start in [0, f.samples / 2, f.samples.saturating_sub(span)] {
            let stop = start.saturating_add(span).min(f.samples);
            if let Ok(bits) = f.bits(c, start, stop) {
                assert_eq!(bits.len(), stop - start);
                assert!(bits.iter().all(|&b| b == 1 || b == -1));
            }
        }
    }
});

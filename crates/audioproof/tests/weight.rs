//! The program stays small: its size and the number of crates in it. Peak memory is in `memory.rs`.
//! A limit may only grow with a reason in the changelog.

/// Measured on 2026-12-24: 4.82 MB on Linux x86-64, without the table of function names; 5.89 MB with it.
const MAX_PROGRAM_BYTES: u64 = 6_000_000;
/// Every crate in Cargo.lock, for all systems and with the two of this workspace. Measured on 2026-12-23: 79.
const MAX_CRATES: usize = 82;

#[test]
fn the_program_is_small() {
    if cfg!(debug_assertions) {
        return; // the limit is for what a user gets
    }
    let n = std::fs::metadata(env!("CARGO_BIN_EXE_audioproof"))
        .unwrap()
        .len();
    println!("program: {n} bytes");
    assert!(n < MAX_PROGRAM_BYTES, "{n} bytes");
}

#[test]
fn few_crates_are_needed() {
    let lock = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
    let n = std::fs::read_to_string(lock)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("name = "))
        .count();
    println!("crates: {n}");
    assert!(n <= MAX_CRATES, "{n} crates");
}

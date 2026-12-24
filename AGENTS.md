# Agent notes: audioproof

The product is the Rust workspace in this repository: `crates/dsd-signal` (numerical routines) and `crates/audioproof` (library and command line). Read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## Build and test

<!-- docs-run: skip="needs a Rust toolchain" -->
```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --release --workspace --locked
```

Use the release build: the tests analyse minutes of DSD, and the memory tests measure what a user gets. [CONTRIBUTING.md](CONTRIBUTING.md#checks) lists the checks.

## The recorded reference

The files in `crates/audioproof/tests/data` and `crates/dsd-signal/tests/data` are results of the Python version. Its source and the scripts that recorded them are in the history of this repository, at commit `9bf11baa8789`. The comparison is in `tests/parity_quick.rs`. A figure that moves needs a reason: never widen a tolerance to make a test pass.

## Public text

`scripts/audit-public.sh` checks tracked files and commit identities against the private-names list (CI: the `PRIVATE_NAMES` secret). No host names, private addresses, local paths or personal details. A public comment from an agent ends with `🤖 AI agent (Claude Code) · audioproof maintenance`.

# The Rust port of dsd-measure

The measuring part of dsd-measure in Rust, in a workspace of its own. The Python tool in this repository is still the one that is released, and the reference: a fault is fixed there first and carried over here with the same test data.

**State.** All measurements exist: class A, B and C devices, the null test, `modcheck`, the release gate and `dr` for WAV, AIFF, DSF and DFF. They write `results.json`, `modcheck` data and SVG plots. On the quick profile every figure is compared with eight runs of the Python tool (`parity_quick`, class A and B). Missing: the report pages and conclusions, FLAC, the comparison of albums, `limits`, `stimuli`, `check` and `compare`, parallel runs, the browser interface, and tested builds for Windows and macOS.

| Folder | What it holds |
|---|---|
| `crates/dsd-signal` | the numerical routines: windows, FFT, FIR and IIR filters, resampling, spectra, checked against NumPy and SciPy |
| `crates/dsd-measure` | the library ([API](crates/dsd-measure/API.md)) and the command line ([options](docs/cli-options.md)) |
| `oracle` | the scripts that record the Python results the tests compare with |
| `fuzz` | fuzz targets for the file readers |

## Build and test

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
cd rust
cargo test --release --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Use the release build: the tests encode and analyse minutes of DSD, and the memory tests measure what a user gets.

## Record the Python results again

After a change of the Python tool that moves a figure, run the script for that figure against the changed source and commit the new files in `crates/dsd-measure/tests/data` with it. For the quick profile, from this folder, with the versions of `requirements.lock` installed:

<!-- docs-run: skip="takes an hour or more of one processor core" -->
```sh
DSDM_PY_SRC=../src python3 oracle/gen_quick.py crates/dsd-measure/tests/data/quick.json AB
```

Every night a job does this with four runs and compares the port with them, so a change that was not carried over shows the next day. To do the same here, record each class to `quick_A.json` and `quick_B.json` in one folder and name it (4 runs, 4 processes). The test runs in `crates/dsd-measure`, so the folder is named from there:

<!-- docs-run: skip="takes many minutes and needs a Rust toolchain" -->
```sh
mkdir -p fresh
DSDM_PY_SRC=../src python3 oracle/gen_quick.py fresh/quick_A.json A 4 4
DSDM_PY_SRC=../src python3 oracle/gen_quick.py fresh/quick_B.json B 4 4
DSDM_QUICK_FRESH=../../fresh cargo test --release --locked -p dsd-measure --test parity_quick
```

## Part of

[dsd-measure](../README.md) in the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox). Licence: MIT OR Apache-2.0, as the whole repository.

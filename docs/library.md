[audioproof](../README.md) › [Documentation](README.md) › Library

# Library

The Rust crate `audioproof` holds everything the command line does. Use it when your tests are Rust code, or when a program needs progress and a way to cancel.

## Add it

The crate is not on crates.io. Take it from the repository, at a release tag:

<!-- TODO-RELEASE: the tag below must be the final 0.3.0 tag. -->
```toml
[dependencies]
audioproof = { git = "https://github.com/dsd-toolbox/audioproof", tag = "v0.3.0", default-features = false }
serde_json = "1"
```

It needs Rust 1.85 or newer. The code has no `unsafe`.

| Feature | Default | Adds |
|---|---|---|
| `cli` | on | the `audioproof` program, the suite file reader, and `plots` |
| `plots` | on, through `cli` | `audioproof::plots`: the SVG plots of a result |

## How a call works

- Every entry point blocks until it is done. Run it on a worker thread.
- Results are `serde_json::Value` with the keys of `results.json`.
- Each long call takes a `&dyn Control`. `NoControl` reports nothing. `Flag` carries a progress callback and `cancel()`; a cancelled call returns `Err(Error::Cancelled)`.
- Bad input gives `Err(Error::Format(message))`, and the message is fit to show to a user.

## An example

[`examples/analyse_file.rs`](../crates/audioproof/examples/analyse_file.rs) reads a DSF or DSDIFF file on a worker thread, prints progress and gives the result as JSON:

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
cargo run --release -p audioproof --example analyse_file -- crates/audioproof/tests/data/file.dsf
```

Progress goes to the standard error and the JSON to the standard output. A cancelled run ends with status 130, an unreadable file with 1.

## Entry points

| Module | What it does | Command |
|---|---|---|
| `measure` | `measure_device(dev, profile, in_rate, only, ctl)` runs the tests of a profile on a `device::Device`; `measure_device_jobs` runs several tests at a time | `measure`, `quick`, `run` |
| `device` | `ReferenceDevice` (the built-in converters) and `CliDeviceA`, `CliDevice`, `CliDeviceC`: a command as a class A, B or C device | |
| `repeat` | `measure_repeated` adds repeatability intervals; `compare` and `verdict` judge two results by them | `--repeat`, `compare` |
| `gate` | `load_result`, `check_same_conditions`, `compare`, `passed`: two results against fixed tolerances | `gate` |
| `modcheck` | `run`, `table`, `LIMITS`: a modulator against fixed limits | `modcheck` |
| `nulltest` | `compare` aligns two tracks and gives the null depth | `null` |
| `identical` | `compare`: do two files hold the same samples? | `identical` |
| `resampler`, `pcm_stage` | `run` and `table` for a PCM rate converter and a PCM stage | `resampler`, `pcm-stage` |
| `matrix`, `stimuli` | other modulators and decoders beside the device; the hashes of the test signals | `matrix`, `stimuli` |
| `verify` | the FLAC decoder check | `audio-verify` |
| `fileanalysis`, `content` | level, spectrum and dynamic range of one file | `file`, `dr` |
| `dsd`, `pcm`, `wav`, `aiff`, `flac` | file readers and writers | |
| `modulator`, `decode`, `encodefile` | the reference modulator and decoder | `modulate`, `stimulus` |

`gate` and `repeat` take whole results as the command line writes them, with the part `run`. The source of each module documents its functions; `cargo doc --no-deps -p audioproof --open` builds the pages.

## See also

- [Command line options](options.md)
- [User guide](user-guide.md)
- [Accuracy](accuracy.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

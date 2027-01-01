[audioproof](../README.md) › [Documentation](README.md) › Library

# Library

The Rust crate `audioproof` holds everything the command line does. Use it when your tests are Rust code, or when a program needs progress and a way to cancel.

## Add it

The crate is not on crates.io. Take it from the repository, at a release tag:

```toml
[dependencies]
audioproof = { git = "https://github.com/dsd-toolbox/audioproof", tag = "v0.4.0", default-features = false }
serde_json = "1"
```

It needs Rust 1.85 or newer. The code has no `unsafe`.

| Feature | Default | Adds |
|---|---|---|
| `cli` | on | the `audioproof` program, the suite file reader, and `plots` |
| `visqol` | off | the ViSQOL score of `listener`, from the crate `audioproof-visqol` in this repository, which is under Apache-2.0 only |
| `plots` | on, through `cli` | `audioproof::plots`: the SVG plots of a result |

## How a call works

- Every entry point blocks until it is done. Run it on a worker thread.
- Results are `serde_json::Value` with the keys of `results.json`. The level of exact silence is the text `"-inf"`, not a number; `levels::db_of(&value)` reads both as an `f64`.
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

The table is that of `main`. What is newer than the release stands under "Unreleased" in the [changelog](../CHANGELOG.md).

| Module | What it does | Command |
|---|---|---|
| `measure` | `measure_device(dev, profile, in_rate, only, ctl)` runs the tests of a profile on a `device::Device`; `measure_device_jobs` runs several tests at a time | `measure`, `quick`, `run` |
| `compare_devices`, `converter` | many converters and the floor beside them, with PCM format and container execution | `compare-devices` |
| `device` | `ReferenceDevice` (the built-in converters) and `CliDeviceA`, `CliDevice`, `CliDeviceC`: a command as a class A, B or C device | |
| `stereo` | `stereo::measure` and `stereo::table`: measure both channels and report the less good one; `Error::StereoOnly` | `--channels 2` |
| `stress` | full-scale signals and recovery for class B and C (`Device::takes_full_scale`, `Device::pcm_to_dsd_float`) | `stress` test |
| `onebit` | `Plan` and `response`: the impulse response of a DSD decoder without the noise of the DSD stream | class A impulse |
| `repeat` | `measure_repeated` adds repeatability intervals; `compare` and `verdict` judge two results by them | `--repeat`, `compare` |
| `floors`, `floor` | `floors::add(&mut result, &converter, in_rate, ctl)` adds `metrics.floors`: for each figure its value, that of the reference chain, that of the test file, and `at_floor`; `repeat::table` prints them. `floors::test_signal(in_rate, format)` is what a PCM test file reads by itself. `floor::reference_floor_with` takes a `floor::Reference`: the stop band and the modulator | |
| `gate` | `load_result`, `check_same_conditions`, `compare`, `passed`: two results against fixed tolerances | `gate` |
| `modcheck` | `run`, `table`, `LIMITS`: a modulator against fixed limits. `ModcheckOptions` has a field for each option of the command: `source_dsd` is a rate (`SOURCE_RATES` has the names), and `at_loop`, `input_format`, `floor`, `noise_modulation` and `stop_band` are new | `modcheck` |
| `nulltest` | `compare` aligns two tracks and gives the null depth | `null` |
| `identical` | `compare`: do two files hold the same samples? | `identical` |
| `listener` | `rank` and `compare`: how good changed sounds seem to a listener (ViSQOL, 2f model, Bleedless, Fullness), with `Limits` | `listener` |
| `voice` | `check` and `table`: what is wrong with a separated or borrowed voice, and where, with its `Files` | `voice` |
| `resampler`, `pcm_stage` | `run`, `run_channels` and `table` for a PCM rate converter and a PCM stage | `resampler`, `pcm-stage` |
| `filtered` | `thdn(x, fs, hz)`, `noise(x, fs, tone)`, `difference_frequency(x, fs)` and `modulation(x, fs)`: THD+N, dynamic range, idle noise and intermodulation of a PCM converter through filters | `resampler`, `pcm-stage` |
| `aes17` | `low_pass`, `notch`, `ccir_weighted`, `sine_997` and `dithered`: tools that AES17-2020 asks for, used by `filtered` | |
| `matrix`, `stimuli` | other modulators and decoders beside the device (`matrix::run_with`, `Input`); the hashes of the test signals | `matrix`, `stimuli` |
| `verify`, `verify_encoder` | the FLAC decoder and encoder checks | `audio-verify` |
| `fileanalysis`, `content` | level, spectrum and dynamic range of one file | `file`, `dr` |
| `dsd`, `pcm`, `wav`, `aiff`, `flac` | file readers and writers (`flac::read` takes 4 to 32 bits; `flac::inspect` lists faults and subset rules) | `flac-decode` |
| `modulator`, `encodefile` | the reference modulator. `encode_stream_by` takes a `Modulator`: `Usual`, or `LookAhead` for DSD64 with less noise in the audio band. A class A `Converter` gets it with `with_modulator` | `modulate`, `stimulus` |
| `decode` | the reference decoder. `decode_stream_with` takes a `StopBand`: `Db160` (the default) or `Db220`. A `Converter` gets it with `with_stop_band` | |

`gate` and `repeat` take whole results as the command line writes them, with the part `run`. The source of each module documents its functions; `cargo doc --no-deps -p audioproof --open` builds the pages.

## See also

- [Command line options](options.md)
- [User guide](user-guide.md)
- [Accuracy](accuracy.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

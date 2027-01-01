<img src="https://raw.githubusercontent.com/dsd-toolbox/audioproof/main/docs/assets/icon-256.png" alt="" width="96">

# audioproof

[![CI](https://github.com/dsd-toolbox/audioproof/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/dsd-toolbox/audioproof/actions/workflows/ci.yml)
[![CodeQL](https://github.com/dsd-toolbox/audioproof/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/dsd-toolbox/audioproof/actions/workflows/codeql.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/dsd-toolbox/audioproof/badge)](https://scorecard.dev/viewer/?uri=github.com/dsd-toolbox/audioproof)
[![Release](https://img.shields.io/github/v/release/dsd-toolbox/audioproof)](https://github.com/dsd-toolbox/audioproof/releases/latest)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-orange)](Cargo.toml)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#licence-and-credits)

audioproof checks the audio quality of DSD and PCM converters in continuous integration. A converter is any program that reads one audio file and writes another: a DSD decoder, a DSD encoder, a rate converter, a volume or dither stage. audioproof is a command line tool and a Rust library for the developers of such programs.

## Platforms

| System | Program | Tested |
|---|---|---|
| Linux x86-64, glibc 2.34 or newer | on the [release page](https://github.com/dsd-toolbox/audioproof/releases); from 0.4.0 also a [container image](docs/container.md) | for every change |
| Linux on ARM (aarch64), glibc 2.34 or newer | on the release page | after each merge |
| Windows x86-64 | on the release page; not signed | after each merge |
| macOS | build it from source | every night |

Each release has `SHA256SUMS` and build provenance: `gh attestation verify FILE --repo dsd-toolbox/audioproof`.

## Quick start

On Linux x86-64, take the program from the release page and measure the built-in modulator, a PCM to DSD converter (class B). This needs about a minute and less than 1 GB of memory:

<!-- docs-run: expect="^wrote report/results.json" expect="audioproof {version}" -->
```sh
# facts:install kind=download repo=dsd-toolbox/audioproof asset=x86_64-unknown-linux-gnu
curl -LO https://github.com/dsd-toolbox/audioproof/releases/download/v0.4.0/audioproof-0.4.0-x86_64-unknown-linux-gnu.tar.gz
# /facts
tar xzf audioproof-*-x86_64-unknown-linux-gnu.tar.gz
install -Dm755 audioproof-*-x86_64-unknown-linux-gnu/audioproof ~/.local/bin/audioproof
audioproof --version
audioproof quick reference --class B
```

The last command writes `report/results.json` with every figure, and plots in `report/plots`.

To measure your own converter, give its command and its class. `{input}` and `{output}` stand for the files that audioproof makes and reads. Class A is DSD to PCM, a decoder; class B is PCM to DSD, a modulator:

<!-- docs-run: skip="needs a converter; mydecoder and mymodulator stand for it" -->
```sh
audioproof quick mydecoder --class A --command "mydecoder {input} {output}"
audioproof quick mymodulator --class B --command "mymodulator {input} {output}"
```

Then keep the folder `report` of a good build as `baseline`, and let CI fail when a new build is worse:

<!-- docs-run: skip="needs two results" -->
```sh
audioproof gate baseline report
```

The command runs with your rights, so use only commands and suite files you trust. The [user guide](docs/user-guide.md) goes on from here.

To build from source you need a [Rust toolchain](https://rustup.rs), 1.85 or newer:

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
git clone https://github.com/dsd-toolbox/audioproof
cd audioproof
cargo build --release --locked
target/release/audioproof quick reference --class B
```

## How it works

The tool makes its own test signals, feeds them to the converter and analyses what comes back. No music is involved.

| Class | Converter | Command |
|---|---|---|
| A | DSD to PCM | `quick`, `run`, `measure` |
| B | PCM to DSD | `quick`, `run`, `measure`; `modcheck` for DSD512 and DSD1024 |
| C | DSD to DSD | `quick`, `run`, `measure` |
| D | PCM to PCM at another rate | `resampler` |
| E | PCM to PCM at the same rate | `pcm-stage` |

- `compare-devices` puts [many converters into one table](docs/options.md#many-converters-in-one-table), with the floor of the method, speed and memory.
- A [stress test](docs/options.md#the-stress-test) plays signals at full scale to class B and C converters and names one that sticks or does not come back.
- `matrix` measures with SoX-DSD, ffmpeg and a plain modulator beside the device, and `stimuli` checks the test signals against a published list.
- `gate` and `compare` (with `--repeat 8`) say whether a new result is worse than an old one.
- `identical` checks that two files hold the same samples, for anything that must not change the audio.
- `null` shows how far apart two decoders are on the same DSD file.
- `audio-verify` checks that a FLAC decoder is [bit-exact](docs/audio-verify/README.md) and survives damaged files, and with `--encoder` that a FLAC encoder is [lossless](docs/audio-verify/encoder.md).

The figures are measurements of files, checked against [signals whose answer is known](docs/known-answers.md) and compared with [SoX and ffmpeg](docs/tool-comparison.md). [Accuracy](docs/accuracy.md) says what each figure can and cannot show, and [AES17 and audioproof](docs/aes17.md) compares every measurement with AES17-2020.

This project was called dsd-measure until December 2026. The releases up to 0.1.4 have that name and are an older Python version, which is no longer maintained. They wrote tone levels 3.01 dB too low; the [changelog](CHANGELOG.md) says which figures and how to correct them.

## Documentation

- [User guide](docs/user-guide.md): measure a converter, read the result, fail a CI job on a regression.
- [Command line options](docs/options.md): every command, every option and the suite file.
- [audio-verify](docs/audio-verify/README.md): the FLAC decoder check and its GitHub Action, and the [encoder check](docs/audio-verify/encoder.md).
- [Container image](docs/container.md): Linux x86-64 program in a container, from 0.4.0.
- [Library](docs/library.md): the Rust crate.
- [Accuracy](docs/accuracy.md): what the figures refer to, how exact they are, and their limits.
- [Known answers](docs/known-answers.md), [AES17 and audioproof](docs/aes17.md) and [comparison with SoX and ffmpeg](docs/tool-comparison.md).
- [OpenSSF criteria](docs/openssf.md), [contributing](CONTRIBUTING.md), [security reports](SECURITY.md) and the [changelog](CHANGELOG.md).

## How to cite

[CITATION.cff](CITATION.cff) has the citation data.

## Licence and credits

The code is licensed under MIT OR Apache-2.0, at your choice, except `crates/audioproof-visqol`: it is translated from ViSQOL and is under Apache-2.0 only. The release files do not contain it. The documentation and measurement data are licensed under [CC BY 4.0](LICENSES/CC-BY-4.0.txt). [NOTICE](NOTICE) names the origins, and [Accuracy](docs/accuracy.md#sources-and-credit) credits the methods.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

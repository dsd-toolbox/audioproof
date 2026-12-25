<img src="https://raw.githubusercontent.com/dsd-toolbox/audioproof/main/docs/assets/icon-256.png" alt="" width="96">

# audioproof

[![CI](https://github.com/dsd-toolbox/audioproof/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/dsd-toolbox/audioproof/actions/workflows/ci.yml)
[![CodeQL](https://github.com/dsd-toolbox/audioproof/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/dsd-toolbox/audioproof/actions/workflows/codeql.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/dsd-toolbox/audioproof/badge)](https://scorecard.dev/viewer/?uri=github.com/dsd-toolbox/audioproof)
[![Release](https://img.shields.io/github/v/release/dsd-toolbox/audioproof)](https://github.com/dsd-toolbox/audioproof/releases/latest)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-orange)](Cargo.toml)
[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](#licence-and-credits)

audioproof is a Rust library and command line tool that checks the audio quality of DSD and PCM converters, made to run in continuous integration.

## Platforms

The [release page](https://github.com/dsd-toolbox/audioproof/releases) has programs for Linux x86-64, Linux on ARM (both with glibc 2.34 or newer) and Windows x86-64, with checksums. The Windows program is not signed. On macOS, build it from source.

This project was called dsd-measure until December 2026. The releases up to v0.1.4 have that name; they are the older Python version, which is no longer maintained. **They write tone levels 3.01 dB too low** in `results.json` and `results.csv`; [the changelog](CHANGELOG.md) names the figures and how to correct them. THD, SINAD, dynamic range and noise are not affected.

Linux x86-64: every change is tested. Linux on ARM and Windows: the tests run after each merge. macOS: they run every night. The [workflow runs](https://github.com/dsd-toolbox/audioproof/actions) show whether they pass.

## Quick start

Take the program from the release page, or build it from source with a [Rust toolchain](https://rustup.rs), 1.85 or newer:

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
git clone https://github.com/dsd-toolbox/audioproof
cd audioproof
cargo build --release --locked
target/release/audioproof quick reference --class B
```

The last command measures the built-in reference modulator and writes `report/results.json`. To measure your own converter, give its command with `{input}` and `{output}`:

<!-- docs-run: skip="needs a Rust toolchain and a converter" -->
```sh
target/release/audioproof quick mydecoder --class A --command "mydecoder {input} {output}"
```

The command runs with your rights, so use only commands and suite files you trust.

## Container image

From 0.4.0 each release also has a small image of the Linux x86-64 program, built by the release workflow from the same file, with build provenance: `ghcr.io/dsd-toolbox/audioproof`. Pin it by digest, which the job summary of the release run shows; `podman inspect` prints it after a pull. The image runs as a user without rights and holds the program and its licence texts only.

<!-- docs-run: skip="needs a published image and a container engine" -->
```sh
podman run --rm ghcr.io/dsd-toolbox/audioproof:0.4.0 --version
podman run --rm -v "$PWD:/data:z" ghcr.io/dsd-toolbox/audioproof:0.4.0 flac-decode /data/in.flac /tmp/out.wav
```

In GitHub Actions, a step runs the same with `docker run --rm -v "$PWD:/data" ghcr.io/dsd-toolbox/audioproof:0.4.0 audio-verify ...`; give the image as `name@sha256:digest` there too, so a moved tag cannot change your check.

## How it works

The tool makes its own test signals, feeds them to the converter and analyses what comes back. No music is involved.

| Class | Converter | What happens |
|---|---|---|
| A | DSD to PCM | The built-in reference modulator makes the DSD input; the PCM output is analysed |
| B | PCM to DSD | The PCM signals go in; the built-in reference decoder turns the DSD output into PCM for the analysis |
| C | DSD to DSD | Both of the above, plus a null against the reference conversion |
| D | PCM to PCM at another rate | An impulse and steady tones go in; the command is [`resampler`](docs/options.md#rate-converters) |
| E | PCM to PCM at the same rate | Steady tones, an impulse and silence go in; the command is [`pcm-stage`](docs/options.md#pcm-stages) |

For class A, B and C it measures THD+N, SINAD, dynamic range, noise, intermodulation, frequency response, impulse and step response, aliases, crosstalk, stability and overload recovery at DSD64, DSD128 and DSD256. `modcheck` judges modulators at DSD512 and DSD1024 against fixed limits. `matrix` measures with SoX-DSD, ffmpeg and a plain modulator beside the device, and `stimuli` checks the test signals against a published list. `gate` compares two results and fails when the new one is worse. With `--repeat 8` every table figure gets an interval, and `compare` marks only the differences that lie outside it. `resampler` measures what a [PCM rate converter](docs/options.md#rate-converters) does to the signal. `pcm-stage` does the same for a [PCM stage that keeps the rate](docs/options.md#pcm-stages): bit depth and dither, volume, equaliser, limiter. `identical` checks that two PCM files [hold the same samples](docs/options.md#the-same-samples). `audio-verify` checks that a FLAC decoder is [bit-exact](docs/audio-verify/README.md). [Command line options](docs/options.md) lists every command.

**How it is proven.** On the quick profile at DSD64, every figure for the built-in reference devices of class A, B and C is compared with eight recorded runs of the Python version. The full profile of class A and B, with the rate table at DSD128 and DSD256, is compared nightly with the published run of version 0.1.4. The full profile of class C, and the other output formats, are not compared yet. A single run has a [chance part](docs/methodology-limits.md#the-chance-part-of-a-single-run): a THD near -145 dB can move by more than 2 dB with the test signal alone. Results below the chain's own floor say more about the tool than about the device; [methodology limits](docs/methodology-limits.md) says what the figures can and cannot show.

**Missing compared with the Python version:** report pages and conclusions, FLAC, and the commands `limits` and `check`.

## Documentation

- [Documentation index](docs/README.md): every page.
- [Command line options](docs/options.md): every command and the suite file.
- [Methodology limits](docs/methodology-limits.md): what the figures can and cannot show.
- [Library API](crates/audioproof/API.md): for programs that use the crate.
- [Contributing](CONTRIBUTING.md) and [security reports](SECURITY.md).

## How to cite

[CITATION.cff](CITATION.cff) has the citation data.

## Licence and credits

The code is licensed under MIT OR Apache-2.0, at your choice. The documentation and measurement data are licensed under [CC BY 4.0](LICENSES/CC-BY-4.0.txt). [NOTICE](NOTICE) names the origins, and [the measurement footprint](docs/footprint.md) credits the methods.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

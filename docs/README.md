[audioproof](../README.md) › Documentation

<img src="https://raw.githubusercontent.com/dsd-toolbox/audioproof/main/docs/assets/icon-256.png" alt="" width="96">

# Documentation

Every page about audioproof, the tool that checks the audio quality of DSD and PCM converters. Start with the [README](../README.md).

## Use

- [User guide](user-guide.md): measure a converter, read the result, fail a CI job on a regression.
- [audio-verify](audio-verify/README.md): is a FLAC decoder bit-exact, and is a [FLAC encoder lossless](audio-verify/encoder.md)? With a GitHub Action.
- [Container image](container.md): the program for Linux x86-64 in a container, from 0.4.0.
- [Library](library.md): the Rust crate.

## Reference

- [Command line options](options.md): every command, every option and the suite file.
- [Accuracy](accuracy.md): what the figures refer to, how exact they are, and their limits.
- [Known answers](known-answers.md): the signal with a known answer behind each figure, and the allowed error.
- [AES17 and audioproof](aes17.md): measurement by measurement, what is the same as AES17, what differs and what is missing.
- [Comparison with SoX and ffmpeg](tool-comparison.md): the same files read by all three, with every difference.
- [Icon](assets/README.md): the project icon and its files.

## Project

- [OpenSSF criteria](openssf.md): which rules for a well-kept project are met, with the evidence.
- [Changelog](../CHANGELOG.md): what each release changed.
- [Contributing](../CONTRIBUTING.md): set up, rules, checks and releases.
- [Security](../SECURITY.md): how to report a vulnerability.
- Old addresses, kept as pointers: [DSD512 and DSD1024](high-rates.md), [methodology limits](methodology-limits.md), [measurement footprint](footprint.md), [reference tools](reference-tools.md), [performance](performance.md), [roadmap](roadmap.md), [continuous integration](ci.md), [release](release.md), and for audio-verify the [action](audio-verify/action.md), [results](audio-verify/results.md) and [disclosure policy](audio-verify/disclosure-policy.md).

## See also

- [README](../README.md)
- [DSD Toolbox overview](https://github.com/dsd-toolbox/dsd-toolbox#readme)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

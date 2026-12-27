[audioproof](../README.md) › Documentation

<img src="https://raw.githubusercontent.com/dsd-toolbox/audioproof/main/docs/assets/icon-256.png" alt="" width="96">

# Documentation

The documentation index for audioproof, the tool that checks the audio quality of DSD and PCM converters.

## Use

- [Command line options](options.md): every command and the suite file.
- [audio-verify](audio-verify/README.md): is a FLAC decoder bit-exact, and is a [FLAC encoder lossless](audio-verify/encoder.md)? With a [GitHub Action](audio-verify/action.md), the [results](audio-verify/results.md) so far and the [disclosure policy](audio-verify/disclosure-policy.md).
- [Container image](container.md): the program for Linux x86-64 in a container, from 0.4.0.
- [Library API](../crates/audioproof/API.md): for programs that use the crate.
- [DSD512 and DSD1024](high-rates.md): the modulator check for the high DSD rates and its limits.

## Reference

- [Methodology limits](methodology-limits.md): what the tool can and cannot claim.
- [AES17 and audioproof](aes17.md): measurement by measurement, what is the same as AES17, what differs and what is missing.
- [Measurement footprint](footprint.md): what is measured, why and how.
- [Accuracy](accuracy.md): how the numbers were validated, with tolerances and known limits.
- [Known answers](known-answers.md): the signal with a known answer behind each figure, and the allowed error.
- [Comparison with SoX and ffmpeg](tool-comparison.md): the same files read by all three, with every difference.
- [Performance](performance.md): peak memory and run time of the release build.
- [Reference tools](reference-tools.md): other tools to compare against.
- [Icon](assets/README.md): the project icon and its files.

## Project

- [Roadmap](roadmap.md): what is planned.
- [Continuous integration](ci.md): which check runs where.
- [Release](release.md): how a release is made.
- [OpenSSF criteria](openssf.md): which rules for a well-kept project are met, with the evidence.
- [Changelog](../CHANGELOG.md), [contributing](../CONTRIBUTING.md) and [security](../SECURITY.md).

## See also

- [Measurement footprint](footprint.md)
- [Methodology limits](methodology-limits.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

[audioproof](../README.md) › [Documentation](README.md) › Roadmap

# Roadmap

What is planned and what has been done.

## Now: the Rust version

- The full profile of class C against a reference. Class A and B are compared nightly; no full-profile run of class C was recorded with the Python version.
- Limits for binary size, memory, dependencies and run time, held in CI.
- PCM to PCM stages that keep the rate (`pcm-stage`: bit depth and dither, volume, equaliser, limiter), rate converters (`resampler`) and the check for unchanged audio (`identical`) are there. Stages that change the length or the channel count are not measured.

## Done: many converters in one table

Status: done, in `audioproof compare-devices`.

Every converter gets the same signals, and the table has the floor of the method, the level, the speed and the memory beside the figures. A converter can run in a container without network. See [many converters in one table](options.md#many-converters-in-one-table).

## Done: real-music difference test

Status: done, in `audioproof null`.

Decode a DSD file you supply, with two or more decoders, and report the difference between the outputs (a null test): the level of the difference and its spectrum, aligned in time and level first. It is distinct from the synthetic tests: it cannot be repeated without the same file, and it shows that two decoders differ, not which one is right. See [the null test](options.md#the-null-test).

## Done: other modulators and decoders beside the device

Status: done, in `audioproof matrix` and `audioproof stimuli`.

Class A devices are fed by SoX-DSD and a plain 5th-order loop as well as the built-in modulator, class B devices are read back by SoX-DSD and ffmpeg as well as the built-in decoder, and the test signals have a published list of hashes. See [the matrix](options.md#the-matrix) and [the published test signals](options.md#the-published-test-signals).

## Not done in 0.1.2 (methodology review)

A hostile methodology review of 0.1.2 found the claims in the reports too strong; those were fixed before the release (see the changelog and [methodology limits](methodology-limits.md)). What it asks for next, in order, for 0.2:

- **Repeatability intervals** over at least eight realisations (dither seed, tone phase, sub-sample offset, record start): done in the Rust version, with `--repeat 8` and `compare` ([options](options.md#repeatability-intervals)). Missing: the tables of `modcheck` and of the extra DSD rates.
- **Every decoder at every common output rate**, an equalised table at one common format, and detection of dither and truncation from the output's low bits.
- **A pinned container with the competitor builds**, kept device outputs and a checked table of stimulus hashes across platforms.
- **Outside validation**: a cross-language analyser written from the footprint alone, readings from REW, Multitone Analyzer and DeltaWave, an Audio Precision owner's APx run, and an outside reader of the method.
- **Measurements exactly as in AES17-2020**, each with its clause number, beside the present figures: distortion, dynamic range, idle noise, crosstalk ([#40](https://github.com/dsd-toolbox/audioproof/issues/40)).
- **An idle-tone search, a common-low-pass figure and a close-in energy row.**
- **A pre-registered protocol** for any published comparison, with a maintainer review window of at least 14 days.

## Not done in 0.1.1 (second review)

Found by the second internal review of 0.1.1 and left for 0.1.2. None changes a figure that a conclusion uses.

- **Polarity** searches a window shifted by the device delay, not the whole record; the polarity conclusion stays off.
- **Flat response** in the conclusions is read from five tones, not the whole tone list, and 0.5 dB is the threshold a reviewer will dispute.
- **Nits:** the multitone floor uses 3 periods and the full profile 8; (the "IMD sweep, worst SMPTE" and 15 kHz "strongest unwanted tone" labels are fixed, see the changelog) the idle noise of a single-bit loop is below its noise with a tone (compare dynamic range); class B crosstalk is the modulator's own noise; the class B floor row reads -280.9 dB; two unused signals in `measure.py`; a null-only run logs a report path that does not exist; the alias floor flag uses the noise at 1 kHz.
- **Filter rows at wide-band outputs:** done, see [the filter of a DSD decoder](accuracy.md#the-filter-of-a-dsd-decoder).

## See also

- [Measurement footprint](footprint.md)
- [Command line options](options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

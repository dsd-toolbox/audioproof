[dsd-measure](../../README.md) › [Documentation](../README.md) › audio-verify: the harness

# audio-verify: the harness

`audio-verify run` checks a decoder (or, in measured mode, any audio converter) that you give as a command. It is part of the dsd-measure package and needs no other tool.

<!-- docs-run: skip="needs a decoder of your own" -->
```sh
audio-verify run --codec flac --command "my-decoder {input} {output}" -o report --json report/result.json
```

The command runs once per file, without a shell; `{input}` and `{output}` are replaced by paths. For a FLAC decoder the output must be a WAV file with the same bit depth as the stream. The command runs with your privileges: only pass commands you trust.

Exit status: 0 pass, 1 a mismatch, 2 the check could not run (bad command, missing reference, bad folder).

## Bit-exact mode (lossless codecs, FLAC first)

1. **Conformance corpus.** About 25 generated FLAC streams that between them use every subframe kind (constant, verbatim, fixed orders 0 to 4, LPC), the three stereo modes, wasted bits, a short last block, full-scale and silent input, at 16 and 24 bits. Add your own files, such as the official FLAC conformance files, with `--corpus FOLDER` (`*.flac`, up to 24 bits). Check the licence of any file before you add it to a repository of yours.
2. **Reference.** By default the FLAC reader in this package, which checks every CRC and the MD5 of the stream. `--reference flac` uses the `flac` program instead, when it is installed.
3. **Corruption sweep** (`--sweep N`, default 24 per file): one flipped byte at evenly spaced places, and truncations.
4. **Fuzzing** (`--fuzz N`, default 24 per file): random multi-byte damage, from a fixed seed (`--seed`) so a failure repeats.

A file fails when the decoded samples differ from the reference (the report names the first differing sample), when the decoder is killed by a signal or runs longer than 60 seconds, or when the reference decodes a damaged file and the decoder does not give the same samples. A damaged file that the reference refuses but the decoder accepts is only counted ("lenient"): the format allows decoders to carry on.

## Measured mode (lossy codecs, resamplers, converters)

`--mode measured` gives the command three test signals as WAV files. The output must keep the sample rate and length and stay at or above `--min-snr-db` (default 60) signal-to-error. This version compares input and output sample for sample, so it suits a codec round trip at the same rate; a resampler needs the metrics of dsd-measure itself.

## Report

`-o FOLDER` receives `report.txt`; `--json FILE` writes the full result. The GitHub Action in this repository wraps the command.

## See also

- [Documentation](../README.md)
- [Command line options](../options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

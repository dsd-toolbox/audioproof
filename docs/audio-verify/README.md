[audioproof](../../README.md) › [Documentation](../README.md) › audio-verify: is a decoder bit-exact?

# audio-verify: is a decoder bit-exact?

`audioproof audio-verify` checks a FLAC decoder in CI: every sample has to be right, and a damaged file must not crash it. For the other direction see [is an encoder lossless?](encoder.md)

<!-- docs-run: skip="needs a FLAC decoder" -->
```sh
audioproof audio-verify --command "mydecoder {input} {output}" -o audio-verify
```

The command decodes one FLAC file into a WAV file with integer samples of the same size (8-bit files as 8-bit WAV, 24-bit as 24-bit; 12 and 20-bit samples sit at the top of 2 and 3 bytes, with zero bits below). It runs without a shell and with your rights, so use only commands you trust.

## What it does

1. **Valid files.** A built-in set covers every kind of subframe, 8, 12, 16, 20 and 24 bits, mono, stereo in all four codings, six channels and unused low bits. `--corpus FOLDER` adds your own valid files. The output has to equal the built-in reference reader sample for sample.
2. **Damaged files.** The same files with flipped bits and cut ends, then random damage (`--fuzz`, repeatable with `--seed`). The decoder must not crash or hang. If the reference still reads the file, the output has to match.

A decoder that accepts a damaged file which the reference refuses is counted, not failed: decoders may skip checks.

| Status | Meaning |
|---|---|
| 0 | pass |
| 1 | a mismatch, a crash or a hang; `report.json` names each case, and `failures/` keeps the files |
| 2 | the check could not run, for example because the command does not start |

## Reading a failure

A mismatch names the channel and the first sample that differs. Look at the sample size first: `ffmpeg -i {input} {output}`, for example, writes 16-bit WAV for 8-bit and 24-bit files, and that is a true mismatch.

## How the check was checked

A decoder that crashes often can make the system write a memory dump each time. On a Linux CI machine that takes minutes and much disk space; switch the dumps off there before the check.

The reference reader is written from the format description (RFC 9639). The official FLAC program, version 1.5.0, passes all 1791 cases of a run with the 64 common files of the [IETF decoder testbench](../reference-tools.md#the-flac-reference-image) as `--corpus`. The tests plant one wrong sample, a crash, a hang and a refused file, and each is found.

One file may hold 2^28 samples, all channels counted; it then takes about 1 GiB of memory, and a small damaged file can claim that much. FLAC is the only codec. Opus and WavPack are not planned: they are built when a project asks for them.

## See also

- [Encoders](encoder.md): is the file really lossless?
- [GitHub Action](action.md): the check in the CI of a decoder.
- [Results](results.md): what has been checked so far.
- [Disclosure policy](disclosure-policy.md): what to do when the check finds a security problem.
- [Command line options](../options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

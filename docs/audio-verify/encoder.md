[audioproof](../../README.md) › [Documentation](../README.md) › [audio-verify](README.md) › Is an encoder lossless?

# Is an encoder lossless?

`audioproof audio-verify --encoder` checks a FLAC encoder: every file it writes has to hold exactly the samples it was given.

<!-- docs-run: skip="needs a FLAC encoder" -->
```sh
audioproof audio-verify --encoder --command "myencoder {input} {output}" -o audio-verify
```

The command reads one WAV file and writes one FLAC file. It runs without a shell and with your rights, so use only commands you trust.

## Pass or fail

Each file is read by two independent readers: the built-in strict one, written from RFC 9639, and the official `flac` program, 1.4.0 or newer, if it is installed. Without it the check goes on with one reader and says so. `--flac` names the program when it is not in the search path; it then has to work.

| Checked | What has to be true |
|---|---|
| Samples | the same after decoding, with both readers |
| Header | MD5 of the samples there and right; number of samples, channels, bits and rate; block and frame sizes within the stated limits |
| Frames | both checksums, numbers in order, the same rate and sample size as the header |
| Seek points | each points to the first sample of a frame, in order |
| Tags | readable; a title or artist taken over from the WAV file is unchanged |
| Damaged or cut input | no crash, no hang (`--timeout`); an error or a FLAC file are both fine |

The built-in WAV files are hard for encoders: silence, one sample, no samples, a constant offset, full scale and alternating extremes, white noise, unused low bits, equal and opposite channels, each at 8, 12, 16, 20, 24 and 32 bits. Then 3 to 8 channels, lengths around the usual block sizes, rates from 1 Hz to 1,048,575 Hz, and tags or unknown data before and behind the audio. `--corpus FOLDER` adds your own valid `.wav` files.

12 and 20-bit samples sit at the top of 2 and 3 bytes, and the WAV header states how many bits count. The FLAC file may keep 12 bits or all 16.

**Refusing is allowed.** An encoder that ends with an error for a form of input it does not support passes. These files are counted by themselves and named. Three files have to be refused, because FLAC cannot hold them: a rate of 1,048,576 Hz, nine channels, and floating-point samples that no 32-bit integer is equal to. An encoder that refuses everything fails.

| Status | Meaning |
|---|---|
| 0 | pass |
| 1 | at least one fault; `report.json` names each case, and `failures/` keeps the WAV file and the FLAC file of the first hundred |
| 2 | the check could not run, for example because the command does not start |

A Rust program that panics ends with status 101, which counts as refusing. Let it abort if you want that counted as a crash.

## Told, not judged

- **Streamable subset:** how many files keep it (RFC 9639, section 7), and which rule the others do not keep. Some of the rates cannot be stated in a frame, so no encoder keeps it for every file.
- **Size and time**, beside the official program, on the files of `--corpus`. The time is the shortest of three runs for each file and contains the start of the program. `--level 8` compares with `flac -8`; choose the one that fits the setting in your command. The default is 5.

Use music that others can get too, so that the figures can be repeated. The [reference image](../reference-tools.md#the-flac-reference-image) has 64 common FLAC files under CC0; `flac -d` turns them into WAV files.

## How the check was checked

The tests run an encoder with planted faults: one wrong sample in the last block, with and without the right MD5, a wrong and a missing MD5, swapped channels, a lost short block, 24 bits cut to 16, a wrong rate, length, frame number, checksum, seek point and tag, a crash, a hang, and no output at all. Each one fails, and the same encoder without a fault passes.

The official program 1.5.0 passes as the encoder, with settings 5 and 8 and with the 64 common files as `--corpus`. It refuses 13 of the built-in files: those without samples, and seven rates above 65,535 Hz.

The built-in reader holds a whole file in memory, at most 2^28 samples with all channels counted. FLAC is the only format.

## See also

- [audio-verify](README.md): the check for decoders.
- [Disclosure policy](disclosure-policy.md): what to do when the check finds a security problem.
- [Command line options](../options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

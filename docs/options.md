[dsd-measure](../README.md) › [Documentation](README.md) › Command line options

# Command line options

Every command of the program. `dsd-measure COMMAND --help` lists the options of one command.

| Command | What it does |
|---|---|
| `quick` | measures one converter: the built-in reference, a known tool, or any command with `{input}` and `{output}` |
| `run` | runs a suite file (TOML) and writes `results.json` for each device |
| `measure` | measures a class A, B or C device given by a command, with free choice of rates and tests |
| `modcheck` | judges a modulator at DSD512 and DSD1024 against fixed limits; with `--source dsd64` a DSD-to-DSD converter |
| `null` | compares two WAV or AIFF files after aligning them, or one DSD file through two or more [decoders](#the-null-test) |
| `identical` | checks that two WAV, AIFF or FLAC files [hold the same samples](#the-same-samples) |
| `signals` | writes the test signals a run feeds a converter, with their hashes |
| `gate` | compares two results and fails when the new one is worse than its repeatability allows |
| `audio-verify` | checks that a [FLAC decoder is bit-exact](audio-verify/README.md) and survives damaged files |
| `flac-decode` | decodes a FLAC file with the strict reference reader into a WAV file |
| `dr` | dynamic range, loudness, peaks and clipping of a file or a folder (WAV, AIFF, DSF, DSDIFF) |
| `file` | level, dynamic range and spectrum of a DSF or DSDIFF file |
| `modulate` | turns a WAV or AIFF file into DSF with the reference modulator |
| `stimulus` | writes a sine through the reference modulator |
| `versions` | prints versions |

`quick`, `run` and `measure` do several tests at a time: one for each processor core, at most four, or as many as `--jobs` says. The figures do not depend on it. Each one takes memory: the quick profile at DSD64 needs about 0.25 GB with one job and 0.75 GB with four.

A wrong option or value ends with status 2 and a message that starts with `error:`. A file that cannot be read ends with status 1.

## The null test

<!-- docs-run: skip="needs a DSD file and two decoders" -->
```sh
dsd-measure null track.dsf reference@176400 "new=mydecoder {input} {output}" -o null-report
```

Every decoder gets the same file, and each is compared with the first. With only one named, the built-in reference decoder is the first. The result is `null-report/results.json`, and one line per pair on the terminal. A decoder is one of these:

- `reference` or `reference@RATE`: the built-in decoder.
- `ffmpeg`, `dsd2pcm` or `sox-dsd`: that program. `dsd2pcm:--filter fast` adds arguments.
- `NAME=COMMAND` with `{input}` and `{output}`. In front of the command, `dsd:` says that it writes DSD, `pcm44100:` (any rate) gives it PCM decoded from the file, and `dff:` gives it a DSDIFF file.
- The name of a `[[device]]` in the file given with `--suite`.

All outputs are held in memory: about 1.7 GB for five minutes of stereo at 352.8 kHz per decoder.

## The same samples

For anything that must not change the audio: a lossless codec, a container, a player that writes to a file, a stream.

<!-- docs-run: skip="needs two files" -->
```sh
dsd-measure identical original.flac captured.wav
```

Every sample is compared, as a value: 16-bit audio in a 24-bit file is the same audio. If the files differ, a shift of up to 10 seconds either way (`--max-shift SECONDS`) is searched, and the answer is one of these:

| Answer | Meaning | Status |
|---|---|---|
| `identical` | the same samples and the same length | 0 |
| `shifted` | all common samples are the same, but some are missing or added at the start or the end | 1; 0 with `--allow-silence` when all of these are silent |
| `different` | samples differ, or the sample rate or the number of channels does | 1 |

It names the first frame and channel that differ, how many frames differ, and the largest difference. `--json FILE` writes the same as JSON. Status 2 means that nothing was compared: a file cannot be read, or the reference holds only silence. 8-bit WAV files are not read yet.

Use a signal that does not repeat. A steady tone that lost whole periods looks the same as one that is shorter. A file that is not identical is held in memory, 8 bytes for each sample of each channel. To see how far apart two files of the same rate are after a change of level, use [`null`](#the-null-test).

## The suite file

<!-- docs-run: skip="an example, not a command" -->
```toml
[suite]
name = "two devices"
profile = "quick"
out = "report"

[[device]]
name = "my decoder"
adapter = "cli"
class = "A"
command = "mydecoder {input} {output}"

[[device]]
name = "reference decoder"
adapter = "reference"
class = "A"
```

| Key of `[[device]]` | For | Meaning |
|---|---|---|
| `name` | every device | its name and folder |
| `adapter` | every device | `reference` (the built-in one), `cli` (a command), or a known tool: `ffmpeg`, `dsd2pcm`, `sox-dsd` |
| `command` | not `reference` | the program with `{input}` and `{output}`, and `{rate}` for class B |
| `class` | every device | `A` (default), `B` or `C` |
| `dsd_rate` | every device | DSD rate in Hz, 2822400 by default |
| `rates` | class A and B | more DSD rates for the rate table; a class B command needs `{rate}` |
| `out_rate` | built-in class A | PCM rate it writes, 352800 by default |
| `target_rate` | class C | DSD rate it writes, 11289600 by default |
| `gain_db` | a command | gain in dB added to what the converter writes, to make up for a level it takes away |
| `source` | class B command | `dsd64` instead of `pcm` |
| `input_ext` | class A command | `dff` instead of `dsf` |
| `version` | a command | a command that prints the converter's version; its first line goes into the result |

`[suite]` takes `name`, `profile`, `out` and `in_rate`. Any other key, a value of the wrong kind, or a key that does nothing for the device is refused before anything is measured.

A converter that takes DSD and writes DSD can be measured as class B with `source = "dsd64"`: `{input}` is then a DSD64 file made by the reference modulator, so its figures include that first stage. To measure it alone, use class C.

Each device writes a folder named after it. Every character of the name except letters, digits, `-` and `_` becomes `-`, and two names that would share a folder are refused, also when they differ only in capitals. A suite file is a program: its commands run with your rights.

## See also

- [Library API](../crates/dsd-measure/API.md)
- [DSD512 and DSD1024](high-rates.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

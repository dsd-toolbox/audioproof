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
| `resampler` | measures a [PCM to PCM rate converter](#rate-converters) |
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

The comparison finds the delay, gain and polarity between two outputs and takes them away before it looks at the rest. They are in the result (`delay_us`, `gain_db`, `polarity_inverted`) and do not lower the null depth. For a check between two builds use `--gate`: it ends with status 1 when the gain is above 0.000001 dB, the delay above 0.001 microseconds, the polarity inverted, the null depth below 100 dB, the lengths different, or the alignment cannot be trusted. `--max-gain-db`, `--max-offset-us`, `--allow-inverted`, `--min-depth-db` and `--max-length-ms` change these limits. Only the shorter length is compared, and the result has both (`lengths`). With `--gain none` the gain is not looked for: a difference in level then shows in the null depth, and `--max-gain-db` has nothing to check.

All outputs are held in memory: about 1.7 GB for five minutes of stereo at 352.8 kHz per decoder.

## Rate converters

What a PCM to PCM converter (class D) does to the signal, for each pair of rates:

<!-- docs-run: skip="needs a converter" -->
```sh
dsd-measure resampler --command "sox {input} -b 32 {output} rate -v {rate}" --pairs 44100:48000 96000:44100 -o result.json
```

The command gets a 32-bit WAV file with one channel and writes a WAV file at `{rate}`. Without `--pairs` it is measured from 44100 to 48000 and 96000 Hz and back. `--reference` measures the built-in converter instead of a command.

| Figure | Meaning |
|---|---|
| pass band | highest and lowest level up to the band edge, relative to 1 kHz, and where the response is 0.1, 1 and 3 dB down. The band edge is 90 % of half the lower rate, at most 20 kHz |
| stop band | the lowest frequency from which on everything measured is at least 60 or 100 dB down. When the rate goes up, this is read from the nearest image of each tone |
| images | copies of a tone around multiples of the input rate, folded at half the output rate: the strongest one, and the strongest one that lands inside the band |
| aliases | tones above half the output rate that come back below it. Only possible when the rate goes down |
| impulse | how long the response rings before and after its peak, down to -60 dB. The JSON file has the samples |
| group delay | at 1 kHz, and how much it varies up to the band edge. A converter that does not remove the delay of its filter shows it here |
| gain | the level at 1 kHz, and whether the polarity is inverted |

**Nothing is judged.** There is no pass or fail, because no published limit for these figures is used here.

**Every figure has a floor or an error.** The floor of a level is the noise in the same output, so it includes the word length the converter writes. An integer output that is nearly silent hides whatever is below half a step, and that is then the floor. A level less than 16 dB above its floor is printed as `below`: it is an upper limit, not a measured image. The floor of the impulse response is the peak of the silence before it, or half a step.

**The measurement proves itself first.** Before each pair, a linear interpolation is measured the same way. Its images are strong, and a formula gives their level and phase. If one line is off by more than -140 dB of the tone, the pair is not measured.

What it cannot show:

- The response is measured at single tones: between 70 % and 120 % of half the lower rate they are 1 % of it apart, elsewhere wider. A narrow notch or peak between two tones is missed.
- One impulse shows one position between the samples. A converter by a ratio such as 160/147 has other positions with other samples. The levels come from the tones and include all of them.
- Harmonics are not listed, but everything that is not a tone, image or alias is summed for the 1 kHz tone (`noise_and_distortion_db`).
- The rates have to be from 8000 to 768000 Hz with a common divisor of at least 25 Hz.

Status 1 means that a pair could not be measured, for example because the output has another rate, is silent or is too short. The signal of a pair is held in memory.

## The gate

`dsd-measure gate OLD NEW` compares two results and ends with status 1 when a figure of the new one is worse than its repeatability allows.

**Nothing measured is never a pass.** The gate fails when a figure is missing in the old result, the new one or both. There are two exceptions: a figure that cannot exist for the device (only a class A device has alias images, and only below 352.8 kHz), and a figure you name with `--accept`, for example `--accept alias_tones.worst_image_db`. A test that failed, such as a converter that did not start or a silent output, is no result to compare: the gate refuses it.

Both results have to come from the same conditions: analysis version, device class, DSD rate, output rate, profile, tests, rate and source of the test signals. They are in `results.json` under `run` and `metrics`. `--scale 2` doubles what every figure may move.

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

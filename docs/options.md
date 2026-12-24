[audioproof](../README.md) › [Documentation](README.md) › Command line options

# Command line options

Every command and option of the `audioproof` program, version 0.3.0. A test compares this page with the help text of the program.

| Command | What it does |
|---|---|
| `quick` | measures one converter: the built-in reference, a known tool, or any command with `{input}` and `{output}` |
| `run` | runs a suite file (TOML) and writes `results.json` for each device |
| `measure` | measures a class A, B or C device given by a command, with free choice of rates and tests |
| `modcheck` | judges a modulator at DSD512 and DSD1024 against [fixed limits](#the-modulator-check); with `--source dsd64` a DSD to DSD converter |
| `null` | compares two WAV or AIFF files after aligning them, or one DSD file through two or more [decoders](#the-null-test) |
| `identical` | checks that two WAV, AIFF or FLAC files [hold the same samples](#the-same-samples) |
| `resampler` | measures a [PCM to PCM rate converter](#rate-converters) |
| `pcm-stage` | measures a [PCM to PCM stage that keeps the rate](#pcm-stages): bit depth, volume, equaliser, limiter |
| `signals` | writes the test signals a run feeds a converter, with their hashes |
| `stimuli` | makes the test signals again and compares them with the [published list](#the-published-test-signals) |
| `matrix` | measures with [other modulators and decoders](#the-matrix) than the built-in ones beside the device |
| `gate` | compares two results and [fails](#the-gate) when the new one is worse than its repeatability allows |
| `compare` | compares two results measured with [`--repeat`](#repeatability-intervals) and marks the figures that differ |
| `audio-verify` | checks that a [FLAC decoder is bit-exact](audio-verify/README.md) and survives damaged files |
| `flac-decode` | decodes a FLAC file with the strict reference reader into a WAV file |
| `dr` | dynamic range, loudness, peaks and clipping of a file or a folder (WAV, AIFF, DSF, DSDIFF) |
| `file` | level, dynamic range and spectrum of a DSF or DSDIFF file |
| `modulate` | turns a WAV or AIFF file into DSF with the reference modulator |
| `stimulus` | writes a sine through the reference modulator |
| `versions` | prints versions |

`quick`, `run` and `measure` do several tests at a time: one for each processor core, at most four, or as many as `--jobs` says. The figures do not depend on it. Each one takes memory: the quick profile at DSD64 needs about 0.25 GB with one job and 0.75 GB with four.

A wrong option or value ends with status 2 and a message that starts with `error:`. A file that cannot be read ends with status 1.

## Options of each command

`audioproof COMMAND --help` prints the same list. Every command also takes `--stats`, which prints the run time and the peak memory at the end, and `-h` or `--help`. `audioproof --version` prints the version.

Rates are in Hz: a DSD rate such as 2822400 (DSD64) or 11289600 (DSD256), a PCM rate such as 88200.

### quick

`audioproof quick CONVERTER`, where CONVERTER is `reference` (the built-in one), a known tool (`ffmpeg`, `dsd2pcm`, `sox-dsd`) or a name of your choice with `--command`.

| Option | Meaning |
|---|---|
| `--command COMMAND` | the converter, with `{input}` and `{output}`; run without a shell |
| `--class A\|B\|C` | device class (default A) |
| `--rate HZ` | DSD rate (default 2822400) |
| `--out-rate HZ` | built-in class A device: the PCM rate it writes (default 352800) |
| `--target-rate HZ` | class C: the DSD rate the converter writes (default 11289600) |
| `--source pcm\|dsd64` | class B: `dsd64` feeds DSD64 made by the reference modulator instead of PCM |
| `--in-rate HZ` | PCM rate of the test signals (default 88200) |
| `--profile quick\|full\|gate\|tiny` | how much is measured (default `quick`). `full` has longer signals and finer steps. `gate` runs four tests: the reference floor, levels, noise and alias tones. `tiny` is for the tests of the program |
| `-j`, `--jobs N` | tests at a time (default: one for each processor core, at most 4) |
| `--repeat N` | [repeatability intervals](#repeatability-intervals) over N runs, 8 or more |
| `-o`, `--out FOLDER` | folder for `results.json` and `plots/` (default `report`) |
| `--timeout SECONDS` | longest time the converter may take for one file (default 3600) |
| `--json` | progress on the standard error as one JSON object per line |

### run

`audioproof run SUITE`, where SUITE is a [suite file](#the-suite-file).

| Option | Meaning |
|---|---|
| `--profile quick\|full\|gate\|tiny` | instead of the profile in the file |
| `--only TEST ...` | run only these tests |
| `--repeat N` | [repeatability intervals](#repeatability-intervals) over N runs, 8 or more |
| `-j`, `--jobs N` | tests at a time |
| `-o`, `--out FOLDER` | instead of `out` in the file |
| `--timeout SECONDS` | longest time a converter may take for one file (default 3600) |
| `--json` | progress as JSON lines |

### measure

`audioproof measure --device DEVICE` measures one device and writes one JSON file.

| Option | Meaning |
|---|---|
| `--device DEVICE` | `reference`, a known tool, or a command with `{input}` and `{output}` |
| `--class A\|B\|C` | device class (default B) |
| `--rate HZ`, `--out-rate HZ`, `--target-rate HZ`, `--source pcm\|dsd64`, `--in-rate HZ` | as for [`quick`](#quick) |
| `--profile quick\|full\|gate\|tiny` | as for `quick` |
| `--only TEST ...` | run only these tests |
| `--rates HZ,HZ` | more DSD rates for the rate table |
| `--plots FOLDER` | write the SVG plots there |
| `-j`, `--jobs N`, `--repeat N`, `--timeout SECONDS`, `--json` | as for `quick` |
| `-o`, `--out FILE` | the result; without it, the result goes to the standard output |

### modcheck

See [the modulator check](#the-modulator-check).

| Option | Meaning |
|---|---|
| `--command COMMAND` | the modulator, with `{input}`, `{output}` and `{rate}` |
| `--reference` | measure the built-in reference modulator instead |
| `--compare A.json B.json` | compare the output bits recorded in two results |
| `--rates RATE ...` | `64`, `128`, `256`, `512`, `1024`, `512x48`, `1024x48` (48 kHz family) or a rate in Hz (default `512 1024`) |
| `--form gate\|full` | `full` adds seven limits (default `gate`) |
| `--source pcm\|dsd64` | what `{input}` is: a WAV file (default) or a DSD64 file made by the reference modulator |
| `--in-rate HZ` | PCM rate of the signals (default 88200) |
| `--stimuli FOLDER` | keep the input files there, and use the ones already there |
| `--gain-db DB` | level the modulator takes away on purpose, such as `6.0206` for half the level (default 0) |
| `-o`, `--out FOLDER` | folder for the result (default `modcheck`) |
| `--timeout SECONDS` | longest time the command may take for one file (default 3600) |
| `--json` | progress as JSON lines |

### null

`audioproof null A.wav B.wav` compares two WAV or AIFF files. `audioproof null FILE.dsf DECODER ...` sends one DSD file through [decoders](#the-null-test).

| Option | Meaning |
|---|---|
| `--source FILE` | the DSD file, instead of the first argument |
| `--device DECODER` | a decoder, instead of an argument; may be given more than once |
| `--suite FILE` | suite file whose `[[device]]` names can be used as decoders |
| `--trim-start SECONDS`, `--trim-end SECONDS` | left out at the start and the end (default 0.5 each) |
| `--start SECONDS`, `--duration SECONDS` | compare only this part (default: from 0 to the end) |
| `--max-delay SECONDS` | largest delay between the two that is searched (default 0.5) |
| `--polarity auto\|keep` | `keep` does not look for an inverted polarity (default `auto`) |
| `--gain match\|none` | `none` does not take a gain away (default `match`) |
| `--gate` | judge the result; status 1 when a limit is missed |
| `--max-gain-db DB`, `--max-offset-us US`, `--min-depth-db DB`, `--max-length-ms MS`, `--allow-inverted` | the limits of `--gate` (defaults 0.000001, 0.001, 100, 0, not allowed) |
| `--diff-wav FILE` | two WAV or AIFF files only: write the difference as a WAV file |
| `--diff-gain-db DB` | gain of that file (default 0) |
| `-o`, `--out FOLDER` | folder for `results.json` |
| `--timeout SECONDS` | longest time a decoder may take (default 3600) |
| `--json` | progress as JSON lines |

### identical

`audioproof identical REFERENCE TEST`. See [the same samples](#the-same-samples).

| Option | Meaning |
|---|---|
| `--max-shift SECONDS` | largest shift that is searched (default 10) |
| `--allow-silence` | pass as well when only silence is added or missing at the start or the end |
| `--json FILE` | write the result there |

### resampler

See [rate converters](#rate-converters).

| Option | Meaning |
|---|---|
| `--command COMMAND` | the converter, with `{input}`, `{output}` and `{rate}` |
| `--reference` | measure the built-in converter |
| `--pairs FROM:TO ...` | pairs of rates in Hz (default `44100:48000 48000:44100 44100:96000 96000:44100`) |
| `-o`, `--out FILE` | write every figure and curve to this JSON file |
| `--timeout SECONDS` | longest time the converter may take for one file (default 3600) |

### pcm-stage

See [PCM stages](#pcm-stages).

| Option | Meaning |
|---|---|
| `--command COMMAND` | the stage, with `{input}` and `{output}` |
| `--reference` | measure the built-in stage that changes nothing |
| `--rates HZ ...` | sample rates from 32000 to 768000 (default `44100 96000`) |
| `--target FILE` | a response to compare with |
| `-o`, `--out FILE` | write every figure and curve to this JSON file |
| `--timeout SECONDS` | longest time the stage may take for one file (default 3600) |

### signals

`audioproof signals FOLDER` writes the test signals of a run into FOLDER.

| Option | Meaning |
|---|---|
| `--class A\|B\|C` | for which class (default A) |
| `--profile quick\|full\|gate\|tiny` | of which profile (default `quick`) |
| `--rate HZ` | PCM rate of the signals (default 88200) |
| `--only TEST ...` | only the signals of these tests |

### stimuli

See [the published test signals](#the-published-test-signals).

| Option | Meaning |
|---|---|
| `--check FILE` | compare with this list instead of the published one |
| `--write FILE` | write the list of this machine instead of comparing |
| `--strict-dsd` | fail when a DSD file differs |
| `-j`, `--jobs N` | files at a time |
| `--json` | progress as JSON lines |

### matrix

See [the matrix](#the-matrix).

| Option | Meaning |
|---|---|
| `--decoder DECODER` | a class A device: `ffmpeg`, `dsd2pcm`, `sox-dsd` or `NAME=COMMAND`; may be given more than once |
| `--modulator NAME=COMMAND` | a class B device; may be given more than once |
| `--rate HZ` | DSD rate (default 2822400) |
| `--sox PROGRAM`, `--ffmpeg PROGRAM` | where SoX-DSD and ffmpeg are (default: on the search path) |
| `--without sox\|ffmpeg` | leave the rows of this tool out |
| `-o`, `--out FILE` | write the figures as JSON |
| `--timeout SECONDS` | longest time a converter may take for one file (default 3600) |
| `--json` | progress as JSON lines |

### gate

`audioproof gate OLD NEW`. See [the gate](#the-gate).

| Option | Meaning |
|---|---|
| `--scale FACTOR` | multiplies what every figure may move (default 1) |
| `--accept FIGURE` | a figure that may be missing; may be given more than once |
| `--json FILE` | write the rows there |

### compare

`audioproof compare OLD NEW`. See [repeatability intervals](#repeatability-intervals).

| Option | Meaning |
|---|---|
| `--json FILE` | write the rows there |

### audio-verify

See [audio-verify](audio-verify/README.md).

| Option | Meaning |
|---|---|
| `--command COMMAND` | the decoder, with `{input}` and `{output}` |
| `--codec flac` | the codec; FLAC is the only one |
| `--corpus FOLDER` | more `.flac` files, all of them valid |
| `--fuzz N` | number of files with random damage (default 200) |
| `--seed N` | seed of the random damage (default 1) |
| `--corrupt-per-file N` | flipped bits for each file (default 24) |
| `--timeout SECONDS` | longest time for one file (default 30) |
| `-o`, `--out FOLDER` | report folder (default `audio-verify`) |

### flac-decode

`audioproof flac-decode INPUT.flac OUTPUT.wav`. It reads files with 4 to 24 bits for each sample; any other file ends with `unsupported stream` and status 1. No options of its own.

| Option | Meaning |
|---|---|
| `--stats` | as for every command |

### dr

`audioproof dr PATH`, a file or a folder.

| Option | Meaning |
|---|---|
| `-o`, `--out FILE` | write the result as JSON |
| `--json` | progress as JSON lines |

### file

`audioproof file PATH`, a DSF or DSDIFF file.

| Option | Meaning |
|---|---|
| `--no-spectrum` | leave the spectrum out |
| `-o`, `--out FILE` | write the result there instead of the standard output |
| `--json` | progress as JSON lines |

### modulate

`audioproof modulate INPUT OUTPUT.dsf [RATE]`. INPUT is a WAV or AIFF file; RATE is the DSD rate in Hz (default 11289600, DSD256).

| Option | Meaning |
|---|---|
| `--json` | progress as JSON lines |

### stimulus

`audioproof stimulus --out FILE` writes a sine as a DSD file.

| Option | Meaning |
|---|---|
| `-o`, `--out FILE` | the DSF or DSDIFF file |
| `--rate HZ` | DSD rate (default 2822400) |
| `--seconds S` | length (default 10) |
| `--freq HZ` | frequency (default 1000) |
| `--level DBFS` | level (default -6.02, which is 0 dB SACD) |
| `--json` | progress as JSON lines |

### versions

`audioproof versions` prints the version of the program. No options of its own.

| Option | Meaning |
|---|---|
| `--stats` | as for every command |


## Repeatability intervals

<!-- docs-run: skip="needs a converter, and takes several times as long as one run" -->
```sh
audioproof quick mydecoder --command "mydecoder {input} {output}" --repeat 8 --out old
audioproof quick mydecoder --command "mydecoder-new {input} {output}" --repeat 8 --out new
audioproof compare old new
```

`--repeat N` (`quick`, `measure`, `run`) measures over N realisations of the test signals, 8 or more. Each has another dither seed, tone phase, sub-sample offset and record start. The table then gives each figure as `x +- y dB`: the median, and the distance to the farthest run. Only the tests behind the table run again. `results.json` holds the intervals in `metrics.repeatability`; its other figures are those of the first run, the same as without the option.

`compare OLD NEW` takes two result files or folders. The verdict of a figure is one of these:

| Verdict | Meaning |
|---|---|
| `worse`, `better` | the intervals do not overlap |
| `not told apart` | the intervals overlap or touch |
| `at the floor` | both figures are within 6 dB of the floor of the reference chain or beyond it, and if the intervals are apart, the less good one with every run |
| `floor not known` | the intervals do not overlap, but no floor was measured for this figure |
| `too uneven` | the intervals overlap only because they are wider than 20 dB together, for example when a converter was mute in one run |
| `not in both` | one result does not have the figure |

When only one of the two is at the floor, the change reads `or more`: the floor hides how good that one is, so the true difference is at least as large.

The status is 0 when no figure is worse, 1 when one is, and 2 when none is worse but one could not be compared. Results that do not belong together are refused with status 1: another DSD rate, class, profile, input rate, output rate or analysis version, a failed test, or no intervals. `compare` finds small differences; `gate` is the check for a release, with fixed tolerances. `--json FILE` writes the rows.

`measure`, `quick` and `run` end with status 1 when a test failed, when a test you named with `--only` could not be measured, and when nothing was measured at all. A test that does not exist for the device, such as alias images of a modulator, is named and does no harm. A converter has failed when it does not start, ends with an error, writes another DSD rate than it was asked for, another number of channels, or far too little or too much sound. After an hour it is stopped; `--timeout SECONDS` changes that.

## The null test

<!-- docs-run: skip="needs a DSD file and two decoders" -->
```sh
audioproof null track.dsf reference@176400 "new=mydecoder {input} {output}" -o null-report
```

Every decoder gets the same file, and each is compared with the first. All of them have to write the same sample rate. With only one named, the built-in reference decoder is the first. The result is `null-report/results.json`, and one line per pair on the terminal. A decoder is one of these:

- `reference` or `reference@RATE`: the built-in decoder.
- `ffmpeg`, `dsd2pcm` or `sox-dsd`: that program. `dsd2pcm:--filter fast` adds arguments.
- `NAME=COMMAND` with `{input}` and `{output}`. In front of the command, `dsd:` says that it writes DSD, `pcm44100:` (any rate) gives it PCM decoded from the file, and `dff:` gives it a DSDIFF file.
- The name of a `[[device]]` in the file given with `--suite`.

The comparison finds the delay, gain and polarity between two outputs and takes them away before it looks at the rest. They are in the result (`delay_us`, `gain_db`, `polarity_inverted`) and do not lower the null depth. For a check between two builds use `--gate`: it ends with status 1 when the gain is above 0.000001 dB, the delay above 0.001 microseconds, the polarity inverted, the null depth below 100 dB, the lengths different, or the alignment cannot be trusted. `--max-gain-db`, `--max-offset-us`, `--allow-inverted`, `--min-depth-db` and `--max-length-ms` change these limits. Only the shorter length is compared, and the result has both (`lengths`). With `--gain none` the gain is not looked for: a difference in level then shows in the null depth, and `--max-gain-db` has nothing to check.

All outputs are held in memory: about 1.7 GB for five minutes of stereo at 352.8 kHz per decoder.

## The same samples

For anything that must not change the audio: a lossless codec, a container, a player that writes to a file, a stream.

<!-- docs-run: skip="needs two files" -->
```sh
audioproof identical original.flac captured.wav
```

Every sample is compared, as a value: 16-bit audio in a 24-bit file is the same audio. If the files differ, a shift of up to 10 seconds either way (`--max-shift SECONDS`) is searched, and the answer is one of these:

| Answer | Meaning | Status |
|---|---|---|
| `identical` | the same samples and the same length | 0 |
| `shifted` | all common samples are the same, but some are missing or added at the start or the end | 1; 0 with `--allow-silence` when all of these are silent |
| `different` | samples differ, or the sample rate or the number of channels does | 1 |

It names the first frame and channel that differ, how many frames differ, and the largest difference. `--json FILE` writes the same as JSON. Status 2 means that nothing was compared: a file cannot be read, or the reference holds only silence. 8-bit WAV files are not read yet.

Use a signal that does not repeat. A steady tone that lost whole periods looks the same as one that is shorter. A file that is not identical is held in memory, 8 bytes for each sample of each channel. To see how far apart two files of the same rate are after a change of level, use [`null`](#the-null-test).

## The published test signals

The program carries the SHA-256 of every file the quick profile feeds a class A and a class B device at DSD64 ([the list](../crates/audioproof/data/stimuli.sha256): 42 WAV and 41 DSF files).

<!-- docs-run: skip="needs a built audioproof" -->
```sh
audioproof stimuli
audioproof signals A --class A
audioproof signals B --class B
```

The first command makes the files, compares them with the list and deletes them. The other two write them into the folders `A` and `B`, about 70 MB each; `sha256sum -c` reads the list from the folder above.

- **PCM files** have to be the same. 40 of them are byte for byte those of the Python version 0.1.4; the two others are the tones that show the level of the converter.
- **DSD files** are the bits of the reference modulator, which is chaotic: one part in 10^14 at its input writes another stream with the same statistics. Another processor or system may write other bits. A difference is reported, and fails only with `--strict-dsd`.

`--check FILE` compares with another list, and `--write FILE` writes the list of this machine. Status 1 means a difference that counts. The list was made on Linux x86-64; nothing is claimed for a system that was not checked.

## The matrix

<!-- docs-run: skip="needs a built audioproof and a converter" -->
```sh
audioproof matrix --decoder "old=mydecoder {input} {output}" --modulator "new=mymodulator {input} {output}" -o matrix.json
```

`quick` measures a decoder with DSD from one modulator, ours, and a modulator through one decoder, ours. The matrix changes that part:

| Device | Is measured with |
|---|---|
| Class A (`--decoder`) | test signals from the built-in modulator, a plain 5th-order loop, and SoX-DSD (`sdm-8`) |
| Class B (`--modulator`) | its DSD read back by the built-in decoder, SoX-DSD, and ffmpeg |

The built-in decoder and modulator are always in the table, as the figure to compare with. A tool that is not installed is named under the table, and the run is incomplete: status 1, as for a row that fails. If you do not want the rows of a tool, say so with `--without sox` or `--without ffmpeg`; `complete` in the JSON file says whether every row that was asked for has its figures. `--sox` and `--ffmpeg` name the programs when they are not on the search path; the usual SoX has no DSD and counts as not installed. `--decoder` takes a decoder as the [null test](#the-null-test) does, without `dsd:` and `pcm44100:`. `--rate` sets the DSD rate.

Each row has the gain, SINAD, THD and dynamic range of a 1 kHz tone, and the intermodulation of 19 and 20 kHz, from two seconds of each signal. Compare within the table: it is a shorter measurement than `quick`. One run with ffmpeg 8.1.4 and SoX-DSD on Linux x86-64, 2026-12-24, DSD64:

| Device | With | SINAD (dB) | THD (dB) | DR(A) (dB) | IMD (dB) |
|---|---|---:|---:|---:|---:|
| reference decoder | signals from the built-in modulator | 146.8 | -163.0 | 151.6 | -135.7 |
| reference decoder | signals from the 5th-order loop | 120.9 | -131.5 | 124.9 | -118.4 |
| reference decoder | signals from SoX-DSD | 140.9 | -155.1 | 145.3 | -145.4 |
| reference modulator | read back by the built-in decoder | 146.8 | -163.0 | 151.6 | -135.7 |
| reference modulator | read back by SoX-DSD | 146.2 | -162.6 | 150.6 | -135.7 |
| reference modulator | read back by ffmpeg | 146.6 | -163.1 | 151.4 | -135.7 |

The first three rows show the modulators, not the decoder: a decoder cannot read better than the signal it gets.

With the built-in modulator the IMD of about -134 dB is noise of the test signal, not distortion of the device. It moves by up to 2.6 dB when the input changes in its last digit, so it also differs between systems: -135.7 dB in the table, -134.8 dB on Windows, -134.3 dB on 64-bit ARM. SINAD and DR(A) moved by 0.5 dB at most, THD by 1.9 dB. A difference of this size between two rows says nothing about the device.

## Rate converters

What a PCM to PCM converter (class D) does to the signal, for each pair of rates:

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof resampler --command "sox {input} -b 32 {output} rate -v {rate}" --pairs 44100:48000 96000:44100 -o result.json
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

## PCM stages

What a PCM to PCM stage that keeps the sample rate (class E) does to the signal, for each rate: a reduction of the bit depth with or without dither, a volume control, an equaliser, a limiter.

<!-- docs-run: skip="needs a stage" -->
```sh
audioproof pcm-stage --command "sox {input} -b 16 {output}" --rates 44100 96000 --target curve.txt -o result.json
```

The command gets a 32-bit WAV file with one channel and writes a WAV file at the same rate, also with one channel. Without `--rates` it is measured at 44100 and 96000 Hz; a rate has to be from 32000 to 768000 Hz. `--reference` measures a built-in stage that changes nothing, which shows what the measurement itself leaves at each rate.

| Figure | Meaning |
|---|---|
| gain | the level at 1 kHz and -20 dBFS, whether the polarity is inverted, and the phase at 1 kHz once the delay is taken out |
| delay | in samples, from an impulse. Up to 0.2 s early and 0.4 s late |
| levels | for 1 kHz tones at -1, -3, -6, -10, -20, -30, -40, -50, -60, -70, -80, -90, -95 and -100 dBFS: the output level and its error against the gain |
| linearity | the lowest input level above -20 dBFS and the highest one below it at which the output is more than 0.1 dB behind the gain. A clipper or limiter shows above, a level step of a plain rounding below |
| harmonics | the 2nd to the 9th harmonic of the tones at -1, -60, -80, -90 and -100 dBFS, each and as the root of the sum of squares. Missing dither shows at the low levels, clipping at -1 dBFS |
| noise | from 20 Hz to 20 kHz (0.45 of the rate when that is lower), unweighted and A-weighted, next to a 1 kHz tone at -60 dBFS with the tone left out, and for a silent input; and for both the density in each third octave, in which noise shaping shows |
| response | at 31 tones from 20 Hz to 20 kHz or 0.45 of the rate, relative to 1 kHz, at -20 dBFS |

Noise, harmonics and their floors are referred to the input: the gain at 1 kHz is taken out, and stated beside them (`referred_to_input_gain_db`). A stage that turns the level down does not look better for it, and the floor of an integer output rises with the attenuation. The `levels` rows are output levels, and their error is against the gain.

Levels are in dBFS of the peak, as a sine at full scale is 0 dB; a noise level is in dBFS of the root of the mean square, with a full-scale sine at 0 dB.

**A silent input** is stated plainly: the output is exactly zero, so no dither or noise is added, or it is not zero and noise is present, or it is no more than the rounding of the output file.

**Target.** `--target FILE` holds lines `HZ,DB`: a frequency and a response relative to 1 kHz. A `#` starts a comment. The frequencies have to rise, and the target is a straight line over log frequency between its points. The result is the largest deviation of the measured response from it, and where. A measured frequency outside the points of the target is not compared. The target is your own statement, so the deviation is reported and not judged. A file that cannot be read is a usage error with status 2; one that holds nothing usable is status 1.

**Nothing is judged.** There is no pass or fail, because no published limit for these figures is used. Status 0 means that everything asked for was measured. Status 1 means that a rate could not be measured, and the reason is in `errors` and on the standard error. A silent output, the wrong rate or channel count, an output that is more than half a second shorter or longer than the input, a value that is not a number, and a stage that crashes, hangs or writes nothing are such errors and never a figure. The signal of a rate is held in memory: 0.23 GB at 96 kHz and 1.6 GB at 768 kHz.

**Every figure has a floor.** `floor_db` is the noise in the same bin, or the rounding of the output file when that is larger. A level less than 12 dB above its floor, and a noise level less than 3 dB above the rounding of the output file, has `at_floor` set: it is an upper limit and not a measured line. The table prints it with a less-than sign. The 32-bit input file has its own rounding at -186 dBFS, and every floor includes it.

**The measurement proves itself first.** Before a command is measured, a built-in stage with a known fault goes the same way: it is delayed by 7 samples, inverted, and then y = x + 0.1 x² + 0.1 x³. For a tone of amplitude A a formula gives the tone, the second and the third harmonic and nothing above, and the noise next to a tone with its A-weighting and one third octave follows from them. If one differs by more than -180 dBFS, or 0.1 % of the noise, the rate is not measured. A rounding to 16 bits has no such formula; it is measured against a simulation in the tests.

What it cannot show:

- The tones are steady. A limiter or compressor with an attack or release time is measured in its steady state; its time behaviour is not shown.
- A stage that lowers the level so far that the impulse (-6 dBFS) is less than four times the noise before it is not measured: about 78 dB for a 16-bit output, 114 dB for a float one.
- The lowest third octaves hold only a few bins (3 at 20 Hz), so their density is uncertain by several dB.
- The response is measured at single tones at -20 dBFS. A stage whose response depends on the level is shown at that level only; the levels table shows the gain at the others at 1 kHz.
- The delay is found in whole samples. A stage that delays by a part of a sample shows the rest as a phase.

## The gate

`audioproof gate OLD NEW` compares two results and ends with status 1 when a figure of the new one is worse than its repeatability allows.

**Nothing measured is never a pass.** The gate fails when a figure is missing in the old result, the new one or both. There are two exceptions: a figure that cannot exist for the device (only a class A device has alias images, and only below 352.8 kHz), and a figure you name with `--accept`, for example `--accept alias_tones.worst_image_db`. A test that failed, such as a converter that did not start or a silent output, is no result to compare: the gate refuses it.

Both results have to come from the same conditions: analysis version, device class, DSD rate, output rate, profile, tests, rate and source of the test signals. They are in `results.json` under `run` and `metrics`. `--scale 2` doubles what every figure may move.

## The modulator check

<!-- docs-run: skip="needs a modulator to measure; MODULATOR stands for its program" -->
```sh
audioproof modcheck --command "MODULATOR {input} {output} --rate {rate}" --rates 512 1024 -o modcheck
```

`modcheck` judges a PCM to DSD modulator at DSD512 and DSD1024 against fixed limits. `{input}` is a stereo 32-bit WAV file at 88.2 kHz, `{output}` the DSF file the modulator must write, and `{rate}` the DSD rate in Hz. The command runs once for each signal and rate, without a shell. The result is `modcheck/modcheck.json` with every figure, its limit and its verdict, and `modcheck/modcheck.md` with one table.

| Status | Meaning |
|---|---|
| 0 | every judged rate meets every limit |
| 1 | a limit is missed, a signal could not be measured, or no rate of DSD512 or above was measured |
| 2 | a bad option |

Rates of DSD512 and above are judged. A lower rate is measured with the same signals and printed in the same table, and does not decide the status.

Every signal goes to both channels. The DSD is decoded by the built-in decoder to 352.8 kHz (384 kHz in the 48 kHz family). 0 dB SACD is a sine at half of full modulation, -6.02 dBFS.

| Figure | Limit |
|---|---|
| Level at 1 kHz, 0 dB SACD, with `--gain-db` | within 0.1 dB |
| Noise with zero input, 20 Hz to 20, 50 and 100 kHz | at most -140, -130 and -120 dBFS |
| Dynamic range (-60 dB method), 20 Hz to 20, 50 and 100 kHz | at least 134, 124 and 114 dB |
| THD+N and THD (harmonics 2 to 9), 1 kHz at 0 dB SACD | at most -130 and -135 dB |
| THD+N and THD, 1 kHz at -20 dB SACD | at most -110 dB each |
| THD+N, 1 kHz at the peak level (+3.1 dB SACD) | at most -125 dB |
| Bitstream at the peak level | no 28 bits in a row are equal |
| IMD, 19 and 20 kHz; IMD, 60 Hz and 7 kHz 4:1 | at most -125 dB each |
| Largest idle tone with zero input, 20 Hz to 20 kHz and 20 to 100 kHz | at most -140 and -130 dBFS |
| Largest spurious tone with a 1 kHz tone at -100 dB SACD on a DC offset, same bands | at most -140 and -130 dBFS |
| DC with zero input | at most -120 dBFS |
| Level error at -60 and at -100 dB SACD | within 0.5 dB |
| Dynamic range lost 0.5 s after a 50 ms burst at digital full scale | at most 3 dB |
| Bitstream after the burst | no 28 bits in a row are equal, from 0.1 s after it |
| Noise from 100 kHz to 1 MHz with zero input, from the bits themselves | at most -25 dBFS |
| Passband ripple and group delay variation, 20 Hz to 20 kHz | at most 0.1 dB and 50 microseconds |
| Polarity | kept |
| Channel gain and phase difference at 1 kHz | within 0.01 dB and 0.1 degrees |
| Two runs of the same tone | the same bits |
| `--form full`: multitone distortion-free range to 20 kHz (44.1 kHz family only) | at least 120 dB |
| `--form full`: largest level error from -20 to -100 dB SACD | within 0.5 dB |
| `--form full`: THD+N at 100 Hz, 10 kHz and 19.9 kHz, 0 dB SACD | at most -130 dB each |
| `--form full`: a 20 s hold at the peak level | no 28 bits in a row are equal; THD+N drifts by 1 dB at most |

[Accuracy](accuracy.md#where-the-limits-come-from) says why the limits have these values.

- **A DSD to DSD converter:** `--source dsd64` feeds DSD64 files made by the reference modulator. The source files are measured first. Each noise and distortion limit then becomes the limit plus the source's own figure, added as powers, plus 0.5 dB.
- **The floor of the check:** `--reference` measures the built-in modulator with the same signals. It also reads back two planted faults, a third harmonic at -110 dB and the noise of an 18-bit dither, each within 0.5 dB. The two rows after the burst are left out: the built-in modulator has no overload protection. The program does not mark a device figure that is close to this floor; compare the two tables yourself, with a `--reference` run from the same machine.
- **The same bits on two machines:** run the check on both with `--stimuli FOLDER` and the same folder, then `audioproof modcheck --compare A.json B.json`. Status 0 means that every output is bit for bit the same, 1 that one differs, 2 that not everything could be compared.
- **A modulator with random dither** fails the last gate row by design. Seed it.
- **The built-in modulator does not give the same bits on x86-64 and aarch64.** [Accuracy](accuracy.md#what-is-not-claimed) has the figures.
- **Not covered:** crosstalk (both channels carry the same signal), a DSD source other than DSD64, and the repeatability of these figures. Read a figure close to its limit with that in mind.

## The suite file

<!-- docs-run: skip="an example, not a command" -->
```toml
[suite]
name = "two devices"
profile = "quick"
repeat = 8      # optional: intervals over 8 realisations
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
| `adapter` | a device without `command` | `reference` (the built-in one), or a known tool: `ffmpeg`, `dsd2pcm`, `sox-dsd`. `cli` says that there is a `command`, and may be left out |
| `command` | not `reference` | the program with `{input}` and `{output}`, and `{rate}` for class B |
| `class` | every device | `A` (default), `B` or `C` |
| `dsd_rate` | every device | DSD rate in Hz, 2822400 by default |
| `rates` | class A and B | more DSD rates for the rate table; a class B command needs `{rate}` |
| `out_rate` | built-in class A | PCM rate it writes, 352800 by default |
| `target_rate` | class C | DSD rate it writes, 11289600 by default |
| `gain_db` | a command | gain in dB that makes up for a level the converter takes away on purpose. It is checked: what is left is reported as `gain_error_db`. [No figure depends on it](accuracy.md#what-the-figures-refer-to) |
| `source` | class B command | `dsd64` instead of `pcm` |
| `input_ext` | class A command | `dff` instead of `dsf` |
| `version` | a command | a command that prints the converter's version; its first line goes into the result |

`[suite]` takes `name`, `profile`, `out`, `in_rate` (PCM rate of the test signals, 88200 by default) and `repeat`. Any other key, a value of the wrong kind, a key that does nothing for the device, or a device with neither `command` nor `adapter` is refused before anything is measured.

A converter that takes DSD and writes DSD can be measured as class B with `source = "dsd64"`: `{input}` is then a DSD64 file made by the reference modulator, so its figures include that first stage. To measure it alone, use class C.

On Windows, put a command with a path between three single quotes. In a text with double quotes, TOML reads `\` as the start of a special character:

<!-- docs-run: skip="an example, not a command" -->
```toml
command = '''"C:\Program Files\My Decoder\decode.exe" {input} {output}'''
```

Each device writes a folder named after it. Every character of the name except letters, digits, `-` and `_` becomes `-`, and two names that would share a folder are refused, also when they differ only in capitals. A suite file is a program: its commands run with your rights.

## See also

- [User guide](user-guide.md)
- [Accuracy](accuracy.md)
- [Library](library.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

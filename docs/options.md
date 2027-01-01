[audioproof](../README.md) › [Documentation](README.md) › Command line options

# Command line options

Every command and option of the `audioproof` program, version 0.5.0 and `main` after it. A test compares this page with the help text of the program.

| Command | What it does |
|---|---|
| `quick` | measures one converter: the built-in reference, a known tool, or any command with `{input}` and `{output}` |
| `run` | runs a suite file (TOML) and writes `results.json` for each device |
| `compare-devices` | measures every converter of a suite file with the same signals and makes [one table](#many-converters-in-one-table) of them |
| `measure` | measures a class A, B or C device given by a command, with free choice of rates and tests |
| `modcheck` | judges a modulator at DSD512 and DSD1024 against [fixed limits](#the-modulator-check); with `--source` a [DSD to DSD converter](#a-dsd-source), with `--noise-modulation` the [noise against the level](#the-noise-against-the-level) |
| `null` | compares two WAV or AIFF files after aligning them, or one DSD file through two or more [decoders](#the-null-test) |
| `identical` | checks that two WAV, AIFF or FLAC files [hold the same samples](#the-same-samples) |
| `listener` | says how good a changed sound [seems to a listener](#how-it-seems-to-a-listener), beside what is measured |
| `voice` | says [what is wrong with a separated or borrowed voice](#what-is-wrong-with-a-voice), and where, without its original |
| `resampler` | measures a [PCM to PCM rate converter](#rate-converters) |
| `pcm-stage` | measures a [PCM to PCM stage that keeps the rate](#pcm-stages): bit depth, volume, equaliser, limiter |
| `signals` | writes the test signals a run feeds a converter, with their hashes |
| `stimuli` | makes the test signals again and compares them with the [published list](#the-published-test-signals) |
| `matrix` | measures with [other modulators and decoders](#the-matrix) than the built-in ones beside the device |
| `gate` | compares two results and [fails](#the-gate) when the new one is worse than its repeatability allows |
| `compare` | compares two results measured with [`--repeat`](#repeatability-intervals) and marks the figures that differ |
| `audio-verify` | checks that a [FLAC decoder is bit-exact](audio-verify/README.md) and survives damaged files; with `--encoder`, that a [FLAC encoder is lossless](audio-verify/encoder.md) |
| `flac-decode` | decodes a FLAC file with the strict reference reader into a WAV file |
| `dr` | dynamic range, loudness, peaks and clipping of a file or a folder (WAV, AIFF, DSF, DSDIFF) |
| `file` | level, dynamic range and spectrum of a DSF or DSDIFF file |
| `modulate` | turns a WAV or AIFF file into DSF with the reference modulator |
| `stimulus` | writes a sine through the reference modulator |
| `versions` | prints versions |

`quick`, `run` and `measure` do several tests at a time: one for each processor core, at most four, or as many as `--jobs` says. The figures do not depend on it. Each one takes memory: the quick profile at DSD64 needs about 0.25 GB with one job and 0.75 GB with four, and each converter that runs as a command needs its own.

On Linux, fewer tests run side by side when memory is short, also with `--jobs`. The first, short run of a converter shows what it needs, and from then on one is started beside others only when there is room for it. The memory limit of a container or a service counts (control groups, version 2). In such a group, files that were read lately count as used, so more may be held back there than is needed. When fewer converted side by side than asked, the terminal says how many, and `results.json` has it under `jobs`; with `--repeat` or `--channels 2` it is the number of the run that had the fewest. This is an estimate: a converter that suddenly needs much more can still run out of memory.

A converter that is killed (signal 9, or status 137 from a shell or a container) is reported as out of memory. When the system has not counted such a kill, the message says "most likely".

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
| `--source pcm\|dsd64\|dsd128\|dsd256` | class B: a DSD rate feeds DSD made by the reference modulator instead of PCM (default `pcm`) |
| `--in-rate HZ` | PCM rate of the test signals (default 88200) |
| `--input-format FORMAT` | class B: `pcm16`, `pcm24`, `pcm32` (default), `float32` or `float64`, the samples of the WAV files the converter reads ([the format of the test files](#the-format-of-the-test-files)) |
| `--stop-band 160\|220` | class B and C: stop band in dB of the decoder that reads the output (default 160; [when to use 220](#the-stop-band-of-the-decoder)) |
| `--reference-modulator usual\|look-ahead` | class A at DSD64: the modulator that writes the DSD the converter reads (default `usual`; [when to use the other](#the-modulator-that-feeds-a-decoder)) |
| `--channels N` | `2`: feed the converter stereo, with another signal in each channel, measure both and report the less good one ([two channels](#two-channels)) |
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

### compare-devices

`audioproof compare-devices SUITE`, where SUITE is a [suite file](#the-suite-file). See [many converters in one table](#many-converters-in-one-table).

| Option | Meaning |
|---|---|
| `--sort sinad\|thd\|dr\|noise\|imd\|images\|speed\|memory` | the column to sort by, best first (default `sinad`) |
| `--format markdown\|csv\|json` | what is printed (default `markdown`) |
| `--profile quick\|full\|gate\|tiny` | instead of the profile in the file |
| `-j`, `--jobs N` | tests at a time |
| `--repeat N` | [repeatability intervals](#repeatability-intervals) over N runs, 8 or more |
| `-o`, `--out FOLDER` | write `comparison.md`, `comparison.csv` and `comparison.json` into this folder as well |
| `--timeout SECONDS` | longest time a converter may take for one file (default 3600) |
| `--json` | progress as JSON lines |

### measure

`audioproof measure --device DEVICE` measures one device and writes one JSON file.

| Option | Meaning |
|---|---|
| `--device DEVICE` | `reference`, a known tool, or a command with `{input}` and `{output}` |
| `--class A\|B\|C` | device class (default B) |
| `--rate HZ`, `--out-rate HZ`, `--target-rate HZ`, `--source SOURCE`, `--in-rate HZ`, `--input-format FORMAT`, `--stop-band 160\|220`, `--reference-modulator usual\|look-ahead` | as for [`quick`](#quick) |
| `--profile quick\|full\|gate\|tiny` | as for `quick` |
| `--only TEST ...` | run only these tests |
| `--channels N` | `2`: feed the converter stereo, with another signal in each channel, measure both and report the less good one ([two channels](#two-channels)) |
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
| `--source pcm\|dsd64\|dsd128\|dsd256` | what `{input}` is: a WAV file (default) or a DSD file of that rate made by the reference modulator ([a DSD source](#a-dsd-source)) |
| `--in-rate HZ` | PCM rate of the signals (default 88200) |
| `--stimuli FOLDER` | keep the input files there, and use the ones already there; not with `--reference` |
| `--gain-db DB` | level the modulator takes away on purpose, such as `6.0206` for half the level (default 0) |
| `--at-loop` | raise the test signals by `--gain-db` instead of the output ([the level at the loop](#the-level-at-the-loop)) |
| `--input-format pcm32\|float64` | the samples of the WAV files the command reads (default `pcm32`; `--at-loop` always writes `float64`) |
| `--stop-band 160\|220` | stop band in dB of the [decoder that reads the output](#the-stop-band-of-the-decoder), also for the floors (default 160, with which the limits were set) |
| `--noise-modulation` | read [the noise against the level](#the-noise-against-the-level) too |
| `--no-floor` | leave out [the floors beside the figures](#the-floor-beside-every-figure) and the time they take |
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

### listener

`audioproof listener REFERENCE CHANGED [CHANGED ...]`. See [how it seems to a listener](#how-it-seems-to-a-listener).

| Option | Meaning |
|---|---|
| `--seabass COMMAND` | the command that starts Seabass, for the score of the 2f model |
| `--min-visqol SCORE` | status 1 when a file gets less from ViSQOL; at most 4.73 |
| `--min-2f SCORE` | status 1 when a file gets less from the 2f model, 0 to 100; needs `--seabass` |
| `-j`, `--jobs N` | files Seabass scores at a time (default: one for each processor core, at most 4) |
| `--timeout SECONDS` | longest time Seabass may take for one file (default 3600) |
| `--json FILE` | write the result there |

### voice

`audioproof voice VOICE`. See [what is wrong with a voice](#what-is-wrong-with-a-voice).

| Option | Meaning |
|---|---|
| `--bed FILE` | what plays below the voice, from the same moment on |
| `--own-voice FILE` | the same voice in its own song, to compare sharpness and level with |
| `--own-bed FILE` | what plays below the voice in its own song; needs `--own-voice` |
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
| `--channels N` | `2`: feed the stage stereo and measure both channels ([two channels](#two-channels)) |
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
| `--in-rate HZ` | PCM rate the class B devices are fed with: `44100`, `88200` (default), `176400` or `352800` |
| `--channels N` | `2`: feed every device stereo, with the same signal in both channels, and measure the left one |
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
| `--command COMMAND` | the decoder or encoder, with `{input}` and `{output}` |
| `--encoder` | the command is an encoder: `{input}` is a WAV file, `{output}` the FLAC file ([encoders](audio-verify/encoder.md)) |
| `--flac COMMAND` | with `--encoder`: the official FLAC program, 1.4.0 or newer, the second reader (default: `flac`, if it is there) |
| `--level N` | with `--encoder`: setting 0 to 8 of the official program for size and time, compared on `--corpus` (default 5) |
| `--codec flac` | the codec; FLAC is the only one |
| `--corpus FOLDER` | more `.flac` files (`.wav` with `--encoder`), all of them valid |
| `--fuzz N` | number of files with random damage (default 200) |
| `--seed N` | seed of the random damage (default 1) |
| `--corrupt-per-file N` | flipped bits for each file (default 24) |
| `--timeout SECONDS` | longest time for one file (default 30) |
| `-o`, `--out FOLDER` | report folder (default `audio-verify`) |

### flac-decode

`audioproof flac-decode INPUT.flac OUTPUT.wav`. It reads files with 4 to 32 bits for each sample; any other file ends with `unsupported stream` and status 1. No options of its own.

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
| `silent` | the noise is exact silence in the new result only: the converter gave no noise to read, which is not a lower noise |
| `too uneven` | the intervals overlap only because they are wider than 20 dB together, for example when a converter was mute in one run |
| `not in both` | one result does not have the figure |

When only one of the two is at the floor, the change reads `or more`: the floor hides how good that one is, so the true difference is at least as large.

The status is 0 when no figure is worse, 1 when one is, and 2 when none is worse but one could not be compared. Results that do not belong together are refused with status 1: another DSD rate, class, profile, input rate, output rate, stop band of the decoder, reference modulator or analysis version, a failed test, or no intervals. `compare` finds small differences; `gate` is the check for a release, with fixed tolerances. `--json FILE` writes the rows.

`measure`, `quick` and `run` end with status 1 when a test failed, when a test you named with `--only` could not be measured, and when nothing was measured at all. A test that does not exist for the device, such as alias images of a modulator, is named and does no harm. A converter has failed when it does not start, ends with an error, writes another DSD rate than it was asked for, another number of channels, or far too little or too much sound. After an hour it is stopped; `--timeout SECONDS` changes that.

## The floor beside every figure

`quick`, `measure` and `run` print a table with the floors of each figure beside it, for one run as well as with `--repeat`:

- **reference chain**: the built-in modulator and decoder at the same DSD rate, the less good end of [their range](accuracy.md#the-last-bits-of-the-design) where that was measured.
- **test file**: for a modulator (class B), what the PCM file it reads gives by itself. A 32-bit file at 88.2 kHz holds the 0 dB SACD tone with 191.8 dB SINAD, a 16-bit file with far less, and a [64-bit float file](#the-format-of-the-test-files) with more than 250 dB. A decoder reads DSD of the reference modulator, which is in the first column already.

For a converter that writes DSD (class B and C) the column `loop input` has the level in dB SACD at which the test signal reaches the modulator's loop: that of the signal and what the converter does to it. A converter that halves the level is at -6.02 where another one is at 0. To compare two modulators at the same level, use [`modcheck --at-loop`](#the-level-at-the-loop).

`at the floor` means within 6 dB of one of the two or beyond it: the converter may be better than the figure says. For class B the reference chain is another modulator and not a limit, so a better one can read beyond it, up to the figure of the test file. That holds up to DSD128: from DSD256 on the [stop band of the decoder](known-answers.md#from--170-to--200-db) is the limit for every modulator, unless [`--stop-band 220`](#the-stop-band-of-the-decoder) is given. `floor not known` stands beside a figure whose floor nobody measured. `results.json` has all of it in `metrics.floors`. The marks of `compare` are those of `metrics.repeatability`, where a modulator is held against the decoder alone.

`compare-devices` has the floor in a [row of its own](#many-converters-in-one-table).

**`modcheck` has the same two floors** in the columns `Floor at` a rate and `Test file` of its table, and a `*` marks a figure at the floor. The mark changes no verdict. In `modcheck.json` every row has `reference_db`, `test_signal_db` and `at_floor`, and `decoder_stop_band_db` names the decoder.

- Figures that noise does not limit, such as the level and the ripple, have no floor. Neither has the DC: the mean of a short record comes out by chance. `-` means that there is none: digital silence in a file has no noise. With a [DSD source](#a-dsd-source) the test file is that source.
- The reference modulator runs once more for each rate: 25 s at DSD512 and 50 s at DSD1024 in the gate form, on an x86-64 runner. `--no-floor` leaves that out.
- It reaches only rates that are a whole multiple of `--in-rate`. For `512x48` use `--in-rate 96000`, otherwise the table says that there is no floor.
- The floor is one run of a chaotic loop. Eight runs whose input differs in the last digits give the THD+N at 0 dB SACD within 0.5 dB of their median at DSD64 and DSD128 ([test](../crates/audioproof/tests/floors.rs)). Close to the peak level it varies [more](accuracy.md#the-last-bits-of-the-design).

## The format of the test files

A class B converter gets 32-bit integer WAV files. Their rounding is a floor of its own: 191.8 dB SINAD at 0 dB SACD, 194.9 dB at the peak level. A figure close to that is one of the file. `--input-format float64` (`quick`, `measure`, [`modcheck`](#the-modulator-check)) writes 64-bit float files instead, which read more than 250 dB by themselves at 1 kHz and 236 dB at 15 kHz, where the calculated sine is the limit ([test](../crates/audioproof/tests/floors.rs)):

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof quick mymodulator --class B --command "mymodulator {input} {output}" --input-format float64
```

- The converter has to read such files, and to calculate in 64 bits: one that turns the samples into 32-bit numbers has that rounding in its figures again.
- `quick` and `measure` take `pcm16`, `pcm24`, `pcm32`, `float32` and `float64`, as `input_format` does in a [suite file](#the-suite-file). `modcheck` takes `pcm32` and `float64`.
- The noise figures of `quick` and `measure` are read with the dither of a 32-bit file in every format. So their floor stays where it is.
- The result has the format in `run.input_format` when it is not `pcm32`, `modcheck.json` always in `input_format`. `gate` and `compare` refuse two results with different formats.

## The stop band of the decoder

audioproof reads what a class B or C converter writes with its own decoder. Its filters take the noise above the audio band down by 160 dB. From DSD256 on what is left of that noise is louder than what a good modulator has in the audio band. `--stop-band 220` (`quick`, `measure`, [`modcheck`](#the-modulator-check)) reads the same bits with 220 dB:

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof quick mymodulator --class B --command "mymodulator {input} {output}" --rate 11289600 --stop-band 220 --input-format float64
```

- It lowers the floor by 17 dB at DSD256, 11 dB at DSD512 and 15 dB at DSD1024, by 2 dB at DSD128 and not at all at DSD64: [the figures, and how far down a fault is read](known-answers.md#from--170-to--200-db).
- Use `--input-format float64` with it, or the test file with its 192 dB is the next limit.
- The default is 160 dB, and all published figures are read with it. Do not put figures of both into one table.
- The report names the decoder, and the result has it in `run.decoder_stop_band_db`. `gate` and `compare` refuse two results with different ones; one without the entry has 160 dB.
- The floors beside the figures are read with the same decoder. The [recorded range](accuracy.md#the-last-bits-of-the-design) of the chain is that of 160 dB, so with 220 dB the chain is measured once instead, which takes longer.
- A class A converter is a decoder itself, and the option is refused. A [suite file](#the-suite-file) and `compare-devices` always use 160 dB.

## The modulator that feeds a decoder

A class A converter reads DSD that audioproof writes with its reference modulator. At DSD64 that modulator leaves -147 dB THD+N at 0 dB SACD, and a decoder that is better than this cannot show it. `--reference-modulator look-ahead` (`quick`, `measure`) writes the test signals with another loop. It follows 16 bit streams at a time and keeps the one with the least error, so it can push more of the noise out of the audio band:

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof quick mydecoder --class A --command "mydecoder {input} {output}" --reference-modulator look-ahead
```

What the built-in decoder reads from each, which is the floor of the figures (DSD64, one run of `quick`):

| Figure (dB) | `usual` | `look-ahead` |
|---|---:|---:|
| SINAD, 1 kHz at 0 dB SACD | 147.0 | 171.5 |
| THD, 1 kHz at 0 dB SACD | -163.9 | -194.3 |
| SINAD at the peak level | 129.0 | 157.6 |

- Use it for a decoder that is marked `at the floor` and writes 32-bit or floating-point samples. In a file with 24 bits the rounding is the limit, at about -140 dB, and the option shows nothing new.
- It is for DSD64 and class A. Another rate, `--rates` or another class is refused. A [suite file](#the-suite-file) and `compare-devices` always use the usual modulator.
- `quick` takes about four times as long: 1 min 48 s and not 28 s for the built-in decoder, on a machine with 32 threads.
- The default is `usual`, and all published figures are read with it. Do not put figures of both into one table.
- The report names the modulator, and the result has it in `run.reference_modulator`. `gate` and `compare` refuse two results with different ones; one without the entry has the usual one.
- The floors beside the figures are read with the same modulator. The [recorded range](accuracy.md#the-last-bits-of-the-design) is that of the usual one, so with `look-ahead` the chain is measured once instead.
- A loud signal needs a gentler noise filter. Like the usual loop, this one starts again with the next design when it overloads: the largest gain is 1.7 at 0 dB SACD and 1.5 at the peak level. There, the last digits of the signal made 3 inputs in 100 overload 1.5: they get 1.4, and the SINAD is 149.5 dB and not 157.5 dB. The row of the peak level names its design.
- The impulse test, which takes the noise out of the reading itself, and the second signal of `--channels 2` come from the usual modulator.

[How far down a fault is read with it](known-answers.md#from--170-to--200-db).

## Many converters in one table

<!-- docs-run: skip="needs converters" -->
```sh
audioproof compare-devices converters.toml --sort noise -o comparison
```

The file is a [suite file](#the-suite-file), the same one `run` takes. Every `[[device]]` is a row, and one more for each DSD rate in its `rates`:

<!-- docs-run: skip="an example, not a command" -->
```toml
[[device]]
name = "one"
class = "B"
command = "one {input} {output} --rate {rate}"
rates = [5644800]

[[device]]
name = "two, reads 16-bit 44.1 kHz only"
class = "B"
command = "two -i {input} -o {output}"
in_rate = 44100
input_format = "pcm16"
container = "localhost/two:1.4"
```

The table is printed as Markdown, or as `--format csv` or `json`. With `-o FOLDER`, or `out` in the file, all three are written there as `comparison.md`, `.csv` and `.json`. `--sort` takes `sinad` (default), `thd`, `dr`, `noise`, `imd`, `images`, `speed` or `memory`, and the best comes first. A converter whose noise is [exact silence](#exact-silence) comes last when sorted by noise. Rows of another class or DSD rate cannot be compared, so they are sorted by themselves.

- **The floor of the method** stands below the converters: the built-in converter of the same class and rate, measured in the same way with the same kind of file. A figure within 6 dB of it or beyond it has a `*`: the converter may be better than the figure.
- **Levels are made equal.** Every figure is referred to the level of the input, so a converter that is 6 dB quieter does not look better or worse for it. The column Level says what each one does to the level ([why](accuracy.md#what-the-figures-refer-to)).
- **What a converter reads.** `in_rate` and `input_format` set the PCM file of a class B converter. 16 and 24 bits get TPDF dither, another one for every signal, and their floor is the built-in modulator fed with the same file. A converter that takes stereo only gets [stereo](#two-channels) without being asked, and its less good channel is in the table.
- **Images** are the aliases of a class A converter that writes less than 352.8 kHz, and the images of the input rate for class B.
- **Speed and memory** come from a run of their own, one converter at a time after its tests: 20 seconds of a tone, three times. The speed is that of the median, as a multiple of real time. The memory is the highest use of the program and those it starts, read every 2 ms on Linux; a peak just before the end can be missed, and other systems show `-`. The built-in converters have neither.

`--repeat 8` gives every figure as an [interval](#repeatability-intervals). Status 0 means that every row has its figures; for a row that does not, the reason is below the table, and the status is 1.

## A converter in a container

`container = "IMAGE"` starts the command of a device in a container, for `compare-devices` and `run`. The first word of `command` is the program in the image; an entry point of the image is not used.

- It has no network, no capabilities and a read-only file system except `/tmp`. The only folder it sees holds its input file and takes its output file.
- The image has to be on the machine: nothing is fetched. The result names the image and its hash, so `version` is refused.
- `podman` starts it, or `docker` with `engine = "docker"` in `[suite]`. Docker has to run as a system service, not without root rights.
- The time in the table includes the start of the container. A container that does not finish in time is stopped and removed.

## Two channels

A converter works on each channel by itself, so one channel is measured, which takes less than half the time. Two things need stereo.

**A check between the channels is always made** where the converter gets two: in the crosstalk test of `quick`, `measure` and `run` (not in the profile `gate`, which has no crosstalk test), and by `pcm-stage` at each rate. One short file has an impulse and two tones in both channels, and a third tone that is another one in each. These are faults, and end with status 1:

| Fault | Limit |
|---|---|
| the channels are swapped, mixed, or one is missing | an input more than 20 dB below the other one counts as not there |
| one channel comes later | 0.02 microseconds; one sample at 384 kHz is 2.6 |
| one channel is louder | 0.01 dB |
| one channel is inverted, or its sound ends earlier | 2 ms for the end |

Noise that is the same in both channels is named and is no fault: the converter seems to use one dither twice. It shows only when the dither is louder than the noise of the test signal. A modulator that shares its dither is not found this way, because its loop makes other noise from it in each channel. All of it is in `metrics.channels`, and for `pcm-stage` in `channels` of each rate, there with the crosstalk, which takes two more files and is not judged. There, `same_output_for_same_input` says for class A, B and C whether two equal channels stay equal to the last bit: then there is no dither, or the same one in both. A `pcm-stage` command that takes one channel only is measured all the same, and `channels` says that nothing was checked.

**`--channels 2` measures both channels** (`quick`, `measure`, `pcm-stage`; `channels = 2` for a device in a suite file):

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof quick mydecoder --command "mydecoder {input} {output}" --channels 2
```

The converter always gets stereo, with another signal in each channel. This is for a converter that takes stereo only, and for faults that show only while the other channel plays. A table has both channels, the difference, and which one is less good.

- For class A, B and C all tests run twice, with the test signal on the left and then on the right. The other channel plays 1237 and 7411 Hz, together 6 dB below 0 dB SACD. In `results.json` the figures that `gate` and `compare` use are those of the less good channel, one by one. Every other figure and the plots belong to the left channel; `right` holds all figures of the right one, and `metrics.channel_comparison` the table.
- For `pcm-stage` both channels are measured in one file, each with the tones in another order. Each rate has the figures of the left channel, `right` those of the right one, and `channel_comparison` the table.
- `gate` and `compare` refuse a result of one channel beside one of two.

**What it costs.** The converter has four times as much sound to convert, so a slow one needs up to four times as long. With the built-in converters, which are fast, the quick profile at DSD64 took 57 s instead of 24 s (class A) and 55 s instead of 23 s (class B), and 0.7 GB of memory instead of 0.5 GB, with two tests at a time on two processor cores (2026-12-26). `pcm-stage` converts twice as much.

A converter that takes stereo only and is measured without the option gets one sentence that says so, status 1, and no result. `run` then removes the `results.json` of an earlier run of that device.

## The stress test

`quick`, `measure` and `run` play signals at full scale to a class B or C converter, and look whether it comes back after them. A converter can be sound up to the peak level, look good in every other figure, and still stick at constant full output after one loud sample.

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof measure --device "mymodulator {input} {output}" --class B --profile full --only stress
```

Each record is 0.7 s of a quiet 1 kHz tone, one second of the loud signal, and one second of the quiet tone again (2.7 s in total). The loud signals are a 1 kHz square wave, random signs (each sample is plus or minus full scale), white noise, a clipped 1 kHz sine, 20 kHz, and 19 and 20 kHz together.

| Converter | Levels | PCM rates |
|---|---|---|
| Class B | full scale, and 6 dB above it in a 32-bit float WAV file | profile `quick`: `--in-rate`; profile `full`: also 44.1, 48, 88.2, 96, 176.4, 192, 352.8 and 384 kHz |
| Class C | full scale: DSD holds no more | none, it gets DSD |

**What it costs.** For a class B converter at one rate (`quick`), the test adds 12 records of 2.7 s and a 1.6 s check that floating-point input works: 34 s of audio in total (the level and delay runs are shared with the other tests). With `full` and all 8 rates accepted, it adds up to 272 s of stress records and float checks plus 11.2 s to read the level at the 7 extra rates (about 4.7 minutes of audio). For class C, it adds 6 records of 2.7 s (16.2 s of audio), plus encoding the 2.7 s quiet reference DSD once. The wall time depends on the speed of the converter.

**These are faults.** The first line on the terminal starts with `FAIL`, `results.json` starts with the same sentences under the key `FAIL`, and the status is 1. Without a fault there is no such key.

| Fault | Limit |
|---|---|
| the output stands still at constant full output, which can harm loudspeakers | equal bits for more than 2 ms |
| the output carries a constant offset, which can harm loudspeakers | more than 5 % of full scale |
| the output falls silent | the loud signal more than 40 dB too low, or the quiet tone more than 20 dB lower than before |
| the converter fails | it ends with an error, although it converts a tone at that rate |

**"Does not come back" is a result of its own.** It is named on the terminal, and alone it does not change the status. The converter is back when the noise is at most 3 dB above its level from before and the quiet tone within 1 dB of its own. `recovery_ms` says how long that took, in steps of 20 ms, and is null when it did not happen within the second.

`metrics.stress.rows` has the figures of each signal: noise during it, change of its level, constant offset, longest run of equal bits, and the same after it. `not_measured` names what was left out: a rate the converter does not read, or the level above full scale when it reads no floating point or its `input_format` is 16 or 24 bits. Neither is a fault. How the noise is read without a reference, and what that cannot show, is in [Accuracy](accuracy.md#noise-during-a-loud-signal).

The built-in modulator is not given this test. It is a reference for signals up to the peak level and has no overload protection. For the same reason a class B converter with a DSD `source` has no such test: measure it as class C. The profile `gate` leaves it out, and `gate` compares none of its figures.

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

## How it seems to a listener

For sound that is changed on purpose or cannot stay the same: a voice taken out of a mix, a lossy codec, a song at a slightly other speed.

<!-- docs-run: skip="needs sound files and Seabass" -->
```sh
audioproof listener voice.wav separator-a.wav separator-b.wav --seabass seabass --json scores.json
```

The scores were made for lossy codecs and separated voices: they do not replace a measurement and say nothing about a good converter. No other command uses them.

| Score | Range | Made for | Where it comes from |
|---|---|---|---|
| ViSQOL 3.3.3, audio mode | 1 (bad) to 4.73, which a file gets against itself | music through lossy codecs | in the program when it is built with `--features visqol`; the release files are built without it |
| 2f model | 0 (bad) to 100 | voices and instruments separated from a mix | the program [Seabass](https://github.com/kwatcharasupat/2f-model), which you install: `pip install seabass-2f "setuptools<81"` |
| Bleedless | 0 (bad) to 100 | what was added to a separated voice: the band, artefacts | in the program |
| Fullness | 0 (bad) to 100 | what is missing from a separated voice | in the program |

**For a separated voice, use the 2f model.** ViSQOL does not notice music that is left in, so it must not be the only limit there. In six passages of 30 s with a known clean voice, ViSQOL gave the song itself, with nothing separated, 3.32 on average, and the voice that Spleeter took out of it 2.73. The 2f model gave 12.8 and 21.4, and put the song last in all six. A report without a 2f score says so.

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
cargo build --release --locked -p audioproof --features visqol
```

**Bleedless and Fullness say in which direction a voice is wrong**, and the report names the second in which the most was added and the one in which the most is missing. The [formula](https://doi.org/10.5334/tismir.366) takes the difference of two mel spectra in dB, and 100 / (1 + the mean of all that is louder) is Bleedless, the same with all that is softer Fullness. So:

- a difference of 1 dB everywhere gives 50, and 9 dB give 10. Usual separated voices get 10 to 40;
- level counts: a voice that is only turned down loses Fullness. The delay that was measured is taken away first, and only what both files have is compared;
- the mean is taken over the places that differ, and not over all. So a single click costs a lot of Bleedless when nothing else was added, and a small fault everywhere beside a large one in one place can raise the score. Read both scores with the places that are named, and not as a verdict;
- the files need the same number of channels, and lengths within 5 ms.

The first file is the original, such as the clean voice before it was mixed. With one changed file the answer is in words. With more it is a table, the best first: sorted by the 2f model with `--seabass`, else by ViSQOL. Null depth, level and delay of the [null test](#the-null-test) stand beside the scores. A score that cannot be given has its reason instead.

Seabass takes about a minute for each file, however short it is, most of it to start. So several files are scored side by side, as many as `--jobs` says: on one computer, four passages of 30 s took 138 s together, and one alone 76 s. Each needs 0.6 to 0.8 GB of memory for up to a minute of stereo sound. On Linux, fewer run side by side when memory is short; the terminal then says how many, and `scores.json` has it under `jobs`. The scores do not depend on it.

For a test, `--min-visqol` and `--min-2f` set limits. Status 0: at least one score, and no limit missed. 1: a file misses a limit, or has no score where a limit asks for one. 2: no file has a score, or a file cannot be read. In `scores.json`, `sounds` has the files in the order of the table, each with `visqol.score`, `two_f.score`, `split.bleedless`, `split.fullness`, `measured` and, with a limit, `pass` and `exceeded`; `pass` at the top is for all.

What a score can tell, and what it cannot:

- **It is an estimate.** Before you use a limit in a test, let people listen to some of the same clips and see whether the scores order them as the listeners do. No limit is suggested here. [How well each score agrees with listeners](known-answers.md#agreement-with-listeners) was measured on 250 passages.
- **Compare like with like.** Scores rank versions of the same passage. Those of two different passages are not comparable.
- **Use passages of about ten seconds**, with little silence. ViSQOL needs one second at least, and takes about 500 MB of memory for each minute of stereo sound.
- **ViSQOL hears one channel**, the mean of all. Swapped channels, or damage in the difference between left and right, do not show. It takes level and delay away first.
- **Another speed counts as damage.** Both models compare piece by piece with the original. ViSQOL gives no score when the length and the places of the pieces show a speed more than 2.5 % off, and up to 0.25 too little below that, which the report says. The 2f model gets no files whose lengths differ by more than 5 ms. For a song at another speed, make the original at that speed first by a way you trust, and compare with that.
- **The 2f model needs a known delay.** It looks for none itself, so the delay that was measured is taken away first. It cannot be measured in a clip under about 3 s or when the two sounds are too different. The report then says beside the score that the delay is not known and was not taken away, which can cost many points; in the JSON, `two_f.delay_removed` is `false`.
- **Other sample rates** are converted to 48 kHz, which both models need. A file has to have a rate from 8000 to 768000 Hz; any other is refused with status 2. When the two files have different rates, null depth, level and delay are measured after the conversion, which itself limits the null depth.

[Known answers](known-answers.md#how-a-sound-seems-to-a-listener) has the comparison with the scores that the authors publish.

## What is wrong with a voice

For a voice that was taken out of one song and is to play over another: is the first consonant cut, is there a left-over after the last word, are there sharp "s" sounds, is the voice too quiet? No original is needed.

<!-- docs-run: skip="needs sound files" -->
```sh
audioproof voice line.wav --bed new-song.wav --own-voice voice.wav --own-bed band.wav
```

`line.wav` is the borrowed line as it is to play. Only this file is needed; each of the others lets the command see more:

- `--bed`: what plays below the line, from the same moment on.
- `--own-voice`: the separated voice of the song that the line comes from, all of it or the passage, before anything was done to it. What the voice does there anyway is then no fault.
- `--own-bed`: what plays below the voice in that song.

| Finding (`kind`) | What it means | Limit |
|---|---|---|
| `cut_start`, `cut_end` | the file, or the sound in it, begins or ends in the middle of a sound. A fade of 10 ms does not hide it | the first or last 2 ms of sound are above the gap threshold: 40 dB below the level of the voice |
| `left_over` | a short sound after the last word | shorter than 0.3 s, after a gap of 0.2 s or more |
| `sharp` | a sharp sound: the part above 5 kHz comes within 3 dB of the whole, and is loud | 4 dB above the level of the voice; with `--own-voice`, 3 dB above the loudest sharp sound there |
| `sharper` | the voice is sharp for a larger share of the time than in its own song | 1.5 times that share and 2 % more; the place is the longest one |
| `quiet` | the voice is heard, but too quiet | 15 dB below its level for 1.5 s; with `--own-voice`, 15 dB below the level there, for 1 s and 0.3 s longer than it ever is there |
| `under_bed` | the voice goes under in what plays below it | 12 dB below the bed for 0.6 s; with `--own-bed`, 12 dB lower than usual there, and 0.3 s longer than it ever is there |

Levels are means over 0.3 s, and those of the voice against its bed and its song have the filter of ITU-R BS.1770, near to what an ear hears. The level of the voice is that of its sounding parts. `softest` is the second of singing without a gap that is the softest, by its loudest 0.3 s: the end of a note is always soft and does not count. Each finding has its time in the file.

**Breaks.** With `--bed`, the report also names the places of 0.5 s or more where the music falls 20 dB or more below its level and the voice goes on. They are no fault: a voice separated there is the cleanest. To look for them in a song, give its voice and its band: `audioproof voice voice.wav --bed band.wav`.

Status 0: nothing found. 1: something found. 2: a file cannot be used, or the voice is silent. The JSON has `findings` (each with `kind`, `from_s`, `to_s`, `value_db` and `text`), `breaks`, `starts`, `ends`, `softest`, `sharpness` and `over_bed`; the last two also have the figures of the own song, under `own`.

What it cannot tell:

- **The limits are first guesses.** They were set on voices made for the test, with known faults, and not on what listeners say. Listen to what is named.
- **A voice that is gone is a gap.** A passage more than 40 dB below the level of the voice counts as silence. Only a comparison with the original finds it: [Fullness](#how-it-seems-to-a-listener).
- **A cut with a long fade** looks like a soft beginning. So does a cut in a quiet place.
- **Level needs the same scale.** With `--own-voice`, a line that you turned down on purpose by 15 dB or more is reported as quiet.
- **A second singer** behind the lead is not looked for.
- Below a sample rate of 15 kHz there is no figure for sharpness.

[Known answers](known-answers.md#faults-of-a-voice) has the faults that the tests put in.

## The published test signals

The program carries the SHA-256 of every file the quick profile feeds a class A and a class B device at DSD64 ([the list](../crates/audioproof/data/stimuli.sha256): 56 WAV and 43 DSF files).

<!-- docs-run: skip="needs a built audioproof" -->
```sh
audioproof stimuli
audioproof signals A --class A
audioproof signals B --class B
```

The first command makes the files, compares them with the list and deletes them. The other two write them into the folders `A` and `B`, about 70 and 80 MB (class A: the files of the impulse test, `onebit_*`, are those for a converter with a 44.1 kHz output); `sha256sum -c` reads the list from the folder above.

- **PCM files** have to be the same. 40 of them are byte for byte those of the Python version 0.1.4; the others are the tones that show the level of the converter, the check between the channels, and the 13 files of the [stress test](#the-stress-test).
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

A class B device gets 32-bit WAV files with one channel at 88200 Hz, and a class A device DSD with one channel. For a converter that does not take that, `--in-rate` sets the PCM rate (44100, 88200, 176400 or 352800 Hz) and `--channels 2` feeds stereo:

<!-- docs-run: skip="needs a converter" -->
```sh
audioproof matrix --modulator "cd=mymodulator {input} {output}" --in-rate 44100 --channels 2
```

Both options hold for every device in the table, the built-in ones too; `--in-rate` does nothing for class A. With two channels the same signal is in both and the left one is measured: [`--channels 2` of `quick`](#two-channels) measures both. When a converter fails with the first signal, the matrix tries the other number of channels, and for class B also another rate. If one works, the row says that the converter does not take the input, and names the options to use. If none works, the row says that too. `input` in the JSON file has the rate and the channels.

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

The command gets a 32-bit WAV file (floating point for the signal 3 dB above full scale) and writes a WAV file at `{rate}`: one channel for the figures and the full-scale signals, two for the check between channels. Without `--pairs` it is measured from 44100 to 48000 and 96000 Hz and back. `--reference` measures the built-in converter instead of a command.

| Figure | Meaning |
|---|---|
| pass band | highest and lowest level up to the band edge, relative to 1 kHz, and where the response is 0.1, 1 and 3 dB down. The band edge is 90 % of half the lower rate, at most 20 kHz |
| stop band | the lowest frequency from which on everything measured is at least 60 or 100 dB down. When the rate goes up, this is read from the nearest image of each tone |
| images | copies of a tone around multiples of the input rate, folded at half the output rate: the strongest one, and the strongest one that lands inside the band |
| aliases | tones above half the output rate that come back below it. Only possible when the rate goes down |
| impulse | how long the response rings before and after its peak, down to -60 dB. The JSON file has the samples |
| group delay | at 1 kHz, and how much it varies up to the band edge. A converter that does not remove the delay of its filter shows it here |
| gain | the level at 1 kHz, and whether the polarity is inverted |
| THD+N, notch; maximum level; IMD; dynamic range; idle noise | [through filters](#thdn-dynamic-range-and-idle-noise-through-filters), as an analyser reads them |
| channels | another signal in each of two channels: swapped, mixed or copied channels, or a difference of more than 0.01 dB or 0.02 microseconds, in polarity or in length. Also the crosstalk, both ways, from 20 Hz to the band edge in steps of an octave at -20 dBFS, with dither alone in the other channel (signals after AES17-2020 clause 6.5.2). A converter that does not write two channels is **not tested**, and so are rates below 32000 Hz |
| full scale | a 997 Hz sine at full scale: whether the output is intact, clips or wraps round |
| inter-sample | a tone at a quarter of the input rate, 45 degrees, peaking 3 dB above full scale between its samples (the signal of case 19 of [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf)): whether the output keeps headroom, goes above full scale (floating point), clips, changes otherwise with the level, or wraps round. Not tested where that tone is above the pass band of the pair |
| 3 dB above | a 997 Hz sine 3 dB above full scale, in a floating-point file (signal after AES17-2020 clause 6.6.8): the same, and in the JSON file whether THD+N is above -14 dB, which the standard names as a sign of roll-over. A converter that cannot read floating point is not tested |

**The levels are not judged**: no published limit for these figures is used here. **Two things fail the command** (status 1), because they are never wanted: a fault between the channels, and an output that wraps round at full scale or above it. Clipping is reported and does not fail. In the JSON file the figures are in `channels` and `full_scale` of each pair, and a fault is in `errors` with `"measured": true`.

The full-scale signals are converted twice, the second time 6 dB lower: twice that output is what the loud one has to be. This holds for a converter that works the same at every level.

**Every figure has a floor or an error.** The floor of a level is the noise in the same output, so it includes the word length the converter writes. An integer output that is nearly silent hides whatever is below half a step, and that is then the floor. A level less than 16 dB above its floor is printed as `below`: it is an upper limit, not a measured image. The floor of the impulse response is the peak of the silence before it, or half a step.

**The measurement proves itself first.** Before each pair, a linear interpolation is measured the same way. Its images are strong, and a formula gives their level and phase. If one line is off by more than -140 dB of the tone, the pair is not measured.

What it cannot show:

- The response is measured at single tones: between 70 % and 120 % of half the lower rate they are 1 % of it apart, elsewhere wider. A narrow notch or peak between two tones is missed.
- One impulse shows one position between the samples. A converter by a ratio such as 160/147 has other positions with other samples. The levels come from the tones and include all of them.
- Harmonics are not listed, but everything that is not a tone, image or alias is summed for the 1 kHz tone (`noise_and_distortion_db`).
- The rates have to be from 8000 to 768000 Hz with a common divisor of at least 25 Hz.

Status 1 means that a pair has one of the two faults above or could not be measured, for example because the output has another rate, is silent or is too short. The signal of a pair is held in memory.

## PCM stages

What a PCM to PCM stage that keeps the sample rate (class E) does to the signal, for each rate: a reduction of the bit depth with or without dither, a volume control, an equaliser, a limiter.

<!-- docs-run: skip="needs a stage" -->
```sh
audioproof pcm-stage --command "sox {input} -b 16 {output}" --rates 44100 96000 --target curve.txt -o result.json
```

The command gets a 32-bit WAV file with one channel and writes a WAV file at the same rate, also with one channel; with [`--channels 2`](#two-channels) both have two. Without `--rates` it is measured at 44100 and 96000 Hz; a rate has to be from 32000 to 768000 Hz. `--reference` measures a built-in stage that changes nothing, which shows what the measurement itself leaves at each rate.

| Figure | Meaning |
|---|---|
| gain | the level at 1 kHz and -20 dBFS, whether the polarity is inverted, and the phase at 1 kHz once the delay is taken out |
| delay | in samples, from an impulse. Up to 0.2 s early and 0.4 s late |
| levels | for 1 kHz tones at -1, -3, -6, -10, -20, -30, -40, -50, -60, -70, -80, -90, -95 and -100 dBFS: the output level and its error against the gain |
| linearity | the lowest input level above -20 dBFS and the highest one below it at which the output is more than 0.1 dB behind the gain. A clipper or limiter shows above, a level step of a plain rounding below |
| harmonics | the 2nd to the 9th harmonic of the tones at -1, -60, -80, -90 and -100 dBFS, each and as the root of the sum of squares. Missing dither shows at the low levels, clipping at -1 dBFS |
| noise | from 20 Hz to 20 kHz (0.45 of the rate when that is lower), unweighted and A-weighted, next to a 1 kHz tone at -60 dBFS with the tone left out, and for a silent input; and for both the density in each third octave, in which noise shaping shows |
| THD+N, notch; maximum level; IMD; dynamic range; idle noise | [through filters](#thdn-dynamic-range-and-idle-noise-through-filters), as an analyser reads them |
| channels | the [check between the channels](#two-channels), and the crosstalk both ways, from 20 Hz to 20 kHz (0.45 of the rate when that is lower) in steps of an octave at most, at -20 dBFS with dither alone in the other channel |
| response | at 31 tones from 20 Hz to 20 kHz or 0.45 of the rate, relative to 1 kHz, at -20 dBFS |

Noise, harmonics and their floors are referred to the input: the gain at 1 kHz is taken out, and stated beside them (`referred_to_input_gain_db`). A stage that turns the level down does not look better for it, and the floor of an integer output rises with the attenuation. The `levels` rows are output levels, and their error is against the gain.

Levels are in dBFS of the peak, as a sine at full scale is 0 dB; a noise level is in dBFS of the root of the mean square, with a full-scale sine at 0 dB.

**A silent input** is stated plainly: the output is exactly zero, so no dither or noise is added, or it is not zero and noise is present, or it is no more than the rounding of the output file.

**Target.** `--target FILE` holds lines `HZ,DB`: a frequency and a response relative to 1 kHz. A `#` starts a comment. The frequencies have to rise, and the target is a straight line over log frequency between its points. The result is the largest deviation of the measured response from it, and where. A measured frequency outside the points of the target is not compared. The target is your own statement, so the deviation is reported and not judged. A file that cannot be read is a usage error with status 2; one that holds nothing usable is status 1.

**Nothing is judged.** There is no pass or fail, because no published limit for these figures is used. The exception is a [fault between the channels](#two-channels). Status 0 means that everything asked for was measured. Status 1 means that a rate could not be measured or that there is such a fault, and the reason is in `errors` and on the standard error. A silent output, the wrong rate or channel count, an output that is more than half a second shorter or longer than the input, a value that is not a number, and a stage that crashes, hangs or writes nothing are such errors and never a figure. The signal of a rate is held in memory: 0.23 GB at 96 kHz and 1.6 GB at 768 kHz, and about twice that with two channels.

**Every figure has a floor.** `floor_db` is the noise in the same bin, or the rounding of the output file when that is larger. A level less than 12 dB above its floor, and a noise level less than 3 dB above the rounding of the output file, has `at_floor` set: it is an upper limit and not a measured line. The table prints it with a less-than sign. The 32-bit input file has its own rounding at -186 dBFS, and every floor includes it.

**The measurement proves itself first.** Before a command is measured, a built-in stage with a known fault goes the same way: it is delayed by 7 samples, inverted, and then y = x + 0.1 x² + 0.1 x³. For a tone of amplitude A a formula gives the tone, the second and the third harmonic and nothing above, and the noise next to a tone with its A-weighting and one third octave follows from them. If one differs by more than -180 dBFS, or 0.1 % of the noise, the rate is not measured. A rounding to 16 bits has no such formula; it is measured against a simulation in the tests.

What it cannot show:

- The tones are steady. A limiter or compressor with an attack or release time is measured in its steady state; its time behaviour is not shown.
- A stage that lowers the level so far that the impulse (-6 dBFS) is less than four times the noise before it is not measured: about 78 dB for a 16-bit output, 114 dB for a float one.
- The lowest third octaves hold only a few bins (3 at 20 Hz), so their density is uncertain by several dB.
- The response is measured at single tones at -20 dBFS. A stage whose response depends on the level is shown at that level only; the levels table shows the gain at the others at 1 kHz.
- The delay is found in whole samples. A stage that delays by a part of a sample shows the rest as a phase.

## THD+N, dynamic range and idle noise through filters

`resampler` and `pcm-stage` read these figures from a file of their own, the way an analyser does: with filters, not from the lines of a spectrum. They are for comparing with an analyser. The other figures of the two commands do not change.

| Figure | Meaning |
|---|---|
| THD+N, notch | what is left of a tone behind a low-pass (20 kHz) and a notch (Q of 2), against the whole level behind the low-pass. At 997 Hz from 0 down to -80 dBFS in steps of 10 dB, and from 20 Hz to 20 kHz in steps of an octave at most, at -1 and -20 dBFS. The table shows 0 dBFS and the highest reading at each of the two levels, the JSON file all of them |
| maximum level | the highest level of 997 Hz that comes through, and the output at it: THD+N is -40 dB or lower, and the output is at most 0.3 dB short of the gain at -20 dBFS. Found to 0.1 dB, and 0 dBFS at the most. The JSON file also has THD+N against the output level from there down (`maximum_level` and `thdn_against_output_level`) |
| IMD | two tones whose peak is full scale: 2 and 16 kHz against 18 kHz for equal tones at 18 and 20 kHz (`difference_frequency`), and 7952 and 8034 Hz against 7993 Hz for 41 and 7993 Hz at 4:1 (`modulation`) |
| dynamic range | the output level at 0 dBFS over the noise beside a 997 Hz tone at -60 dBFS, which the notch takes out |
| idle noise | the noise of the output in dBFS when the input holds dither alone |

Noise is weighted with CCIR-RMS, the curve of ITU-R BS.468-4 set 5.6 dB lower and read as an RMS level; the unweighted level is beside it. White noise up to 20 kHz reads 3.7 dB higher with CCIR-RMS than A-weighted, so do not compare the two.

The test file has 32 bits with triangular dither. That dither is the floor: a reading less than 3 dB from what the test file reads by itself is printed with `<`, or `>` for the dynamic range, and has `at_floor` set. When 0 dBFS does not come through, because the output is more than 0.3 dB short or THD+N is above -40 dB, a line says so: a clipper or limiter then sets these figures, and the converter gets up to three more short files for each channel to find the maximum level. The floor of IMD is the noise beside each product in the output, and a reading less than 12 dB above it has a `<`. A constant offset is not counted. In the JSON file all of it is in `filtered`.

Both rates have to be 44100 Hz or more; otherwise the figures are **not tested**. With `--channels 2` both channels play the same tones at the same time, and each has its own maximum level. **These are not AES17 figures**: [the conditions](aes17.md#the-figures-through-filters) say how they were made.

## The gate

`audioproof gate OLD NEW` compares two results and ends with status 1 when a figure of the new one is worse than its repeatability allows.

**Silence is not a low noise.** When a noise figure is [exact silence](#exact-silence) in the new result only, its verdict is `silent` and the gate fails. If your converter is meant to do that, name the figures: `--accept noise.a_weighted_dbfs --accept noise.unweighted_dbfs`.

**Nothing measured is never a pass.** The gate fails when a figure is missing in the old result, the new one or both. There are two exceptions: a figure that cannot exist for the device (only a class A device has alias images, and only below 352.8 kHz), and a figure you name with `--accept`, for example `--accept alias_tones.worst_image_db`. A test that failed, such as a converter that did not start or a silent output, is no result to compare: the gate refuses it.

Both results have to come from the same conditions: analysis version, device class, DSD rate, output rate, profile, tests, number of channels, rate, source and format of the test signals, stop band of the decoder, reference modulator. They are in `results.json` under `run` and `metrics`. `--scale 2` doubles what every figure may move.

## Exact silence

A signal of exact zeros has a level of minus infinity. JSON has no number for that, so the results hold the text `"-inf"` in place of the number. The tables print `-inf`. A 24-bit decoder that adds no dither often gives it for the noise.

- The value `null` is something else: the figure was not measured, or it cannot exist. THD and SINAD of a silent output are `null`.
- `gate` and `compare` count `-inf` as the lowest level there is. When both results have it, they are the same. When one has it, the change is `-` (`null` in JSON).
- **Silence never wins a noise figure**, because a converter that mutes its output there has no noise to read. When only the new result is silent, the verdict of `gate` and `compare` is `silent`, not `better`: `gate` fails unless you accept the figure, and `compare` ends with status 2 when nothing is worse. When only the old result is silent, the new one is `worse`. `compare-devices` puts silence last. A stored noise below -1000 dBFS, as older versions wrote it, counts as silence.
- With `--repeat`, a figure that is silent in some runs only has no interval, and `compare` calls it too uneven.
- The curves under `plots`, and the `spectrum` of `file`, keep a number, far below every axis, because a line needs one.
- The [null test](#the-null-test) is the exception: its lowest level is -400 dB.

## The modulator check

<!-- docs-run: skip="needs a modulator to measure; MODULATOR stands for its program" -->
```sh
audioproof modcheck --command "MODULATOR {input} {output} --rate {rate}" --rates 512 1024 -o modcheck
```

`modcheck` judges a PCM to DSD modulator at DSD512 and DSD1024 against fixed limits. `{input}` is a stereo 32-bit WAV file at 88.2 kHz (64-bit float with `--input-format float64` or `--at-loop`, or a DSF file with a [DSD source](#a-dsd-source)), `{output}` the DSF file the modulator must write, and `{rate}` the DSD rate in Hz. The command runs once for each signal and rate, without a shell. The result is `modcheck/modcheck.json` with every figure, its limit and its verdict, and `modcheck/modcheck.md` with one table.

| Status | Meaning |
|---|---|
| 0 | every judged rate meets every limit |
| 1 | a limit is missed, a signal could not be measured, or no rate of DSD512 or above was measured. Also an unknown rate, a call without `--command`, `--reference` or `--compare`, `--at-loop` or `--input-format` with a DSD source, `--at-loop` with `pcm32` files, and a refused file in the `--stimuli` folder |
| 2 | any other bad option |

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

- **A DSD to DSD converter:** `--source` with the rate it reads ([a DSD source](#a-dsd-source)).
- **The floor of the check:** `--reference` measures the built-in modulator with the same signals. It also reads back two planted faults, a third harmonic at -110 dB and the noise of an 18-bit dither, each within 0.5 dB. The two rows after the burst are left out: the built-in modulator has no overload protection. The table of a device has these figures [beside its own](#the-floor-beside-every-figure).
- **The same bits on two machines:** run the check on both with `--stimuli FOLDER` and the same folder, then `audioproof modcheck --compare A.json B.json`. Status 0 means that every output is bit for bit the same, 1 that one differs, 2 that not everything could be compared. A kept WAV file that is not the signal of the run is refused; of a kept DSD file only the size and the format (rate, channels, length) are checked.
- **A modulator with random dither** fails the last gate row by design. Seed it.
- **The built-in modulator does not give the same bits on x86-64 and aarch64.** [Accuracy](accuracy.md#what-is-not-claimed) has the figures.
- **Not covered:** crosstalk (both channels carry the same signal), the recovery after the burst as a curve (it is read at one point), a DSD source above DSD256, and the repeatability of these figures. Read a figure close to its limit with that in mind.

## A DSD source

For `modcheck` with a DSD to DSD converter.

With `--source dsd64`, `dsd128` or `dsd256` the modulator is fed DSD files of that rate: the same signals, encoded by the reference modulator. A converter cannot be quieter than its source, and a DSD source carries its own shaped noise above 20 kHz. So the source files themselves are read first, through the same analysis, and each noise and distortion limit becomes the stated limit plus the source's own figure, added as powers, plus 0.5 dB: the device may add no more than the limit to what it was given. The response rows (ripple, group delay) are the device's curves minus the source's, and the level rows are the device's error minus the source's. `source_figures` in the result holds what the source read, and each verdict row carries the limit that was applied.

**Take the rate your converter is meant for.** A DSD64 source hides what a converter from DSD128 or DSD256 does, because the source is the louder part. THD+N at 0 dB SACD of the source alone, which is also what a converter that changes nothing reads ([test](../crates/audioproof/tests/decoders.rs)), on an x86-64 runner:

| Source | THD+N |
|---|---:|
| `dsd64` | -147.1 dB |
| `dsd128` | -175.8 dB |
| `dsd256` | -178.0 dB; the stop band of the decoder is the limit here ([`--stop-band 220`](#the-stop-band-of-the-decoder)) |

What this means for a rate converter: in 20 Hz to 20 kHz the source is the reference modulator at the rate of the source, whose own floor is in every report of the kit, so the limits there move by what that floor adds; above 20 kHz the limit is in effect "no more than the source's own noise plus 0.5 dB", which a converter that passes the source's ultrasonic noise meets and one that adds to it does not.

The burst file is made in three parts. The reference modulator has no overload protection, so one run over the whole signal would stay saturated to the end of the file, and the two rows after the burst would judge the source. The parts before, in and after the burst are encoded apart, each from a modulator at rest: the file saturates during the burst and is clean after it, so what the two rows find is the device's (`test_the_burst_rows_judge_the_device_and_not_the_dsd64_source`).

## The level at the loop

Many modulators turn the level down before their loop, for headroom. A figure then belongs to a lower level than its name says, and two converters are not compared at the same one. So the table has the column **Loop input**: the level in dB SACD at which the test signal reaches the loop. It is the level of the signal and what the converter does to it, measured with the tone at 0 dB SACD and not taken from `--gain-db`. Two tones and the multitone count as a sine with the same peak. `-` means that there is no single level: digital silence, the impulse, the burst. In `modcheck.json` it is `loop_input_db_sacd`.

`--gain-db` says that the level is lower on purpose. There are two places to make up for it:

| | Test signals | Output | Loop input of the 0 dB SACD row, for half the level | What the figures say |
|---|---|---|---|---|
| `--gain-db 6.0206` | as they are | raised by 6.0206 dB | -6.02 dB SACD | the converter as it is used |
| `--gain-db 6.0206 --at-loop` | raised by 6.0206 dB | as it is | 0.00 dB SACD | its modulator at full level |

With `--at-loop` a converter that halves the level reads what one without attenuation reads ([test](../crates/audioproof/tests/bad_devices.rs)). Use it to compare modulators, and never put the two kinds of rows into one table: `gain_at` in `modcheck.json` is `output` or `input`. The peak level and the burst are above full scale in the raised files, so these are 64-bit float WAV, and the converter must neither refuse nor clip them. `--at-loop` works with PCM only: a DSD source cannot be made louder.

## The noise against the level

The noise of a good modulator stays the same whatever it plays. With `--noise-modulation` the report has one more table for each rate: the noise from 20 Hz to 20 kHz at digital silence and beside a 1 kHz tone at -100, -80, -60, -40, -20 and 0 dB SACD.

<!-- docs-run: skip="takes minutes" -->
```sh
audioproof modcheck --reference --noise-modulation --rates 128 256 --stop-band 220 -o noise
```

- **Noise** is everything in the band but the tone: 13.5 Hz to either side of 1 kHz are left out, at silence too. Harmonics count as noise here, so a rise at 0 dB SACD can be distortion: compare it with the THD row.
- **Eight runs for each level**, with another start phase of the tone each time. The table has the median, the lowest and the highest. Silence has nothing to vary: there it is eight stretches of one file, one after the other.
- **The change** below the table is the largest median less the smallest, over the six levels with a tone. Silence is not part of it, because a loop at exact silence can fall into a pattern without noise.
- **Loop input, test file, floor and `*`** are those of the [floor](#the-floor-beside-every-figure) and [level](#the-level-at-the-loop) sections. The change of the built-in modulator stands beside yours.
- **Not judged.** There is no limit. A level that could not be measured is an error, and the status is 1.

White noise of a known level is read [within 0.1 dB](known-answers.md#class-a-b-and-c) at each of them. The built-in modulator, medians in dBFS, on an x86-64 runner:

| Tone, dB SACD | DSD64 | DSD128 | DSD128, `--stop-band 220` | DSD256, `--stop-band 220` |
|---|---:|---:|---:|---:|
| silence | -159.1 | -184.1 | -191.5 | -201.0 |
| -100 | -159.1 | -183.2 | -190.5 | -196.1 |
| -80 | -159.0 | -183.8 | -190.3 | -196.2 |
| -60 | -154.6 | -181.2 | -182.8 | -196.3 |
| -40 | -153.4 | -180.8 | -182.2 | -196.3 |
| -20 | -153.5 | -182.6 | -184.7 | -196.3 |
| 0 | -152.9 | -181.7 | -183.5 | -196.0 |
| **Change, -100 to 0** | **6.2** | **3.0** | **8.3** | **0.3** |

So use `--stop-band 220` from DSD128 on: with 160 dB what comes through the decoder covers the quiet levels, and the change reads too small.

It is 88 seconds of sound for each rate, about four times the gate form, and as much again for the floor. In `modcheck.json` the table is `rates[].noise_modulation`. `--stimuli` does not keep these files, and `--compare` does not look at them.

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
| `channels` | every device | `2` feeds it stereo and [measures both channels](#two-channels) |
| `source` | class B command | `dsd64`, `dsd128` or `dsd256` instead of `pcm` |
| `input_ext` | class A command | `dff` instead of `dsf` |
| `version` | a command | a command that prints the converter's version; its first line goes into the result |
| `in_rate` | class B command, or built-in class B | PCM rate it is fed, instead of that of `[suite]` |
| `input_format` | class B command, or built-in class B | `pcm16`, `pcm24`, `pcm32` (default), `float32` or `float64`; 16 and 24 bits are dithered |
| `container` | a command | the image [it runs in](#a-converter-in-a-container), without network |

`[suite]` takes `name`, `profile`, `out`, `in_rate` (PCM rate of the test signals, 88200 by default), `repeat` and `engine` (`podman`, the default, or `docker`). Any other key, a value of the wrong kind, a key that does nothing for the device, or a device with neither `command` nor `adapter` is refused before anything is measured.

A converter that takes DSD and writes DSD can be measured as class B with `source = "dsd64"`, `"dsd128"` or `"dsd256"`: `{input}` is then a DSD file of that rate made by the reference modulator, so its figures include that first stage. To measure it alone, use class C.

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

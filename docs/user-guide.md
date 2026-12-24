[audioproof](../README.md) › [Documentation](README.md) › User guide

# User guide

How to measure a converter with audioproof, read the result and make a CI job fail when a build gets worse. The [README](../README.md#quick-start) says how to get the program.

## Measure a converter

A converter is any command that reads one file and writes another. Write it with `{input}` and `{output}`; audioproof makes the input files, runs the command once for each and analyses the output. The command runs without a shell and with your rights.

| Your converter | Class | `{input}` | `{output}` |
|---|---|---|---|
| DSD to PCM | A | a DSF file, DSD64 | a WAV file |
| PCM to DSD | B | a 32-bit WAV file at 88.2 kHz | a DSF file |
| DSD to DSD | C | a DSF file, DSD64 | a DSF file, DSD256 |

<!-- docs-run: skip="needs a converter; mydecoder stands for it" -->
```sh
audioproof quick mydecoder --class A --command "mydecoder {input} {output}"
```

`mydecoder` in front is only the name in the result. `--rate`, `--in-rate` and `--target-rate` choose other rates; a class B command can take the DSD rate as `{rate}`. Without `--command`, the names `reference`, `ffmpeg`, `dsd2pcm` and `sox-dsd` measure the built-in converter or that program, which must be on the search path.

The quick profile takes about a minute for the built-in converters on a desktop processor, plus the time of your converter. `--profile gate` runs only four tests: the floor, the levels, the noise and the alias tones. `--profile full` uses longer signals and finer steps.

## Measure several converters: the suite file

A suite file names the converters once, so that every run is the same:

<!-- docs-run: skip="an example, not a command" -->
```toml
[suite]
name = "decoders"
profile = "gate"
out = "report"

[[device]]
name = "dsd2pcm"
adapter = "cli"
class = "A"
command = "dsd2pcm {input} {output} --rate 176400"

[[device]]
name = "reference decoder"
adapter = "reference"
class = "A"
```

<!-- docs-run: skip="needs the suite file and its converter" -->
```sh
audioproof run suite.toml
```

Each device gets a folder under `report`, named after it: `report/dsd2pcm/results.json` and `report/reference-decoder/results.json`. [The suite file](options.md#the-suite-file) lists every key. A suite file is a program: run only one you trust.

## Read the result

`results.json` holds every figure. The parts you need first:

| Key | Meaning |
|---|---|
| `metrics.tone_0dbsacd.sinad_db`, `.thd_db` | SINAD and THD of a 1 kHz tone at 0 dB SACD |
| `metrics.dynamic_range.dr_a_db` | dynamic range, A-weighted |
| `metrics.noise.a_weighted_dbfs` | noise from 20 Hz to 20 kHz, A-weighted |
| `metrics.level` | what the converter does to the level; every other figure refers to the level of the input |
| `metrics.reference_floor` | what the tool itself reads without your converter. A figure within 6 dB of it is at the floor |
| `metrics.analysis_version` | results of different versions are not compared |
| `errors` | tests that failed, with the reason |
| `not_run` | tests that do not exist for this device, or could not be made, with the reason |
| `run` | the conditions: profile, rates, list of tests |

`quick` and `run` also write SVG plots into the folder `plots`. They end with status 1 when a test failed or nothing was measured. A converter has failed when it does not start, ends with an error, writes another rate or number of channels than asked, or writes far too little or too much sound.

Before you quote a figure, read [Accuracy](accuracy.md): a single run has a chance part, and some figures are noise of the test signal.

## Fail a CI job when a build gets worse

Measure a good build once and keep its `results.json` in your repository. In CI, measure the new build with the same suite and compare:

<!-- docs-run: skip="needs the suite file, its converter and a stored result" -->
```sh
audioproof run suite.toml
audioproof gate baseline/dsd2pcm/results.json report/dsd2pcm/results.json
```

`gate` prints one row for each of ten figures and ends with status 1 when a figure of the new result is worse than a fixed tolerance allows, or is missing:

```text
Figure                                     dsd2pcm     dsd2pcm      change       tol  verdict
SINAD, 1 kHz at 0 dB SACD                  143.600     143.600      +0.000     0.600  same
THD, 1 kHz at 0 dB SACD                   -161.806    -161.806      +0.000     1.500  same
Dynamic range, A-weighted                  146.267     146.267      +0.000     0.500  same
```

Both results must come from the same conditions: profile, class, rates, list of tests and analysis version. Otherwise `gate` refuses them with status 1 and says what differs. Make a new baseline when you change the suite or take a new version of audioproof.

The tolerances fit a converter measured on one machine. If your CI machines differ, or a figure of your converter moves more, measure the spread instead:

<!-- docs-run: skip="needs a converter, and takes several times as long as one run" -->
```sh
audioproof quick mydecoder --command "mydecoder {input} {output}" --repeat 8 --out old
audioproof quick mydecoder --command "mydecoder-new {input} {output}" --repeat 8 --out new
audioproof compare old new
```

With `--profile gate`, one such run of a DSD to PCM converter took about three minutes on a desktop processor. `compare` marks a figure only when the intervals of the two results do not overlap. [Repeatability intervals](options.md#repeatability-intervals) explains its verdicts.

## Checks with a fixed answer

These need no stored result:

| You want to know | Command |
|---|---|
| Does my lossless path change the audio? | [`identical original.flac captured.wav`](options.md#the-same-samples): status 0 only when every sample is the same |
| Do two builds of my decoder write the same audio? | [`null FILE.dsf "old=..." "new=..." --gate`](options.md#the-null-test) |
| Is my modulator good enough at DSD512 and DSD1024? | [`modcheck`](options.md#the-modulator-check): fixed limits |
| Is my FLAC decoder bit-exact, and does it survive damaged files? | [`audio-verify`](audio-verify/README.md) |
| What does my rate converter or my volume, dither or equaliser stage do? | [`resampler`](options.md#rate-converters), [`pcm-stage`](options.md#pcm-stages): figures, no verdict |

For the null test both decoders must write the same sample rate, and the file should be music: a steady tone cannot be aligned.

## When something goes wrong

| What you see | Cause |
|---|---|
| status 2 and `error:` | a wrong option or value |
| `was asked for DSD at ... Hz and wrote ... Hz` | the converter ignores the rate. Give it the rate in the command, for class B with `{rate}` |
| `these two results cannot be compared` | the conditions of the two results differ; the message names the one |
| a test under `not_run` | the reason is beside it. Alias tones exist only for class A below 352.8 kHz, for example |
| the run takes very long | a converter is stopped after an hour for one file; set `--timeout SECONDS` |
| not enough memory | fewer tests at a time: `--jobs 1` |

## See also

- [Command line options](options.md)
- [Accuracy](accuracy.md)
- [audio-verify](audio-verify/README.md)
- [Library](library.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

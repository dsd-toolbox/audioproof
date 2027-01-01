# Changelog

All notable changes are listed here, newest first. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## Unreleased

### Added

- `voice`: what is wrong with a separated or borrowed voice, and where, without its original ([how to read it](docs/options.md#what-is-wrong-with-a-voice)): a cut at the start or the end, a left-over after the last word, sharp sounds, a voice that is too quiet or goes under in what plays below it. Each finding has its time in the file. With `--own-voice` and `--own-bed` it compares with the voice in its own song, and with `--bed` it names the places where the music stops and the voice goes on. The limits are first guesses. Status 1 when something is found. Library: the module `voice`.
- `listener`: Bleedless and Fullness, what was added to a separated voice and what is missing from it, with the second in which each is worst. They are in every build, so a comparison without ViSQOL and Seabass has a score too. [How well each score agrees with listeners](docs/known-answers.md#agreement-with-listeners) is measured.
- `listener`: how good a changed sound seems to a listener who knows the original, for separated voices and lossy copies, beside level, delay and null depth ([how to read it](docs/options.md#how-it-seems-to-a-listener)). ViSQOL's audio mode is in the program when it is built with `--features visqol`; the 2f model comes from Seabass, a program of its own. Several files make one table, the best first, scored side by side (`--jobs`), and `--min-visqol` and `--min-2f` set limits for a test. For a separated voice the 2f model is the one to use: ViSQOL does not notice music that is left in, and a report without a 2f score says so. The scores [are those the authors publish](docs/known-answers.md#how-a-sound-seems-to-a-listener). They do not replace a measurement and say nothing about a good converter. Library: the module `listener`.
- `resampler` and `pcm-stage`: THD+N against level and frequency, dynamic range and idle noise as an analyser reads them, through a low-pass, a notch and CCIR-RMS weighting ([how to read them](docs/options.md#thdn-dynamic-range-and-idle-noise-through-filters)). They stand beside the present figures, which do not change, and are not called AES17 figures: [the conditions](docs/aes17.md#the-figures-through-filters). SoX and ffmpeg [read the same](docs/tool-comparison.md). The converter gets one more file, with 45 s of sound. Results get the key `filtered`. Library: the module `filtered`.
- `resampler` and `pcm-stage`: the maximum level that comes through and THD+N against the output level from there down, difference-frequency distortion (18 and 20 kHz) and modulation distortion (41 and 7993 Hz), in `filtered` beside the figures above and with names of our own too. `pcm-stage` also reads the crosstalk between two channels, in `channels`. The other figures do not change. Library: `filtered::difference_frequency`, `filtered::modulation` and `resampler::crosstalk_db`.
- The floor beside every figure: `quick`, `measure`, `run` and `modcheck` print what the reference chain reads at the same DSD rate and what the test file reads by itself, and mark a figure within 6 dB of one of them ([how to read it](docs/options.md#the-floor-beside-every-figure)). No figure and no verdict changes. `modcheck` runs the built-in modulator once more for each rate; `--no-floor` leaves that out. Results get the keys `metrics.floors`, and in `modcheck.json` `reference_db`, `test_signal_db` and `at_floor`. Library: the module `floors`, and `ModcheckOptions` has the new field `floor`.
- The level at the modulator's loop beside every figure of a class B or C converter and in `modcheck`, as `loop input` in dB SACD: that of the test signal and what the converter does to it. `modcheck --at-loop` raises the test signals by `--gain-db`, so that a converter that turns the level down is measured with 0 dB SACD at its loop ([which level](docs/options.md#the-level-at-the-loop)). No figure and no verdict changes without it. Results get the key `loop_input_db_sacd`, and `modcheck.json` also `gain_at`. Library: `ModcheckOptions` has the new field `at_loop`.
- `--input-format` for `quick`, `measure` and `modcheck`: the samples of the WAV files a class B converter reads. With `float64` the test file does not bound a figure at 192 dB any more ([which format](docs/options.md#the-format-of-the-test-files)). The default stays 32-bit integer, and no figure changes. `modcheck.json` gets the key `input_format`. Library: `ModcheckOptions` has the new field `input_format`.
- `--stop-band 220` for `quick`, `measure` and `modcheck`: a decoder with a stop band of 220 dB instead of 160 dB, which is the floor of the figures from DSD256 on ([when to use it](docs/options.md#the-stop-band-of-the-decoder)). The reference modulator at DSD256 reads -194 dB THD+N with it and not -178 dB. The default stays 160 dB, and no figure changes. The report names the decoder; results get the keys `run.decoder_stop_band_db` and `metrics.floors.decoder_stop_band_db`, `modcheck.json` gets `decoder_stop_band_db`, and `gate` and `compare` refuse results with different ones. The known answers say [how far down a one-bit stream is read](docs/known-answers.md#from--170-to--200-db) at each rate. Library: `decode::StopBand`, `decode_stream_with`, `decode_stream_f64_with`, `to_rate_with`, `DsdOut::with_stop_band`, `Converter::with_stop_band`, `Device::stop_band`, `floor::encode_decode_with`, `design_floor_with` and `reference_floor_with`, and `ModcheckOptions` has the new field `stop_band`.
- `--reference-modulator look-ahead` for `quick` and `measure`: the DSD64 that a class A converter reads comes from a modulator that follows 16 bit streams at a time and keeps the best one. The floor at 0 dB SACD is -171 dB THD+N with it and not -147 dB, so it shows more of a very good decoder, and `quick` takes about four times as long ([when to use it](docs/options.md#the-modulator-that-feeds-a-decoder)). The default stays the usual modulator, and no figure changes. The report names the modulator; results of class A get the keys `run.reference_modulator` and `metrics.floors.reference_modulator`, and `gate` and `compare` refuse results with different ones. Library: `modulator::Modulator`, `encode_stream_by`, `encode_to_file_by`, `floor::Reference`, `Converter::with_modulator`, `Device::modulator` and `Device::reference`.
- `modcheck --noise-modulation`: the noise in the audio band at silence and beside a tone from -100 to 0 dB SACD, in eight runs for each level, with the floors beside it and the change from level to level ([how to read it](docs/options.md#the-noise-against-the-level)). It is not judged. `modcheck.json` gets the key `noise_modulation` for each rate. Library: `ModcheckOptions` has the new field `noise_modulation`.
- DSD128 and DSD256 as `--source` of `modcheck`, `quick` and `measure`, and as `source` in a suite file, for a converter from DSD to DSD that a DSD64 source would hide ([a DSD source](docs/options.md#a-dsd-source)). Library: `ModcheckOptions::source_dsd`, a rate, takes the place of `source_dsd64`, and `modcheck::SOURCE_RATES` has the names.
- `resampler`: two channels with different signals, so that swapped, mixed or copied channels, a late channel and crosstalk are found, and signals at full scale, with peaks 3 dB above it between the samples, and 3 dB above it ([rate converters](docs/options.md#rate-converters)). Results get the keys `channels` and `full_scale`; a fault between the channels or an output that wraps round ends with status 1. The other figures do not change.
- A table of [AES17 against audioproof](docs/aes17.md): every measurement of AES17-2020 with its clause, and what audioproof does the same, differently or not at all.
- Library: the module `aes17`, with filters and test signals that AES17-2020 asks for: low-pass, notch, CCIR-RMS weighting and a dithered 997 Hz sine. No figure changes.
- `compare-devices FILE.toml`: every converter of a suite file is measured with the same signals, and one table (Markdown, CSV and JSON) has them all, sorted, with the level, speed and memory of each and the floor of the method beside them ([many converters in one table](docs/options.md#many-converters-in-one-table)).
- Suite file: `in_rate` and `input_format` for a class B converter that reads only some PCM files, such as 16 bits at 44.1 kHz. `gate` and `compare` refuse results with different input formats.
- Suite file: `container` starts a converter in a container without network, with `podman` or `docker` ([how](docs/options.md#a-converter-in-a-container)).
- Library: the modules `compare_devices` and `converter`, and `Subtype::name`.
- `--channels 2` for `measure`, `quick` and `pcm-stage`, and `channels = 2` in a suite file: the converter gets stereo with another signal in each channel, both are measured, and the less good one is reported beside the difference ([two channels](docs/options.md#two-channels)). It takes about two and a half times as long, and up to four times with a slow converter.
- A check between the channels, in the crosstalk test and in `pcm-stage`: order, gain, delay, polarity and length, and whether the noise is shared. The result is in `channels`.
- A [stress test](docs/options.md#the-stress-test) for class B and C, `stress`, in `quick`, `measure` and `run`: six signals at full scale and 6 dB above it, the noise, level, offset and longest run of equal bits during each, and how long the converter needs to come back. The profile `full` plays all PCM rates from 44.1 to 384 kHz. The built-in modulator is not given it.
- A page with the [known answer](docs/known-answers.md) that each figure is tested against, and the allowed error.
- A [comparison with SoX and ffmpeg](docs/tool-comparison.md) on the same files, with every difference, and one command that repeats it: `sh scripts/compare-tools.sh`.
- A page with the [OpenSSF criteria](docs/openssf.md) that the project meets, with the evidence, and those that are open.
- One more test signal for class A, `channels`, and 14 for class B: `channels` and those of the stress test. `audioproof stimuli --check` with a list of 0.4.0 reports them as not in the list.
- Known answers for [loudness, loudness range and true peak](docs/known-answers.md#loudness-and-peaks-of-a-file) with the signals of EBU Tech 3341 and 3342, and for [whole sweeps, image rejection and stability](docs/known-answers.md#whole-sweeps-images-and-stability). The comparison with ffmpeg has loudness and true peak too. No figure changes.
- Known answers [from -170 to -200 dB](docs/known-answers.md#from--170-to--200-db): the decoder and the analyser read a harmonic, noise and a 21 kHz line at DSD64, DSD128 and DSD256 as they are. The documentation now says that from DSD256 on the stop band of the decoder, and not the modulator, is the floor. No figure changes.
- The [floor of the decoder alone](docs/known-answers.md#the-floor-of-the-decoder-alone), without the modulator, at DSD64 to DSD1024: -178 dB or lower with the usual stop band of 160 dB, below -235 dB with 220 dB. No figure changes.
- The [OpenSSF criteria](docs/openssf.md) of the Baseline, level 2: those that are met, and those that are not.
- `audio-verify --encoder`: [is what a FLAC encoder writes really lossless?](docs/audio-verify/encoder.md) The encoder gets WAV files that are hard to encode, and each FLAC file is read by the built-in strict reader and by the official FLAC program, where that is installed.
- The strict FLAC reader takes 32-bit audio, so `identical`, `flac-decode` and `audio-verify` do too.
- Library: the module `verify_encoder`, `flac::inspect` and `flac::inspect_limited`.
- Library: the module `stress`, `Device::takes_full_scale` and `Device::pcm_to_dsd_float`.
- A software bill of materials (CycloneDX) for each release file, with an attestation ([the files](CONTRIBUTING.md#the-files)).
- The Linux release files can be [built again bit for bit](CONTRIBUTING.md#build-a-release-file-again). The program no longer has the home folder of its builder in it.
- `matrix --in-rate` and `--channels 2`, for a converter that does not take mono PCM at 88.2 kHz ([the matrix](docs/options.md#the-matrix)). Library: `matrix::run_with`, `matrix::Input` and `matrix::signals_at`.
- Library: the module `stereo`, `pcm_stage::run_channels`, `Device::fed_in_stereo` and `Error::StereoOnly`.

### Changed

- **A class B or C converter that fails at full scale ends with status 1**: an output that stands still, carries a large constant offset or falls silent, or a converter that ends with an error. The sentence starts with `FAIL`, on the terminal and in `results.json`. No figure of the other tests changes, and `gate` and `compare` still take results of 0.4.0.
- **A fault between the channels ends with status 1**: swapped or mixed channels, more than 0.01 dB or 0.02 microseconds between them, one inverted, or one that ends earlier. Before, only the crosstalk figures showed some of these, with status 0.
- `matrix`: a converter that refuses its input is told from a broken one. The row says which input it does not take, which one it takes, and the options for that.
- `--jobs` is the most tests at a time, and no longer always the number: on Linux, a converter waits when there is no memory for it beside the others, and the terminal says so ([how](docs/options.md#command-line-options)). No figure depends on it.
- A converter that takes stereo only gets one sentence that names `--channels 2`, and no longer a failure for every test. No `results.json` is written then, and `run` removes the one of an earlier run.
- The program is smaller, by 13 % on Linux x86-64: it is compiled as one unit, and the parts that do not calculate the signals are built for size. No figure changes, and the tests take as long as before.

### Fixed

- The floor beside the SINAD at the peak level of a class A converter counted runs in which the reference modulator had overloaded, which read anything, up to +65 dB THD+N. They are left out, as in the figure itself. With the modulator that looks ahead 3 runs in 100 do that; the figures of the usual one do not change where none did.
- **Exact digital silence** read as a large finite number, such as -2997 dBFS. It is `"-inf"` in the results now, a text because JSON has no such number, and `-inf` in the tables ([silence](docs/options.md#exact-silence)). THD, THD+N and SINAD of a silent output are `null`, not a perfect figure. `gate` and `compare` take both.
- `resampler`, `pcm-stage` and single-bit impulse floor (`onebit`): exact zero read as `-400`, `-300` or `-6000` dB instead of `"-inf"`.
- **A converter that mutes quiet input** was rated better for its noise. Exact silence never wins a noise figure now: `gate` and `compare` have the verdict `silent` for it, `gate` fails unless the figure is accepted, and `compare-devices` puts it last.
- A converter that was killed for lack of memory (signal 9 or status 137) is reported as out of memory. Before, the report had only the number.
- A cgroup v2 memory limit without a readable `memory.stat` still counts, and a converter killed for lack of memory is no longer retried with other inputs in `matrix` or with stereo in `measure`.
- `file`: at DSD256 and above, a loud tone in the audio band leaked into the noise of 20 to 50 kHz, which then read too high: by 10 to 25 dB at DSD256, and by about 60 dB at DSD512. The spectrum of files above DSD64 now has a window that does not leak, and lines 43 Hz apart, as DSD64 has. Files at DSD64 read as before.

## 0.4.0 - 2026-12-25

**Stored results have to be measured again.** The analysis version is 5. `gate` and `compare` refuse a result of an older version, with status 1: "analysis version differs". If your CI compares with a stored result:

1. Take the version of your converter that the stored result belongs to.
2. Measure it with 0.4.0, with the same command and options as before.
3. Store the new `results.json` in place of the old one.

Only ringing, filter corners and group delay changed. Every other figure is calculated as in 0.3.0, so your limits for THD+N, SINAD, noise and the rest stay as they are.

### Added

- A [container image](docs/container.md) of the Linux x86-64 program, `ghcr.io/dsd-toolbox/audioproof`, built by the release workflow from the release file, with build provenance, for each release from 0.4.0.
- `impulse.ringing` in `results.json`, for class A: the ringing at -60, -80 and -100 dB, as far down as the output can be read.
- `filter_summary.measurable`, as `impulse` and `group_delay_us` have it.
- Library: the module `onebit`, the impulse response of a DSD decoder without the noise of the DSD stream.

### Changed

- **Ringing, filter corners and group delay of a DSD to PCM converter (class A) are read without the noise of the test signal**, from single bits turned round in a DSD stream ([method](docs/accuracy.md#the-filter-of-a-dsd-decoder)). Before, at output rates of 88.2 kHz and more, they were mostly noise. Now they can be read down to about -116 dB with a 24-bit output, also at 48, 96 and 192 kHz.
- **Breaking: `pre_ringing_samples` and `post_ringing_samples` count output samples for class A.** They counted samples at 352.8 kHz.
- **Breaking: no figure and no plot where nothing could be measured.** The figures in `impulse`, `group_delay_us` and `filter_summary` are then null, for class A, B and C. They held numbers beside `"measurable": false`, and `filter_summary` had no mark at all. A program that reads them has to expect null.
- For class A, `impulse.peak_index` and `reference_chain_ntf.impulse` are gone from `results.json`: they described the old test signal.
- The published test signals of class A: `impulse.dsf` is replaced by `onebit_plain.dsf` and `onebit_turned.dsf`. `audioproof stimuli --check` with a list of 0.3.0 reports that as a difference.
- The impulse test of class A plays another signal, twice: up to 12 seconds of DSD64 for an output rate of the 44.1 kHz family and 27 seconds for the 48 kHz family; at DSD256 up to 24 and 109 seconds. Writing the streams takes memory that does not grow with their length, 241 MiB at DSD256.
- A class A converter whose output does not follow single bits, or changes by itself from run to run, has no impulse figures: `not_run` says why. The exit status changes only if you ask for the test with `--only`.

No command, option or exit status was removed or changed.

## 0.3.0 - 2026-12-24

Measuring PCM: rate converters, stages that keep the rate, and files that have to be identical. No figure of 0.2.1 changes.

**Known limit, also in 0.2.1:** ringing, group delay and filter corners of a DSD to PCM converter are often lost in the noise of the test signal. `results.json` then says `"measurable": false`, but still holds numbers: do not use them ([accuracy](docs/accuracy.md#filter-figures-that-noise-hides)).

### Added

- `identical`: do two WAV, AIFF or FLAC files hold the same samples? It searches a shift, names the first difference, and counts what is missing or added at the ends.
- `resampler`: measures a PCM to PCM rate converter (class D) for each pair of rates: pass band, stop band, images, aliases, impulse response and group delay, each with its measurement floor. Before each pair the measurement has to find the known faults of a linear interpolation.
- `pcm-stage`: measures a PCM to PCM stage that keeps the sample rate (class E): level and linearity, harmonics, noise and its shape in third octaves, and frequency response, with the floor of each figure. `--target FILE` reports the largest deviation from a response you state. Before a command is measured, a stage with a known fault has to read as its formula.

### Changed

- The program for Linux is about 18 % smaller: it no longer holds the table of its function names.

### Fixed

- **A `[[device]]` with neither `command` nor `adapter` is an error.** It was measured as the built-in converter, so a forgotten command gave that one's good figures under the converter's name. For the built-in one write `adapter = "reference"`.
- A converter that hangs or crashes at the first tone is run once. Before, every test started it again and waited for the time limit.
- `modcheck --reference` could not pass in the Rust version: the two rows on the difference between channels were never measured. The built-in modulator's one stream stands for both channels again. Its results now record the bits of two channels, so `modcheck --compare` calls a `--reference` result of 0.2.1 different from one of 0.3.0, although the bits are the same.
- `audio-verify --timeout` with a value that is no time above 0, such as `-1` or `nan`, is a usage error with status 2. Before, `-1` and `nan` ended with status 1, which the GitHub Action reported as `fail` instead of `error`, and `0` failed the decoder on every file.

## 0.2.1 - 2026-12-24

The first release of the Rust version, and the first one called audioproof. It has programs for Linux (x86-64 and ARM) and Windows.

There is a tag `v0.2.0`, but no release of it: a converter that turned the level down got better noise and dynamic range figures than it deserved.

**Read this if you used an earlier version.**

- **0.1.0 to 0.1.4 (Python) wrote tone levels 3.01 dB too low** in `results.json` and `results.csv`. They used the wrong reference: a full-scale sine read -3.01 dBFS. Affected are `fundamental_dbfs`, the multitone `tone_*_dbfs` and `residual_*_dbfs`, the J-Test `carrier_dbfs` and the linearity `measured_dbfs`, and any signal-to-noise ratio you worked out from one of them and a noise figure (3.01 dB too small).
  - Not affected: THD, THD+N, SINAD, dynamic range, noise figures, level errors, the plots, and every figure on the report pages.
  - To correct an old file, add 3.01 dB to the figures named above. `metrics.analysis_version` tells old from new: 2 or lower needs the correction, 3 or higher does not. The Rust version writes the right levels.

### Changed

- **dsd-measure is called audioproof now**: the program, the crate and the repository. There is no alias under the old name. In `results.json` the key `versions.dsd_measure` is `versions.audioproof`, and environment variables start with `AUDIOPROOF_`. Links to the old address and `git clone` are forwarded. **GitHub Actions are not:** a workflow with `uses: dsd-toolbox/dsd-measure/.github/actions/...` stops with `repository not found`, also when it is pinned. Change the address to `dsd-toolbox/audioproof/...`; the commit or tag stays the same.

### Removed

- **The Python version is gone from the main branch.** The project is now the Rust library and command line tool in `crates/`. The Python source stays in the history: the tag v0.1.4 has the last release, commit `9bf11baa8789` the last state. It is no longer maintained, and there will be no 0.1.5.
- With it went what the Rust version does not have yet: report pages and conclusions, FLAC, the `modcheck` options `--output-ext`, `--floor` and `--keep`, and the commands `limits`, `check`, `init`, `schema` and `cache`.
- Dropped as well: the browser interface (`dsd-measure ui`), the setup programs for Windows and macOS, the prebuilt wheels, the GitHub Action `gate` on the main branch, and the example reports. The releases 0.1.x still have the action; a workflow that pins it to their tag needs the new address (see above).

### Added

- The Rust version: a library crate and one command line program. It measures class A, B and C converters, compares two files (`null`), judges modulators at DSD512 and DSD1024 (`modcheck`), compares two results (`gate`) and reads dynamic range and loudness (`dr`). [Command line options](docs/options.md) has the list.
- The coefficients of the reference modulator are stored in the program, so every machine modulates with the same numbers. Results carry the range the chain itself has at DSD64, DSD128 and DSD256 (`reference_floor.chain_range`) when only the last bits of these coefficients change; at DSD64 its THD moves between -165.7 and -157.8 dB.
- `quick`, `run` and `measure` do up to four tests at a time (`--jobs`). The quick profile of the built-in decoder took 21 s instead of 61 s on a 30-core machine under load, with 0.73 GB of memory instead of 0.25 GB.
- `audio-verify`: is a FLAC decoder bit-exact, and does it survive damaged files? A built-in set of files, flipped bits, cut ends and random damage are compared with a strict reader in the program, which `flac-decode` also offers alone. `flac` 1.5.0 passes it. A [GitHub Action](docs/audio-verify/action.md) runs it in the CI of a decoder.
- For release checks: `null` takes one DSD file through two or more decoders, also converters that write DSD; `signals` writes the test signals; `modcheck --source dsd64` and `source = "dsd64"` in a suite judge converters that take DSD and write DSD. `--only` takes names with spaces or commas between them.
- `modcheck --stimuli DIR` keeps the input files, and `modcheck --compare A.json B.json` says whether two results hold the same output bits for the same input, for example from two machines. Results hold the hash of every input.
- Repeatability intervals: `quick`, `measure` and `run` take `--repeat N` (8 or more; `repeat = 8` in a suite file). The dither seed, tone phase, sub-sample offset and record start change from run to run, and the table gives each figure as `x +- y dB`. Without the option nothing changes.
- `compare OLD NEW` compares two such results. It marks a difference only when the intervals do not overlap. It ends with status 1 when a figure is worse, and 2 when one could not be compared.
- `stimuli` makes the test signals of the quick profile again and compares their SHA-256 with the published list. 40 of the 42 PCM files are byte for byte those of 0.1.4, two are new; the DSD files have a new list, because the Rust version's modulator writes other bits.
- `matrix` measures a decoder with test signals from SoX-DSD and a plain 5th-order loop as well as the built-in modulator, and a modulator through SoX-DSD and ffmpeg as well as the built-in decoder. A tool that is not installed is named, and the run is incomplete, with status 1; `--without` leaves its rows out.

### Fixed

- **Every figure refers to the level of the input.** Up to 0.2.0 the figures were held against fixed levels. A converter that writes 12 dB lower had noise, aliases and images 12 dB lower and up to 12 dB more dynamic range, although the music lost as much. The level is measured first now, for each DSD rate and input rate, and taken out of the whole output. It stands in every result as `metrics.level`. `gain_db` is a declaration that is checked, and no figure depends on it. The dynamic range is read from the -60 dB tone as it comes out, so turning down only quiet passages gains nothing either. A converter at the level of its input keeps its figures ([what the figures refer to](docs/accuracy.md#what-the-figures-refer-to)). The analysis version is 4, and `gate` does not compare results of different versions.
- The line for 24-bit noise in the noise plot counts with the output rate of a decoder; for a modulator there is none.
- **Class C, built-in converter:** it cut every sample at the peak level music may have, and with it DSD64's own ultrasonic noise. Its SINAD at 0 dB SACD read 61 dB instead of 147 dB, and a quiet signal could get a click. The stored results of the Python version have the same fault. `rate_null`, which compares a converter with this one, was limited by it as well.
- `measure` ends with status 1 when a test failed, for example because the converter did not start. It ended with 0.
- A suite file is read strictly: an unknown key, a value of the wrong kind or a key without an effect on that device is refused with a sentence. They were ignored, and `gain_db = 3` counted as 0 because it is a whole number. The same goes for options of `measure`, `quick` and `null` that do nothing for the device at hand. `gain_db` of a built-in device is refused as well; `null --suite` used it, `run` never did.
- The device delay is found in the audio band. For a modulator at DSD64 whose shaped noise is louder than the test impulse, it was read from the noise: 0.8 s for one converter whose true delay is under a tenth of a millisecond. The impulse, step, overload and polarity figures of such a device were wrong, also in the Python versions; at DSD128 and DSD256 none is known.
- For a converter started as a command, `rates` had no effect. Its command now gets each rate as `{rate}`; without `{rate}`, or when it writes another rate, the rate table is an error with the reason.
- **A converter that writes something else than it was asked for** is a failed test: another DSD rate, another number of channels, or too much sound. DSD64 written for DSD128 gave figures of DSD64 under the name of DSD128, and mono for stereo crashed the program.
- **`modcheck` has a limit for the level** (0.1 dB) and the option `--gain-db`. A modulator at half the level passed, and its noise and dynamic range even looked 6 dB better. For a converter that lowers the level on purpose, give its gain; noise and dynamic range then read higher and lower by that much than before.
- **`gain_db` applies to every figure of a class B device.** `noise_wide`, `ultrasonic` and the noise in the rate table were read without it.
- **A silent device** recovered from an overload "in 0 ms". Without the test impulse in the output the delay is not read, and the tests that need it have failed.
- `measure`, `quick` and `run` end with status 1 when a test named with `--only` could not be measured, and when nothing was measured. `results.json` names the tests that do not exist for the device in `not_applicable`.
- A converter is stopped after an hour, or after `--timeout` seconds, and has nothing to read on its standard input. One that hung blocked for ever.
- **A DSD64 decoder with 48, 96 or 192 kHz output** crashed the program in the level test. It is measured now; the multitone and the impulse need an output rate on the 44.1 kHz grid, and the result says so.
- `measure`, `quick` and `run` refuse a DSD rate of the 48 kHz family at the start. Some tests failed one by one there, and one crashed. `modcheck` judges modulators at 512x48 and 1024x48.
- A plot says how many points lie outside its axes, and no longer leaves out the last few points of a spectrum.
- A converter that writes far less sound than it got is a failed test with a sentence that says how much is missing. It crashed the program, and every other result of the run was lost.
- `null` does not trust an alignment when the delay moves by more than half a sample along the track, for example after a lost sample. Its lowest band begins at 20 Hz, as stated, not at 17.5 Hz. In the library, a sample that is not a number is an error; it could read as silence.
- In the library, `write_wav` returns an error for data without a channel, channels of different lengths and files of 4 GiB or more. It ended in a crash or wrote wrong sizes. A WAV file appears under its name only when it is complete.
- **`null` at 44.1 and 48 kHz** left out about 17.96 to 20 kHz: a fault there did not lower the null depth. The audio band is complete now.
- **`null` called two outputs identical that differ in level or polarity**, because it takes both away before it compares. `identical` now means the same level and polarity as well, and a gain from 0.0005 dB on is named (it was 0.095 dB). New: `null --gate` ends with status 1 when gain, delay, polarity or null depth is beyond its limit.
- **A silent output** read as a dynamic range of 2991 dB. Without the -60 dB tone in the output the dynamic range is not measured, the test counts as failed, and the run ends with status 1. `modcheck` no longer passes a figure without a value, except a search for tones that found none.
- **`gate` passed what was not measured.** A figure that is missing in one result or in both now fails it, unless it cannot exist for the device or is named with `--accept`. A scale that is no number above 0 is refused (`--scale nan` turned the gate off). It compares only results with the same profile, tests, test signal rate, DSD source and output rate, and without failed tests. `results.json` records these in `run`, so results of older versions cannot be compared.
- The alias rejection of the built-in decoder itself (`reference_floor.decoder_alone.alias_rejection_db`) was 8 to 13 dB too good, also in the Python versions: it is -175.6 dB at DSD64, not -187.7. The alias figures of the devices measured (`alias_tones`) were right.
- A delay outside the test signal gives "not run" with the reason; the polarity test ended in a crash.
- The stability test marks each level stable or not (`is_stable`). A loop that clipping keeps bounded but broken has no run of 28 equal bits; it is now caught by its THD+N.
- The ultrasonic noise has the density at 50, 100 and 200 kHz itself (`density_narrow_dbfs_hz`). `density_dbfs_hz` is the mean of the third octave around it, 5.6 dB higher at 50 kHz in DSD64.
- `version` of a `[[device]]` is a command; the first line it prints goes into the result as `device_version`.
- `--only` refuses a test name that does not exist and lists the names. Such a name was ignored: a run could measure nothing and still end with status 0.
- `modcheck` finds the test impulse, and reads its sign, in the audio band as well. The response rows of a modulator at DSD64 were "not measured", or could show the sign of a noise peak.
- The rate table of a class B device in the Rust version (`--rates`, suite key `rates`) measured every row at the device's main rate: the DSD128 and DSD256 rows held DSD64 figures. No release had this fault.
- Class C in the Rust version: the null of a rate converter is against the reference conversion of its input, and the noise with the DSD idle pattern is measured through the converter.

## 0.1.4 - 2026-12-18

This release carries the first parts of two larger requests: GitHub issue 9 (content analysis with `dr`) and GitHub issue 2 (the guided front end). Both stay open for the parts that follow.

### Added

- `dsd-measure dr` reads FLAC (8 to 24 bit, 1 to 8 channels) with a decoder in the tree: no FLAC tool or other package is needed. Frame CRCs and the STREAMINFO MD5 are checked, and a file that fails them is refused (issue 9, follow-up 5). Figures for existing inputs do not change.
- `dsd-measure dr FOLDER --against FOLDER` compares two releases of an album: tracks matched by title, then by position; per-pair DR and loudness change, a flag for a probably different master, and one sentence of result (issue 9, follow-up 3). `--json` writes the pairs.
- `dsd-measure dr FOLDER --against FOLDER --null` nulls each matched pair after fitting offset and level and prints the residual, so two releases of one master can be told from two masters (issue 9, follow-up 4).
- `dsd-measure dr FOLDER` measures every WAV, AIFF, FLAC, DSF and DFF file in a folder: one line per track and the album DR (mean of the rounded track values; issue 9, follow-up 2). `--json` writes all tracks.
- `dsd-measure dr` reads DFF (uncompressed DSDIFF) and AIFF, AIFF-C files as well as WAV and DSF (issue 9, follow-up 1). Figures for existing inputs do not change.
- Converter commands are split, quoted and located by `dsd_measure/cmdline.py`: on Windows a backslash in a path is kept, double quotes group, a bare path gets `.exe`, and a timed-out converter is stopped with its children; POSIX behaviour is unchanged. The Windows rules are unit-tested on Linux; a run on Windows still waits on a runner. Refs the twin of the macOS and Windows wheels and installers (#126).
- Prebuilt C core: `DSD_MEASURE_PREBUILT=1` builds a platform wheel for Linux x86-64 or aarch64 (`scripts/build-wheel.sh`) that ships the compiled core, so no compiler is needed on first use; without a wheel the core is built on first use as before. The `wheels` workflow builds and checks both (Install). Refs the twin of the macOS and Windows part, which stays open.
- `scripts/soak.sh` and a `soak` job in the candidate gate (and an extra weekly or by-hand run, `soak-gate.yml`): repeated full-profile runs with parallel workers inside a time cap, checking for hangs, worker leaks and result drift (release test plan).
- `scripts/fuzz_readers.py`: a time-boxed mutation fuzz of the DSF, DSDIFF and WAV readers, run by the candidate gate (plan row 11j; advisory, not in the verdict yet).
- `dsd-measure modcheck`: one command that judges a PCM-to-DSD or DSD-to-DSD modulator at DSD512 (22.5792 MHz) and DSD1024 (45.1584 MHz), and at 24.576 and 49.152 MHz, against fixed limits, with a JSON result and an exit status for a converter's CI. It measures noise and dynamic range to 20, 50 and 100 kHz, THD+N and harmonics at four levels, two-tone IMD, idle tones with zero and very low input, DC, overload recovery, the noise of the bitstream up to half the DSD rate, passband ripple and group delay, channel match, polarity and whether two runs give the same bits; `--form full` adds the multitone, a level ladder, three more frequencies and a 20 s hold. Lower rates are listed beside the high ones as reference rows, `--source dsd64` feeds DSD64, `--reference` measures the built-in reference modulator as the meter's own floor and reads two known defects back, and `--compare` compares the output bits of two machines. [DSD512 and DSD1024](docs/high-rates.md) has the method, the limits and the evidence.
- `dsd-measure ui`: a local browser interface (loopback only, token and CSRF protected) with three pages: compare converters or encoders, compare two DSD files, analyse one file. Design: docs/design/webui.md.
- File analysis (`dsd_measure.fileanalysis`): level, dynamic range by the Pleasurize Music Foundation method and the bitstream spectrum with ultrasonic band levels, for DSF and DFF files read in chunks.
- Every device report folder also holds `plot-data.json` (the arrays its plots are drawn from), so two runs can be drawn together later; the web UI uses it for overlay plots of two compared runs.
- `dsd-measure check TARGET` and `dsd-measure compare ITEM ITEM ...`: two guided commands that choose the engine from what is named. `check` measures a converter as `quick` does, or prints the figures of a WAV or DSF file as `dr` does. `compare` measures two or more converters side by side, runs the null test for a DSF or DFF file followed by decoders, or puts the figures of two or more audio files side by side. No figure or report changes; `quick`, `run`, `null` and `dr` stay.
- `dsd-measure schema`: every setting of `check` and `compare` as JSON (name, type, choices with labels, default, help), with the converters known by name and whether each is installed. The command line of the two commands is built from the same table, and `dsd_measure.verbs.run(verb, settings)` runs them from a dict, so a front end can generate its forms and call the engine without a suite file. First part of the guided front end (GitHub issue 2).
- `requirements.lock`: NumPy, SciPy, matplotlib and their dependencies with the SHA-256 of every wheel (`pip install --require-hashes`).
- `containers/dsd-measure/Containerfile`: dsd-measure on a Fedora 43 base named by digest, installed from the lock.
- `dsd-measure stimuli --write|--check FILE` and `stimuli.sha256`: the SHA-256 of every test signal of the quick profile with the versions that made it. PCM signals must match on every machine; the reference modulator's DSD signals are reported and fail only with `--strict-dsd`. A `stimuli` CI workflow runs it on Linux x86-64 and on macOS.
- Reproduce a number, with what the check found: identical PCM signals everywhere checked, identical DSD signals for the locked versions, other DSD bits for other NumPy and SciPy versions.
- `dsd-measure dr FILE` (first part of the content-analysis mode, issue 9): dynamic range (DR meter style, from the published method), integrated loudness (LUFS), loudness range, sample and true peak, PLR, crest factor and clipped runs for one WAV or DSF track. A DSF file is decoded to 44.1 kHz and measured in 0 to 20 kHz; the decoder, filter and level reference are printed. `--json` writes the figures. Comparison across releases, albums and FLAC follow separately.
- Dynamic range is read over up to three non-overlapping windows of the -60 dB step. `dynamic_range.dr_a_windows_db` and `dr_spread_db` give the figures and their spread; above 1 dB a note in the report says the noise may depend on the device's recent history. The headline figure is unchanged (the last window). Refs the twin of GitHub issue 8.
- When the windows of the -60 dB step differ by more than 1 dB, a separate -60 dB tone ramped in from silence is also run and reported as `dynamic_range.isolated` (no staircase history); the headline is unchanged. Refs the twin of GitHub issue 7.
- Class B image rejection (`image_rejection`, issue 5): tones at 80, 90, 95 and 99 % of half the input rate go to a PCM-to-DSD device; the image of each, at the input rate minus the tone, is read in the decoded output and the worst is reported (dB re the tone) for the device's DSD rate. The level includes the device's noise, so it is an upper bound. Class A devices keep the alias tones.
- Class C, a device with DSD in and DSD out (DSD rate conversion, for example DSD64 to DSD256). Set `class = "C"` in a `[[device]]` table with `target_rate` (default 11289600, DSD256). `adapter = "reference"` is the built-in reference rate converter; `adapter = "cli"` with a `command` containing `{input}` and `{output}` (both DSF files) measures a tool. The device is fed the DSD that class A devices get; its DSD output is decoded by the reference decoder and analysed with the class A tests. The new test `rate_null` runs the 32-tone multitone through the device and through the reference converter, aligns the two decoded outputs in delay and gain and reports the residual in 20 Hz to 20 kHz. `quick --class C`, `signals --class C` and the `import` adapter (`class = "C"`, `adapter = "import"`) also work with class C.

### Security

- The gate action installs NumPy, SciPy and Matplotlib from `requirements.lock` (every wheel by SHA-256, `pip install --require-hashes`) and dsd-measure from its own checkout with `--no-deps`. Install has the same hashed route for a tool install, and `pyproject.toml` names the exact NumPy, SciPy and matplotlib versions of the lock, so a plain install gets them too.
- Every report records the NumPy, SciPy and matplotlib versions and whether they are the locked ones (`versions` in `results.json` and `provenance.json`, "Tool versions" in the details).
- `scripts/check-install-routes.sh`, and a job of the gate self-test, check that the three ways of installing make identical test signals (the SHA-256 of every file).
- Reports record no absolute path of a program or of an imported folder (it can name the user's home folder). They record the program's name, version and the SHA-256 of its executable. `DSD_MEASURE_RECORD_PATHS=1` or `record_paths = true` in `[suite]` records the paths again.

### Changed

- `docs/options.md` says that neither SoX-DSD trellis setting is better for every modulator and figure, with the measured sdm-8 and clans-8 effects, and that the `clans-8` device of `examples/suites/sox.toml` runs at the default.

### Fixed

- A DSF, DFF or WAV file whose header has zero channels, a zero block size or a zero rate is rejected with an error that names the header fields, and the commands report it as a bad file.
- The release test plan called the 104 dB null depth in 18 to 20 kHz "the common-rate resampler's edge". The multitone has little energy there; a synthetic ceiling for the pair of rates is about 185 dB.
- The 15 kHz tone test called the largest bin of the noise "the strongest unwanted tone". A component is now called a tone only when it stands 15 dB or more above the median of the 100 bins either side (the largest of 2^17 noise bins stands about 12 dB above, and 15 dB happens about once in 30,000 records); otherwise the sentence says it is a noise peak. `tone_15k.audio_band` in `results.json` gains `line` and `over_median_db`; no existing number changes.
- The IMD sweep row said "worst CCIF / SMPTE". Its SMPTE figure is the highest of five levels, normally the -60 dB SACD point, where the device's noise sets it. The row is now "highest CCIF / SMPTE figure" and says so.
- `sacd_extract` is no longer a preset. It extracts tracks from an SACD disc image and cannot convert a DSF to PCM, so measuring it as a converter measured an error path. Naming it as a converter (`quick`, a suite `adapter`, or `null`) stops with a message that says what to do instead; an explicit `--command` is still the user's call.

## 0.1.3 - 2026-11-25

A faster run, the release gate as a step for GitHub Actions, and fixes to the null test, the long records of the full profile and class B devices fed at 48 kHz-family rates. The faster interpolator changes the reference modulator's bitstream, so every figure read at the noise floor is a new draw from the same distribution (see Changed).

### Added

- A cache of encoded test signals. The reference modulator's output for a signal is kept per user (`~/.cache/dsd-measure/stimuli`, private, 4096 MiB limit, oldest read deleted first) and read back by later runs and by every further device of a suite. An entry is named by a hash of the signal, the rates, the design, the dsd-measure version, the encoder's source, the NumPy and SciPy versions and the machine type, and is checked by hash on every read. `--no-cache` and `DSD_MEASURE_NO_CACHE=1` switch it off; `dsd-measure cache` shows it, `--clear` empties it and `--key` prints the name to save it under in CI. `DSD_MEASURE_CACHE_DIR` moves the folder and must be an absolute path: a relative one is an error (exit status 2), not ignored. No number changes.
- Parallel runs: the tests of all devices run in worker processes (`-j N`, `jobs = N` in the suite, `DSD_MEASURE_JOBS`; default all cores up to four, then half, at most 16). The report is the one a single job writes, number for number.
- A `gate` profile: the reference floor, the level steps, the noise and the alias tones of the quick profile, with the quick profile's signals and therefore its numbers.
- `dsd-measure gate OLD NEW`: compares two device results figure by figure and exits 1 when one is worse beyond the measurement's repeatability. It judges figures, not output bytes. A NaN or infinite figure counts as not measured, so it fails when it appears in the new result. It exits 2 and prints no PASS when it cannot compare: nothing was measured in both results, a result does not record its analysis version, device class or DSD rate, or two report folders with a `provenance.json` differ in input rate, output rate or profile (the `gate` and `quick` profiles are comparable).
- The repeatability of every figure, measured over 24 runs of the reference chain with different noise realisations (docs/accuracy.md, "Repeatability"; `scripts/repeatability/run.sh` repeats it).
- docs/performance.md: run times by release.
- A reusable GitHub Actions step for the release gate (`.github/actions/gate`): it installs dsd-measure from its own pinned checkout, measures the previous release and the candidate with the gate profile, and fails the job when a figure is worse beyond repeatability. It writes the table into the job summary and keeps the report as an artifact. A workflow in this repository (`gate-selftest`) runs it on every pull request and push, on Ubuntu and macOS.
- Documentation page Use dsd-measure in your project's CI, with a copy-paste workflow, how to choose the previous release, how to read a failure and example suites for ffmpeg and SoX (the SoX suite has not been run).
- `null` estimates each device's passband and flags a pair that is not like-for-like in band (`trust.not_like_for_like`, with both bandwidths). It sees two devices that are both cut, at different frequencies, and ignores two noise floors that differ far below the music; a cut at or above 20 kHz is recorded and worded as information, with `trust.null_band_affected` false, because the null band is not affected. The estimate and its limits are in [methodology limits](docs/accuracy.md#what-is-not-claimed). An alignment whose in-band correlation is below 0.5 is marked untrustworthy (`trust.untrustworthy`): the report gives no depth band for it and `dsd-measure null` exits with status 1, as does `dsd-measure run` for a suite's `[null]` table (its last lines name the pair).
- Every report (device, comparison and null test, HTML and Markdown) ends with "Measured with dsd-measure X.Y.Z" and the project address, and every plot carries the same line in small grey text under the figure. The version is the one recorded in the results when there is one.
- `NOTICE` and `LICENSES/CC-BY-4.0.txt`. The documentation and the example measurement data are CC BY 4.0, the code stays MIT OR Apache-2.0, and reports you generate are your own (README, "Licence and credits"). The licence files ship in the sdist and the wheel.

### Changed

- The SoX-DSD adapter's default `trellis` is SoX's own settings (`"default"`), no longer `"32x32"` (`-t 32 -n 32`), which understated the tool: `sdm-8` at +6.0206 dB input on the built-in stimulus (DSD64, 0 dB SACD) reads SINAD 140.8 dB and A-weighted noise -156.5 dBFS with SoX's own settings, against 138.6 dB and -147.5 dBFS with 32x32. `trellis = "32x32"` still selects the old setting. No figure in these docs was made with the old default: the rows of the SoX-DSD tables in `docs/accuracy.md` name their trellis.
- The interpolator in front of the reference modulator runs each filter stage as FFT convolutions (`scipy.signal.oaconvolve`, one per polyphase branch) instead of the direct form. Same filters; the interpolated signal differs by rounding only (below 1e-14 of full scale, -280 dB). The modulator is chaotic, so its bitstream for signals above the dither level is a different one with the same statistics. Proof that no figure moved: 12 perturbed runs of the quick suite with each interpolator; of 323 figures that vary with the noise, 18 differ between the two at p < 0.05 (16 expected by chance), 4 at p < 0.01 (3 expected), none at p < 0.001. The reference floor reads -146.91 dB THD+N (standard deviation 0.08 dB) against -146.95 dB (0.11 dB) before; SINAD 146.88 dB (0.11) against 146.90 dB (0.14). One report is one draw: SINAD of the reference chain prints 146.9 dB where 0.1.1 printed 147.0 dB, and its multitone floor 152.7 dB where 0.1.1 printed 150.7 dB (that figure's standard deviation is 0.7 dB; the 0.1.1 chain reads 151.0 to 153.7 dB over 12 noise realisations).
- The slow test of the multitone range at every output rate expects 152.4 dB within 2.2 dB (the mean and three standard deviations over noise realisations) instead of 150.7 dB within 1 dB, which was one realisation and narrower than the figure repeats.
- The example report in `examples/reference-chain` is regenerated.
- The headline `null_depth_db` of the null test is the depth in the null band (20 Hz to 20 kHz, or the band both devices pass when that is narrower). The full-band figure, which this key held before, is `null_depth_fullband_db`.
- The default number of jobs also counts the memory and CPU limit of a container or a systemd scope (`memory.max`, `cpu.max` of the control group), not only the machine's free memory and cores. Under a 4 GiB limit the default was up to 16 jobs and the kernel stopped the workers; it is now 2.
- `dsd-measure gate` separates the figures in its FAIL line with semicolons (the figure names hold commas).
- The build needs setuptools 77 or newer (licence files in the package metadata, PEP 639).
- **Measurement changes.** Compare figures only between runs of the same dsd-measure version; 0.1.2 and 0.1.3 measure the same things but not with the same bits. Cause: the faster interpolator (see Changed) gives the reference modulator a different bitstream for the same signal. The null-test source of pysacd's quality suite (seed 20261124, 20 s) hashes to `5defb027...` on 0.1.3 and `128f6ecb...` on 0.1.2; 0.1.3 with the direct-form interpolator (`encode.INTERPOLATOR = "direct"`) reproduces `128f6ecb...`, and the hash is the same with NumPy 2.5.2 and 2.5.5 (SciPy 1.18.1), so it follows the code, not the library versions tried. Figures that read the modulator's noise move as a new draw. The alias image of a filter that rejects more than the modulator's noise at the image frequency (about -150 dB or deeper) has a spread of 1.3 to 2.3 dB (standard deviation of the worst of six images over 12 draws); two draws commonly differ by 2.6 to 3.0 dB, and by up to 6 dB among twelve draws (the 12-draw ranges were 3.6 and 6.0 dB for a decoder with a deep, about 200 dB, stopband). The same test with a filter that leaks (about -127 dB) has a spread of 0.07 to 0.09 dB, so its figure moves by 0.0 to 0.25 dB (the 12-draw ranges were 0.20 and 0.25 dB). Both interpolators give a similar distribution (means within 0.5 dB); neither reads systematically higher or lower. What to compare: a 0.1.2 alias figure with a 0.1.3 one only to the spreads above. For a release comparison run both releases of the device under test with the same dsd-measure version.

### Fixed

- `null` aligned over the full band, so uncorrelated ultrasonic noise (two DSD outputs, or PCM that still holds DSD noise) or a level difference could give a wrong delay, inverted polarity and a depth near 0 dB ([#4](https://github.com/dsd-toolbox/dsd-measure/issues/4)). Delay, polarity and gain are now found in the null band with a normalised, band-limited correlation.
- The full profile no longer keeps its long records in memory: the reference modulator and decoder, the stability figures and the DSF reader and writer work in pieces, with the same bits and the same figures. A 60 s stability hold at DSD256 peaks at 1.4 GB where it needed tens of GB ([#3](https://github.com/dsd-toolbox/dsd-measure/issues/3)).
- The class B impulse and step tests work with a 48 kHz-family input: they are read at the smallest 44.1 kHz-family rate at or above the input rate, with the stimulus placed on decoder samples ([#7](https://github.com/dsd-toolbox/dsd-measure/issues/7)).

## 0.1.2 - 2026-11-24

Usability fixes from a first-run study of 0.1.1, and the fixes a hostile methodology review of this release asked for before it was tagged: measurement language in place of audibility language, no AES17 claim, fairness inputs recorded, every output word length handled, and a page of limits. No analysis number of the reference chain changes; the regenerated example reports differ in text only.

### Added

- `CITATION.cff` and a README "How to cite" line, for GitHub's cite button and the Zenodo archive of each release.
- [Methodology limits](docs/methodology-limits.md): what the tool can and cannot claim today, what follows AES17-2020 and what does not, and what would close each gap. Linked from the README.
- Every device's version (what its `--version` prints, a `version_command`, or a `version` declared in the suite) and the SHA-256 of its executable are recorded in `provenance.json`, `results.json` and the "What was measured" details (`tool_versions()` is now implemented for every adapter; a program that prints no version is recorded as such). The run prints a note when a version could not be read.
- A comparison of devices measured at different output rates, DSD rates or integer word lengths is marked "Not like-for-like": the run prints a warning, `comparison/results.json` records `like_for_like` and each device's conditions, and distortion and noise are not compared.
- The SoX-DSD adapter records its level mapping (the 0 dB SACD tone enters at 25 % or 50 % modulation) in the report, and `examples/suites/sox.toml` measures `sdm-8` at both mappings beside `clans-8`.
- The output word length handling covers every integer width: the report states the SINAD that plain rounding and TPDF dither allow at the output rate (24-bit at 44.1 kHz: 140.7 and 135.9 dB), marks a figure inside those bounds "Not judged: output format" and does not rank it, in the device report, the comparison and the null test. The row is now "Output format" and shows the kind, width and rate of every output.
- The output word length of every file a converter writes is read from its header and recorded in the provenance. When an integer output may limit SINAD (see the word length item above), the verdict is "Not judged: output format" instead of a verdict on the decoder, the comparison does not rank distortion and noise for that device, and the null test says its depth is limited by the output format and gives the ceiling.
- An `ffmpeg` preset, so `dsd-measure quick ffmpeg`, `adapter = "ffmpeg"` and `dsd-measure null track.dsf ffmpeg` work. It asks for 32-bit float output and, if the ffmpeg build cannot read DSF files, gives it DFF files.
- A pre-flight check: each device converts a 0.5 s test signal before anything is measured. A missing program, a failing command or an empty, silent or short output stops the run in about a second with the tool's own error printed once, no report and status 2. A suite is checked in full before its first device is measured.
- `dsd-measure null FILE [DEVICE ...]`: a positional file and preset names, with the built-in reference decoder as the baseline when one decoder is named. A missing tool is reported before the file is read.
- A one-sentence "Result:" at the top of every device, comparison and null report (HTML, Markdown and `results.json`) and as the last line of terminal output.
- A numbered progress line for every test (`[3/17]`) with the time left.
- Bare `dsd-measure` prints three lines saying what to type; a DSD file given to `quick` or on its own is answered with the `null` command for it; an unknown converter name lists the presets and the `--command` line to type.
- Presets take extra arguments: `quick dsd2pcm --args '--filter pysacd'`, `args = "..."` in a suite file, `dsd2pcm:--filter pysacd` for the null test.
- A stopband row that says "not measurable at this output rate", with the reason, when the output rate leaves no test tone above its Nyquist frequency (352.8 kHz and up).

### Fixed

- The `dsd2pcm` preset ran `dsd2pcm {input} -o {output}`, but dsd2pcm takes `IN OUT` and rejects `-o`, so `quick dsd2pcm` failed (the user guide had the same command).
- `signals.json` recorded the hash of the sample array as `sha256`; it is now the file's SHA-256, and the array hash is `samples_sha256`.
- The end-of-run line named "the reference floor" for a whole device when any row was at its own floor, in practice the peak-level SINAD row (floor 129.2 dB against 147 dB for the 0 dB SACD rows). It now lists the rows at their own floor.
- SINAD and THD+N were two rows with the same number; they are one row, and THD (harmonics only) has its own.
- The reference floor's dynamic range is shown to 0.1 dB everywhere (it read 151.8 dB in one place and 152 dB in another).
- The null report's per-channel table labels its two null depths (20 Hz to 20 kHz, and the full analysed band).

### Changed

- Verdicts, Result sentences, reports and docs state measurements and make no statement about hearing. "Transparent", "Inaudible in normal listening" and "Audible risk" are now "At least 120 dB down", "At least 87 dB down" and "Under 87 dB down"; "technical, not audible", "a difference in sound is not expected", "too little to change the tone" and "kinder to amplifiers" are gone; the null test's tiers are depth bands ("depth band 100 dB or more") with no audibility words. Verdict ids changed in `results.json` (`transparent` to `margin-120`, `inaudible` to `margin-87`, `audible-risk` to `margin-low`, `may-matter` to `notable`, `technical` to `difference-low`, `indistinguishable` to `same`, `unsettled` to `no-threshold`) and so did two threshold names (`hearing_range_db` to `range_120_db`, `cd_floor_db` to `dither16_db`).
- The 87 dB reference (the noise of dithered 16-bit on the reference scale) is no longer called settled: Meyer and Moran 2007 report no detection at normal volume but detection of the loop's noise floor in a brief two-subject test at 14 dB of extra gain, and easily above it, and Reiss 2016 finds a small but statistically significant effect. Thresholds whose source the authors have not read (Fielder, Jesteadt et al., Blauert and Laws) say "cited, not checked against the paper".
- A comparison states "X measures N dB less than Y in this metric under these conditions" and "no repeatability interval has been measured yet"; it marks no better cell (there is no bold), because no repeatability interval exists to say a difference is more than noise.
- The AES17 attributions are corrected: only the 20 kHz band edge and the dBFS-re-sine convention follow AES17-2020. The test tone (1 kHz, not 997 Hz), the weighting (A, not CCIR-RMS), the notch, the levels and the dither differ, and the report legend says so.
- The SoX-DSD adapter's default modulator is `sdm-8` (it was `clans-8`, which read 21 dB worse in the accuracy checks).
- The word-length limit follows the tone level the tool actually wrote (measured gain error and any `gain_db`), and the null test compares the rounding noise after the applied gain. The "Not judged" text says the figures cannot be told from the file format.
- The comparison table does not mark a better figure, and tags the cell "format", when a device is format-limited. The pre-flight is capped at 120 s, converters no longer read the terminal (stdin), and WAV headers are read chunk by chunk (a `fmt ` chunk after a large chunk, a short one, or a zero rate no longer fail), including the valid bits of extensible files.
- The README Quick start measures ffmpeg (`dsd-measure quick ffmpeg`). The reference chain's self-test (`dsd-measure init`, `dsd-measure run suite.toml`) is described as such.
- The comparison headline says "in the audio band".
- Messages for mistakes the user can fix no longer carry a Python exception name.
- Links in the README and in reports point at the dsd-toolbox organisation. The report's "Run as" line shows the command template, not an example path that never existed.

## 0.1.1 - 2026-11-24

### Security

- audit-public.sh reads its private-names list from outside the repository and fails closed.
- The compiled core is now built and loaded from a private per-user cache.

### Fixed

- Report figures that reflected the analysis, not the device (found by a separate internal review of 0.1.0, each now with a regression test): the class B multitone range (read about 30 dB low), the stopband (read -81 dB for a filter that is -156 dB; now an upper bound from tones that start 20 kHz below the output rate), overload recovery (the analysis filter spanned +-46 ms at 44.1 kHz), the ultrasonic "peak" (the band edge), the noise headline (the stimulus dither), the J-Test sideband (noise at the farthest position; each position is now compared with its own neighbours), multitone at 48 kHz-family rates (a nonsense figure with no warning), spectrum plots (tones 7.2 dB low), linearity (stopped at -123 dBFS and hid failures), THD+N against frequency (no harmonics from 10 kHz up) and the peak-level SINAD of class A devices (the reference modulator's fallback design, now named in the row with its own floor).
- A second review of 0.1.1 found that four of these fixes held only at a 44.1 kHz output. Now: the multitone of a class A device is decimated to 44.1 kHz before the rectangular window at every output rate (it read 106 to 138 dB at 88.2, 176.4 and 352.8 kHz for a chain that reads 150.7 dB); the stopband tones start at the output rate minus 20 kHz and the row says "upper bound", "or deeper" and the tones tested (at 88.2 kHz it read the filter's transition band as -9 dB); the impulse, filter and group-delay measurements report "not run" at 48 kHz-family rates; the filter rows print "not measurable" when the DSD stream's noise sets the ringing threshold above -60 dB (every output rate of 88.2 kHz or more on the reference decoder); and the device delay is found and removed before the impulse, step, overload and polarity tests, and the first impulse is not used (a 1000-sample delay made a linear-phase decoder read minimum phase and inverted).
- Limits that remain: the filter rows are "not measurable" for wide-band outputs, so they are shown only for 44.1 kHz outputs in practice; the filter, group-delay, polarity and stability conclusions stay off; the stopband is an upper bound read from at most six tones (two at 176.4 kHz, none from 192 kHz); see [accuracy](docs/accuracy.md#what-is-not-claimed).
- The dither of silent inputs is about -194.85 dBFS over 20 kHz (the label said -162, which is the A-weighted noise of the reference chain with that dither in).
- Wide-band THD: a 20 Hz sine read -61 dB, and noise could be counted as harmonics; the lobes are cut as for THD and the local noise is a mean with a 10 dB margin. The treble sentence is scoped to the 20 kHz band.
- THD of a tone below about 27 Hz counted the fundamental's skirt as second harmonic (a 20 Hz tone with a -80 dB harmonic read -61 dB).
- The alias image is read at its folded frequency (output rate minus tone), not at the largest bin, which was noise.
- DSF and DFF files are padded with the DSD idle pattern, not zeros (a burst at -100 % modulation at the end of a file read as distortion).
- WAV float files carry the extended fmt and fact chunks, which strict readers (SoX) expect; `write_wav` failed for multichannel 24-bit files.
- Temporary work folders are removed when a run ends, including after an error or Ctrl-C.
- A brace in a command template (`awk '{print}'`) no longer crashes the run; only `{input}` and `{output}` are replaced.
- A timed-out device command is killed together with its child processes; the FLAC conversion and the container wrapper have timeouts too.
- The `quick` command no longer breaks on quotes in a name or path; two devices whose names give the same report folder are refused instead of overwriting each other.
- Install instructions: `pipx install git+...` needs git, which a minimal system lacks; the install lines now include it.

### Changed

- Results differ from 0.1.0 (`metrics["analysis_version"]` is 2, reference chain version 2). Noise in dBFS is referred to the rms of a full-scale sine (AES17, ASR), 3.01 dB higher than the 0.1.0 mean-square figures; the silent-input dither is 32-bit level; the ultrasonic peak is replaced by densities at 50, 100 and 200 kHz, band-integrated levels and the highest third-octave band; the stopband comes from the alias tones; multitone tones and residual run to 20 kHz.
- At the +3.1 dB SACD peak level the reference modulator uses order 8 at gain 1.3 (about 129 dB SINAD at DSD64, was order 7 at 122.5 dB); rows made at that level name the design and carry its own floor.
- Class B reports no longer show the filter type, ringing, cut-off or group delay: for a modulator those figures describe the reference decoder. They stay in `results.json` as `reference_decoder_only`.
- A `cli` device's command is split into words and run without a shell by default. To migrate, add `shell = true` to any device whose command uses `|`, `>`, `&&`, `;` or globs. A suite file is a program: run only suites you trust.
- `dsd-measure` exits 1 when any test raised an error (the report is still written), 2 on a fatal error and 130 on Ctrl-C; user mistakes print a one-line error instead of a traceback.
- `dsd-measure signals DIR` writes every signal a run feeds a device (a DSF per test for class A, a WAV per test for class B) with `signals.json`, so the `import` adapter workflow can complete a report; it wrote five WAV files before.
- Class B reports show their notes in HTML and Markdown, and the comparison report lists every device's notes. `-v` on `run` and `quick` shows device details.
- The compiled core is built with `-ffp-contract=off`, so the bitstream does not depend on the CPU's fused multiply-add. The unused `pyyaml` dependency is removed.
- The measurement footprint now states what the code does (durations, settling, noise averages, multitone, stability holds, mono channels) and lists every reduced method; IMD conventions are stated in the labels.

### Added

- Conclusions: "Transparent" now counts image rejection; the overload sentence states the 10 ms resolution and calls the class A burst a loud burst, not an overload.
- Null test: the verdict no longer says a shallow null is "potentially" or "likely audible" (a null cannot say that: an all-pass difference reads 27 dB); the 17.96 to 22.6 kHz band is cut at 20 kHz so 18 to 20 kHz is in the verdict; a copy that is 0.1 dB louder is not plain "identical".
- Signal sets include a `latency` signal (an impulse in silence) that the time-domain tests use to find the device delay.
- Conclusions at the top of every report: a few plain sentences made by fixed rules from the figures, with the evidence and the published thresholds behind each (docs/conclusions.md).
- `dsd-measure null`: a real-music difference (null) test of two or more decoders on your own DSF or DFF file, with a verdict and an optional difference WAV.
- `--plan` for `run` and `quick`, a clear run log, a "What was measured" block in every report, `dsd-measure signals --list`, and a README "How it works" with a worked example.
- Accuracy validation ([docs/accuracy.md](docs/accuracy.md)): a separately written second analyser that must agree with the main one on more than 300 known-answer cases, SoX and ffmpeg cross-checks, and `scripts/validate.sh` to re-run it.
- Floors for IMD, multitone, crosstalk, J-Test, alias and peak-level figures, and the "at the reference floor" flag on them.
- SoX-DSD adapter options `input_gain_db` and `trellis`.
- A release test plan (docs/release-test-plan.md), a CI workflow (ruff and the tests on Python 3.11 and 3.13), and tests for the class B measurement path, the private cache, command templates, timeouts, cleanup, exit status and every fixed finding.

## 0.1.0 - 2026-11-23

### Added

- The measurement footprint ([docs/footprint.md](docs/footprint.md)): 19 tests of DSD to PCM converters (class A) and PCM to DSD modulators (class B), with the reduced methods listed honestly.
- A reference modulator (single bit, Legendre zeros, order 8 down to 5 behind a stability guard) and a long linear-phase reference decoder, and the reference floor in every report: about -147 dB THD+N at DSD64 and -176 dB at DSD128, with the decoder alone below -280 dB. Figures within 6 dB of the floor are marked.
- Tests: SINAD, THD and THD+N at several levels, THD+N against level and frequency, dynamic range, noise, frequency response, filter, impulse and step, group delay, SMPTE and CCIF IMD and the IMD sweep, 32-tone multitone, J-Test, linearity, 15 kHz tone, crosstalk and channel match, alias tones, overload recovery, polarity, DC, gain, stability at the peak level, and a DSD128 and DSD256 rate table.
- Reports as HTML with inline SVG, Markdown, CSV and JSON; a comparison report with two or more devices side by side.
- Adapters: `reference`, `cli` (DSF or DFF in), `import`, `sox-dsd`, and presets for dsd2pcm and sacd_extract; pinned black-box reference tool containers (SoX-DSD, ffmpeg-free, sacd_extract) through `tools/reftool.sh`.
- Example reports in `examples/`.

**Known issues in 0.1.0 (history).** A separate internal review found that some report figures in 0.1.0 reflect the analysis rather than the device: the stopband, the class B multitone range, the ultrasonic noise peak, the noise headline, overload recovery, the J-Test sideband, multitone at 48 kHz-family rates, and the peak-level SINAD of class A devices. They are corrected in 0.1.1 (see Fixed above). For 0.1.0 results, the figures the review confirmed are THD, THD+N and SINAD, dynamic range, gain, linearity, frequency response, single-point IMD, crosstalk and the reference floor.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

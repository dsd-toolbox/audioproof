[audioproof](../README.md) › [Documentation](README.md) › Accuracy

# Accuracy

What audioproof measures, what each figure refers to, how exact it is, and what the figures cannot show. Read this page before you publish a figure or compare two converters.

## What is measured

| Class | Converter | How |
|---|---|---|
| A | DSD to PCM | the built-in reference modulator makes the DSD input; the PCM output is analysed |
| B | PCM to DSD | PCM signals go in; the built-in reference decoder turns the DSD output into PCM for the analysis |
| C | DSD to DSD | both of the above, plus a null against the reference conversion |
| D | PCM to PCM at another rate | tones, two channels, full scale and an impulse; see [rate converters](options.md#rate-converters) |
| E | PCM to PCM at the same rate | tones, an impulse and silence; see [PCM stages](options.md#pcm-stages) |

For class A, B and C the tests are: tone levels with THD, THD+N and SINAD at several levels, THD+N against frequency, frequency response, impulse and step response, noise in and above the audio band, dynamic range, intermodulation (SMPTE, CCIF and a sweep), a 32-tone multitone, a J-Test signal, a 15 kHz tone, polarity, crosstalk, alias tones (class A), image rejection, stability, overload recovery and the [stress test](options.md#the-stress-test) (class B and C), and a rate table for more DSD rates. All signals are made by the program; only the [null test](options.md#the-null-test) reads a file you give it.

Every test feeds and analyses one channel, except crosstalk, which uses a stereo pair, and runs with [`--channels 2`](options.md#two-channels). The analysis band is 20 Hz to 20 kHz unless a figure names another. Tones lie on a bin of the analysis, with a 7-term Blackman-Harris window of 262144 points at 352.8 kHz.

## What the figures refer to

**Levels.** 0 dBFS is a sine whose peak is full scale. 0 dB SACD is a sine at half of full modulation, which is -6.02 dBFS; the peak level of SACD is +3.1 dB SACD. A noise level in dBFS is referred to the root mean square of a full-scale sine, so a tone level and a noise level can be subtracted.

**Every figure refers to the level of the input.** Before anything else, a 1 kHz tone at 0 dB SACD goes through the converter. What it comes out louder or quieter is taken out of the whole output. Only then are noise, dynamic range, aliases, images and the multitone read. A converter that turns the level down turns its noise down as well; without this step it would look better although the music lost as much.

- The level is in every result as `metrics.level`: `measured_db` is what the converter does, `declared_db` what `gain_db` in the suite file says, `deviation_db` the difference. A declaration changes no figure.
- The word length still counts. The noise of a 24-bit output lies at a fixed distance below its full scale, and a converter that writes 12 dB lower brings it 12 dB closer to the music. The result records the format of the output as `metrics.output_format`.
- A converter whose level depends on the signal, such as a limiter that already works at 0 dB SACD, is referred to its level at that tone.
- A converter that mutes its output on silence reads as if it had no noise. When its output there is [exact silence](options.md#exact-silence) (`"-inf"`), `gate`, `compare` and `compare-devices` do not count that as a lower noise; a mute that leaves a little noise is not told from a quiet converter. The dynamic range does see it, because it is read beside a tone at -60 dB SACD.
- Stability is read from the bits the converter writes. One that turns the level down before its modulator never drives it to the peak level, so `metrics.level` must be read beside it.
- A converter more than 40 dB quieter than its input, or without a clear tone in its output, is not measured.

**Definitions that change a number:**

- **SINAD** is the 1 kHz tone over everything else from 20 Hz to 20 kHz, unweighted, at 0 dB SACD unless the name says otherwise. It is THD+N with the sign changed. Energy within 13.5 Hz of the tone is not counted.
- **THD** counts harmonics 2 to 9 below 20 kHz. A THD more than about 15 dB below THD+N is the noise in the bins of the harmonics, not a harmonic.
- **Dynamic range** is read beside a tone at -60 dB SACD and referred to 0 dB SACD. Against digital full scale the same converter reads 6.02 dB more.
- **IMD CCIF** (19 and 20 kHz) is referred to the power sum of the two tones; `imd_db_iec` is the IEC 60268-3 figure, 3.01 dB lower. **IMD SMPTE** (60 Hz and 7 kHz, 4:1) is the root of the sum of squares of the sidebands, relative to the 7 kHz tone.
- **A-weighting** is the IEC 61672-1 curve, 0 dB at 1 kHz.

A SINAD here is a figure of a file. It cannot be laid beside a reading from an analogue output.

## What holds the figures

- **Tests.** Every change is tested against recorded results of the whole quick profile for class A, B and C, and against [signals whose answer is a formula](known-answers.md). The full profile of class A and B is compared every night and for every release; that of class C is not.
- **Down to -200 dB.** The decoder and the analyser read a harmonic, noise and a 21 kHz line [from -170 to -200 dB](known-answers.md#from--170-to--200-db) at DSD64, DSD128 and DSD256 without a modulator: lines within 0.01 dB, noise within 0.1 dB. Through a modulator it depends on the rate and the stop band.
- **The decoder alone.** Its [floor with a one-bit stream](known-answers.md#the-floor-of-the-decoder-alone) at DSD64 to DSD1024 is known within 0.5 dB, from a repeated block of bits whose lines a Fourier transform gives exactly.
- **Other tools.** The current version is compared weekly with [SoX 14.4.2 and ffmpeg 8.1.4](tool-comparison.md) on the same files, with every difference shown.
- **The measurement proves itself.** `resampler` and `pcm-stage` measure a known fault first and refuse to go on when it is not read back. `modcheck --reference` reads back two planted faults.
- **Test signals.** [`audioproof stimuli`](options.md#the-published-test-signals) compares the test signals of the quick profile with a published list, made on Linux x86-64.

Every check was made by the authors. No outside analyser or reviewer has confirmed a figure.

<!-- docs-lint: ignore own-repo-link -- the page as it was at a release, which only the tag has -->
Results of the Python releases 0.1.0 to 0.1.4 need a correction of their tone levels; see the [README](../README.md#how-it-works). The derivations and validation tables of the Python version are kept at tag `v0.2.1` ([accuracy.md at 0.2.1](https://github.com/dsd-toolbox/audioproof/blob/v0.2.1/docs/accuracy.md)).

## The floor of the measurement

A class A or C device is fed by the built-in modulator, and a class B device is read by the built-in decoder. What the two leave together is the floor: a converter cannot read better than it. Every result carries it as `metrics.reference_floor`.

`quick`, `measure`, `run` and `modcheck` print the floors [beside every figure](options.md#the-floor-beside-every-figure). For a decoder at DSD64, [another modulator](options.md#the-modulator-that-feeds-a-decoder) puts the floor about 25 dB lower.

### The last bits of the design

The floor depends on the last bits of the modulator's coefficients. They are stored in the program, so every machine uses the same ones. To show how much they matter, every coefficient was changed 32 times for each rate, by up to two of the smallest steps that its number format allows. The range is in the program and in every result (`reference_floor.chain_range`):

| Figure (dB) | DSD64 | DSD128 | DSD256 |
|---|---:|---:|---:|
| SINAD | 144.6 to 147.1 | 171.4 to 175.9 | 173.6 to 178.1 |
| THD | -165.7 to -157.8 | -184.6 to -178.8 | -197.2 to -180.4 |
| Dynamic range, A-weighted | 148.6 to 151.7 | 172.5 to 177.1 | 171.8 to 178.4 |
| Noise, A-weighted (dBFS) | -162.5 to -159.3 | -185.0 to -183.6 | -184.3 to -183.6 |
| IMD SMPTE | -151.0 to -139.9 | -180.1 to -169.4 | -183.8 to -171.4 |
| IMD CCIF | -136.1 to -132.4 | -165.5 to -163.3 | -197.0 to -179.6 |
| Multitone distortion-free range | 150.8 to 154.7 | 181.9 to 184.7 | 186.1 to 192.8 |

- A figure within 6 dB of the less good end of the range counts as at the floor. Do not rank converters by such a figure: the tool cannot tell the converter from its own chain there.
- The rates above DSD256 have no measured range.
- The range is that of the usual modulator and the usual stop band of 160 dB.
- A modulator (class B) is read by the decoder alone, and the range does not apply to it. Its limits are the test file and, from DSD256 on, the [stop band of the decoder](options.md#the-stop-band-of-the-decoder): 160 dB let through noise from above the audio band, which reads as [-178 dB at DSD256](known-answers.md#the-floor-of-the-decoder-alone).

## The chance part of a single run

A modulator is chaotic: a change in the last bits of its input gives another bit stream with another noise pattern. A figure close to that noise moves with it, although nothing about the device changed.

- **A THD near -145 dB from one run has a chance part of more than 2 dB.** SINAD and dynamic range move by a few tenths. Measured on 2026-12-23 with dsd2pcm 0.2.0 at 88.2 and 176.4 kHz, fed 24 signals that differ by 1 part in 10^12 in level. Other converters and figures have their own spread.
- **Compare two builds on the same signal.** One run of the program feeds every device the same bits. Two versions of the program, or two processors, may not.
- Class B devices are fed PCM, so the built-in modulator adds no chance part to them.
- **The wide-band THD can jump.** `thd_wide_vs_frequency` counts a harmonic above the audio band only when it stands 10 dB above the noise beside it. To compare devices, use `thd_wide_vs_frequency_bound`, which counts every harmonic together with the noise in its place and does not jump.
- **Results of the Python version 0.1.2 can read slightly better, and the reason is not fully traced.** Measure the old build again with the new version; do not compare a new result with an old page.
  - For dsd2pcm 0.2.0, first filter, the stored DR(A) is 0.1 dB above the highest of the 24 values. Its THD and SINAD lie inside.
  - For the converter of sacdfs 0.9.0, measured on 2026-12-24 with 12 test signals in five settings, the stored SINAD is 0.06 to 0.17 dB above the median. Two of the five values lie inside the range of the 12, three are 0.02 to 0.04 dB above it. Both stored image levels lie inside, 0.6 and 2.4 dB below the median.

### The filter of a DSD decoder

Impulse response, ringing, filter corners and group delay of a class A device. A DSD stream is far too noisy to read a filter through, so the noise has to go first:

1. A DSD stream with a quiet tone is decoded.
2. In the same stream, single bits far apart are turned round, and it is decoded again.
3. One output is taken from the other. Everything is gone but the answer to those bits.

The bits lie at every possible distance from the output samples, so the response is read in steps of the DSD rate, whatever the output rate is. Every point is read at least four times. The scatter of these readings is the error of the figure, and it includes the word length and any dither.

| Output, against a filter with a known response | Lowest level that can be read, below the peak |
|---|---:|
| 24 bits | -116 dB |
| 24 bits with random dither | -111 dB |
| 16 bits with random dither | -63 dB |

The error the measurement states is within 5 % of the real one in these three cases. Ringing, corners and group delay of a known filter come out right from a 24-bit output ([tests](../crates/audioproof/tests/onebit.rs)).

**Compared with a second program** that somebody else wrote for the same idea, both at 88.2 kHz with 24 bits:

| Converter | Figure | Second program | audioproof |
|---|---|---:|---:|
| sacdfs 0.9.0 | ringing at -60, -80, -100 dB, in output samples | 26.2, 35.1, 42.1 | 26.16, 35.09, 42.13 |
| | corners at -0.1, -3, -60 dB, in Hz | 40843, 42648, 46494 | 40843, 42649, 46496 |
| ffmpeg 9.0.2 | ringing at -60, -80, -100 dB, in output samples | 12.9, 15.2, 16.3 | 12.97, 15.22, 16.34 |
| | corners at -0.1, -3, -60 dB, in Hz | 37242, 41355, 49611 | 37242, 41355, 49613 |

Group delay is given against the peak of the response, and the peak lies on the grid of the DSD rate. When the true middle is between two points, all values are off by the same amount, up to half a step: 0.18 microseconds at DSD64. Only the difference between two frequencies says something about the converter.

**Up to version 0.3.0** these figures were read through the noise. The ringing of that converter read 390 samples on average, with a standard deviation of 988 over 12 test signals.

A converter is refused, with the reason, when its output does not follow single bits or changes by itself from run to run.

## Intervals in a result

Two ways to deal with it:

- **[`gate`](options.md#the-gate)** allows each figure a fixed movement between two results, for example 0.6 dB for SINAD and 1.5 dB for THD. These are three standard deviations of a difference between two runs of the built-in chain, the worst case, because its figures are all noise.
- **[`--repeat 8`](options.md#repeatability-intervals)** measures the spread of your converter. Each run has another dither seed, tone phase, sub-sample offset and record start. The interval covers these four causes only: not another modulator, and not another machine.

## Filter figures that noise hides

From version 0.4.0, class A ringing, filter corners and group delay are read from [single bits turned round in the stream](#the-filter-of-a-dsd-decoder), without the ultrasonic noise. For class B and C, the impulse record still carries the ultrasonic noise of the DSD stream.

Whenever the output is too noisy to read down to -60 dB (for all classes), there are no figures and no plots for impulse, filter and group delay: `metrics.impulse`, `metrics.group_delay_us` and `metrics.filter_summary` hold `null` values beside `"measurable": false` with the reason. No numbers stand beside `"measurable": false` any more. The stopband figure of the alias tones does not depend on the impulse.

Up to version 0.3.0, class A used the noisy impulse too, and `results.json` kept numbers beside `"measurable": false`. At 88.2 kHz the ringing of one converter read 390 samples on average over 12 test signals, with a standard deviation of 988; without the noise it is 26. In a run on 2026-12-24 the built-in decoder at 352.8 kHz had this noise at -28 dB.

For a modulator (class B) these figures describe the built-in decoder. They are in the result as `metrics.reference_decoder_only`.

## Noise during a loud signal

The [stress test](options.md#the-stress-test) reads the noise while a signal plays at full scale, without a reference. Its signals repeat every 50 ms, so all their energy lies at multiples of 20 Hz. What the output has between these lines, 20 Hz to 20 kHz, does not come from the signal: it is noise. This has limits:

- **Limiting is not seen as noise.** A limiter that does the same in every repeat adds distortion that repeats too, and that falls on the lines. It shows in `level_change_db` only, the level on the lines against the input.
- **A modulator can fall into step with the signal.** Its noise then repeats as well and falls on the lines. A very low noise figure during a loud signal can mean that, and is no sign of quality.
- **What changes slowly looks like noise.** A gain that still moves puts energy beside the lines.
- **The noise at the lines is not read.** It is taken to be like the noise beside them.
- **Recovery is followed for one second,** from 20 ms after the end of the loud signal, because the filters ring there. A converter that needs longer reads "does not come back".
- **Recovery noise is read from 300 Hz to 20 kHz.** An oscillation below 300 Hz that does not produce a run of equal bits longer than 2 ms or shift the 1 kHz tone is attenuated by the filter and may not be seen.
- **Constant offset after the burst is checked over the last 0.4 s only,** and the recovery bandpass filter removes constant offsets. A temporary offset that settles before the last 0.4 s is not flagged as a constant offset.
- **The delay of the converter is measured at one PCM rate.** If it differs at another, the recovery time there is wrong by the difference.
- **Class C gets its loud signals from a simple modulator** that survives them. It repeats the same bits every 50 ms, so its own noise falls on the lines. The level is compared with what these bits hold.

## What is not claimed

1. **That one converter is better than another.** The reference chain is ours, and a device is measured with one modulator or one decoder; at DSD64 a class A device has a choice of [two loops](options.md#the-modulator-that-feeds-a-decoder). A decoder tuned to that modulator's spectrum, or one that reads differently on another modulator's noise, is not found by `quick` and `run`. [`matrix`](options.md#the-matrix) repeats four figures with others; the full set of tests has one of each.
2. **Audibility.** The figures are levels. Nothing here says that a difference is or is not heard. The scores of [`listener`](options.md#how-it-seems-to-a-listener) estimate how good clearly damaged sound seems; they say nothing about a good converter.
3. **AES17 conformance.** A figure from audioproof is not an AES17 figure. [AES17 and audioproof](aes17.md) goes through AES17-2020 clause by clause: what is the same, what differs and why, and what is missing.
4. **The same numbers on any machine.** A run is deterministic on one machine and one version. The PCM test signals must match the published list. The bits of the built-in modulator differ between x86-64 and aarch64: its Fourier transform rounds differently in the last digit there, and a modulator turns that into another bit stream. Compared on 2026-12-24 with `modcheck --reference` at DSD64 to DSD1024, 45 of 50 outputs differed and only silence was the same. All 155 rows of the verdict passed or failed alike; the largest difference was 1.6 dB, in the intermodulation at DSD64, a figure at the level of the noise.
5. **That a difference smaller than the repeatability is an improvement or a regression.**
6. **Anything about hardware, native DSD playback or music.** The signals are synthetic and the measurement is of files.
7. **Conclusions on idle tones, limit cycles, stability or filter type** for class A, B and C (except the [faults of the stress test](options.md#the-stress-test)). They are measured and listed, and not judged. Only `modcheck` judges, against its own limits.

Limits of the method:

- **One level and one tone.** The headline is 1 kHz at 0 dB SACD. A converter that distorts only at other tones or levels can read well there.
- **Ultrasonic content** is not part of SINAD. A decoder that passes all the shaped noise reads well in band.
- **The second channel.** One channel is measured unless you ask for [`--channels 2`](options.md#two-channels). Without it only the crosstalk test looks at both: order, gain, delay, polarity and length.
- **48 kHz family.** From version 0.4.0, class A has impulse, filter and group delay figures at the 48 kHz rates too. Only the multitone (and class C impulse, filter and group delay) still needs an output rate of 44.1, 88.2, 176.4 or 352.8 kHz; elsewhere those are in `not_run` with the reason.
- **Stopband.** The alias tones exist only for an output rate below 352.8 kHz. The figure is the worst image "or deeper": it contains the noise of the device.
- **Delay.** A time-domain test first finds the delay of the device from one impulse, in whole samples. A class A device that is more than about 30 ms late and cuts its output to the length of the input gets no impulse figures: the answer to the last bit is missing, and `not_run` says so.
- **Output format.** An integer output adds rounding noise whatever the decoder does (24-bit at 44.1 kHz allows 140.7 dB plain and 135.9 dB with TPDF dither). `metrics.output_format` records the word length, kind and rate. A FLAC output is converted to 32-bit float through ffmpeg before analysis: exact for 24-bit and below, lossy for 32-bit integer FLAC.
- **Known limits.** Non-coherent tones leave window sidelobes around -160 dB (48 kHz family outputs are off the coherent grid). Energy within 13.5 Hz of the tone is not counted. A THD more than about 15 dB below THD+N is noise in the harmonic bins. Stored 32-bit float tones read -162.5 dB THD+N (24-bit TPDF-dithered: -144.9 dB), which is why test files are 32-bit.
- **Null test passbands** are estimates from the spectra of the two outputs. A difference of less than 20 dB, or narrower than two twelfth-octave bands, is not seen. It looks only from 2 kHz up.

## Where the limits come from

The limits of the [modulator check](options.md#the-modulator-check) are choices, written down before the command had been run on any modulator. A limit that results show to be wrong is changed in the open.

- **20 Hz to 20 kHz:** a 24-bit source with dither carries -141.9 dBFS of noise in 20 kHz at 44.1 kHz. The limit of -140 dBFS asks the modulator to add no more than about that. Dynamic range (134 dB) and THD+N (-130 dB) follow from it.
- **To 50 and 100 kHz:** DSD64 keeps its shaped noise just above the audio band. A DSD512 stream that still has it there has gained nothing.
- **100 kHz to 1 MHz, -25 dBFS:** 10 dB above what the built-in modulator reads at DSD512 (-35.4 dBFS, measured again on 2026-12-24 on x86-64) and below its DSD256 figure (-21.8 dBFS). This is the least certain of the limits.
- **Idle tones:** one line may not stand above the whole noise allowed in its band.
- **Distortion and IMD:** 5 dB above the noise limit as it reads in each of these tests.
- **Response:** 0.1 dB and 50 microseconds are far outside what a linear-phase interpolator does. A minimum-phase design can exceed the group delay limit on purpose.
- **Channel match and the same bits twice:** a digital modulator has no reason to do otherwise.

`LIMITS` in `crates/audioproof/src/modcheck.rs` holds the values. `resampler` and `pcm-stage` judge nothing, because no published limit for their figures is used.

## Sources and credit

The set of measurements follows public practice. It copies no private test and no text of a standard.

| Source | What it gave |
|---|---|
| [Archimago, "Measurements: DSD to PCM conversion in foobar" (2015-04)](https://archimago.blogspot.com/2015/04/analysis-dsd-to-pcm-2015-foobar-sacd.html) | comparing DSD to PCM decoders: noise and THD, a 1 kHz tone, filter shape, ultrasonic content |
| [Archimago, "DSD with SoX" (2021-10)](https://archimago.blogspot.com/2021/10/measurements-look-at-dsd-and-using-sox.html) | SoX as a reference in both directions; checking filter and gain through a 32-bit float chain |
| [Archimago, DAC DSD and PDM notes (2022-06)](https://archimago.blogspot.com/2022/06/notes-on-dac-dsd-1-bit-pdm-measurements.html) | noise shaping, ultrasonic noise, level headroom, DSD64 against DSD128 |
| [Audio Science Review](https://www.audiosciencereview.com/) | the SINAD figure, the 32-tone multitone, filter and impulse plots, THD+N against level, the J-Test |
| [Stereophile (John Atkinson)](https://www.stereophile.com/content/measurements-maps-precision) | impulse and step response, spectra, the J-Test, linearity error, the 15 kHz tone |
| [RMAA](http://audio.rightmark.org/) | noise level dB(A), dynamic range, THD, IMD (SMPTE), crosstalk, frequency response |
| AES17 | the 20 kHz band and the dBFS reference |
| [ViSQOL](https://github.com/google/visqol) by Google and Andrew Hines (Apache-2.0) | the ViSQOL score of `listener`: its audio mode, translated to Rust, and its trained model |
| [Solovyev and others, "MVSep Quality Checker", TISMIR 2026](https://doi.org/10.5334/tismir.366) (CC BY 4.0) | the formula of Bleedless and Fullness in `listener`; the code is our own |
| [Bereuter and others, listening test for separated voices, 2025](https://doi.org/10.5281/zenodo.15911723) (CC BY-NC-SA 4.0 in the archive) | the ratings behind [the agreement with listeners](known-answers.md#agreement-with-listeners); not part of audioproof |
| [dsd2pcm quality tools](https://github.com/dsd-toolbox/dsd2pcm-rs) (MIT OR Apache-2.0) | the Legendre-zero modulator design that the reference modulator extends, and the SoX-DSD filter for each DSD rate |

audioproof can run these programs beside a device. They are separate programs, not part of audioproof and not distributed with it:

| Program | Authors | Licence |
|---|---|---|
| [SoX-DSD](https://github.com/mansr/sox) | Måns Rullgård's DSD work on SoX by Chris Bagwell, Lance Norskog and the SoX contributors | GPL-2.0-or-later |
| ffmpeg | the FFmpeg developers | LGPL-2.1-or-later |
| [dsd2pcm](https://github.com/dsd-toolbox/dsd2pcm-rs) | the dsd2pcm-rs authors | MIT OR Apache-2.0 |
| [Seabass](https://github.com/kwatcharasupat/2f-model), the 2f model of the International Audio Laboratories Erlangen | Karn Watcharasupat | Apache-2.0 |

The usual SoX has no DSD and does not count as SoX-DSD.

## See also

- [Known answers](known-answers.md)
- [Comparison with SoX and ffmpeg](tool-comparison.md)
- [AES17 and audioproof](aes17.md)
- [Command line options](options.md)
- [Changelog](../CHANGELOG.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

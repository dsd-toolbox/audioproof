[audioproof](../README.md) › [Documentation](README.md) › Accuracy

# Accuracy

What audioproof measures, what each figure refers to, how exact it is, and what the figures cannot show. Read this page before you publish a figure or compare two converters.

## What is measured

| Class | Converter | How |
|---|---|---|
| A | DSD to PCM | the built-in reference modulator makes the DSD input; the PCM output is analysed |
| B | PCM to DSD | PCM signals go in; the built-in reference decoder turns the DSD output into PCM for the analysis |
| C | DSD to DSD | both of the above, plus a null against the reference conversion |
| D | PCM to PCM at another rate | tones and an impulse; see [rate converters](options.md#rate-converters) |
| E | PCM to PCM at the same rate | tones, an impulse and silence; see [PCM stages](options.md#pcm-stages) |

For class A, B and C the tests are: tone levels with THD, THD+N and SINAD at several levels, THD+N against frequency, frequency response, impulse and step response, noise in and above the audio band, dynamic range, intermodulation (SMPTE, CCIF and a sweep), a 32-tone multitone, a J-Test signal, a 15 kHz tone, polarity, crosstalk, alias tones (class A), image rejection, stability and overload recovery (class B), and a rate table for more DSD rates. All signals are made by the program; only the [null test](options.md#the-null-test) reads a file you give it.

Every test feeds and analyses one channel, except crosstalk, which uses a stereo pair. The analysis band is 20 Hz to 20 kHz unless a figure names another. Tones lie on a bin of the analysis, with a 7-term Blackman-Harris window of 262144 points at 352.8 kHz.

## What the figures refer to

**Levels.** 0 dBFS is a sine whose peak is full scale. 0 dB SACD is a sine at half of full modulation, which is -6.02 dBFS; the peak level of SACD is +3.1 dB SACD. A noise level in dBFS is referred to the root mean square of a full-scale sine, so a tone level and a noise level can be subtracted.

**Every figure refers to the level of the input.** Before anything else, a 1 kHz tone at 0 dB SACD goes through the converter. What it comes out louder or quieter is taken out of the whole output. Only then are noise, dynamic range, aliases, images and the multitone read. A converter that turns the level down turns its noise down as well; without this step it would look better although the music lost as much.

- The level is in every result as `metrics.level`: `measured_db` is what the converter does, `declared_db` what `gain_db` in the suite file says, `deviation_db` the difference. A declaration changes no figure.
- The word length still counts. The noise of a 24-bit output lies at a fixed distance below its full scale, and a converter that writes 12 dB lower brings it 12 dB closer to the music. The result records the format of the output as `metrics.output_format`.
- A converter whose level depends on the signal, such as a limiter that already works at 0 dB SACD, is referred to its level at that tone.
- A converter that mutes its output on silence reads as if it had no noise. The dynamic range does see it, because it is read beside a tone at -60 dB SACD.
- A converter more than 40 dB quieter than its input, or without a clear tone in its output, is not measured.

**Definitions that change a number:**

- **SINAD** is the 1 kHz tone over everything else from 20 Hz to 20 kHz, unweighted, at 0 dB SACD unless the name says otherwise. It is THD+N with the sign changed. Energy within 13.5 Hz of the tone is not counted.
- **THD** counts harmonics 2 to 9 below 20 kHz. A THD more than about 15 dB below THD+N is the noise in the bins of the harmonics, not a harmonic.
- **Dynamic range** is read beside a tone at -60 dB SACD and referred to 0 dB SACD. Against digital full scale the same converter reads 6.02 dB more.
- **IMD CCIF** (19 and 20 kHz) is referred to the power sum of the two tones; `imd_db_iec` is the IEC 60268-3 figure, 3.01 dB lower. **IMD SMPTE** (60 Hz and 7 kHz, 4:1) is the root of the sum of squares of the sidebands, relative to the 7 kHz tone.
- **A-weighting** is the IEC 61672-1 curve, 0 dB at 1 kHz.

A SINAD here is a figure of a file. It cannot be laid beside a reading from an analogue output.

## What holds the figures

- **Tests.** Every change is tested against recorded results of the whole quick profile for class A, B and C, and against signals whose answer is a formula. The full profile of class A and B is compared every night and for every release; that of class C is not.
- **The measurement proves itself.** `resampler` and `pcm-stage` measure a known fault first and refuse to go on when it is not read back. `modcheck --reference` reads back two planted faults.
- **Test signals.** [`audioproof stimuli`](options.md#the-published-test-signals) compares the test signals of the quick profile with a published list, made on Linux x86-64.

Every check was made by the authors. No outside analyser or reviewer has confirmed a figure.

Results of the Python releases 0.1.0 to 0.1.4 need a correction of their tone levels; see the [README](../README.md#how-it-works).

## The floor of the measurement

A class A or C device is fed by the built-in modulator, and a class B device is read by the built-in decoder. What the two leave together is the floor: a converter cannot read better than it. Every result carries it as `metrics.reference_floor`.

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
- A modulator (class B) is read by the decoder alone, whose own figures are below -280 dB. The range does not apply to it.

## The chance part of a single run

A modulator is chaotic: a change in the last bits of its input gives another bit stream with another noise pattern. A figure close to that noise moves with it, although nothing about the device changed.

- **A THD near -145 dB from one run has a chance part of more than 2 dB.** SINAD and dynamic range move by a few tenths. Measured on 2026-12-23 with dsd2pcm 0.2.0 at 88.2 and 176.4 kHz, fed 24 signals that differ by 1 part in 10^12 in level. Other converters and figures have their own spread.
- **Compare two builds on the same signal.** One run of the program feeds every device the same bits. Two versions of the program, or two processors, may not.
- Class B devices are fed PCM, so the built-in modulator adds no chance part to them.
- **The wide-band THD can jump.** To compare devices, use `thd_wide_vs_frequency_bound`, which does not.
- **Results of the Python version 0.1.2 can read slightly better** (0.1 dB in the dynamic range of dsd2pcm 0.2.0), and the reason is not fully traced. Measure the old build again with the new version.

Two ways to deal with it:

- **[`gate`](options.md#the-gate)** allows each figure a fixed movement between two results, for example 0.6 dB for SINAD and 1.5 dB for THD. These are three standard deviations of a difference between two runs of the built-in chain, the worst case, because its figures are all noise.
- **[`--repeat 8`](options.md#repeatability-intervals)** measures the spread of your converter. Each run has another dither seed, tone phase, sub-sample offset and record start. The interval covers these four causes only: not another modulator, and not another machine.

## Filter figures that noise hides

The filter type, ringing, cut-off and group delay of a DSD to PCM converter are read from one impulse. A PCM output at 88.2 kHz or more also carries the ultrasonic noise of the DSD stream. When that noise is above -60 dB of the impulse, the result says `"measurable": false` under `metrics.impulse` and `metrics.group_delay_us`, with the reason. The numbers beside that mark, the corners in `metrics.filter_summary` and the plots of impulse, filter and group delay are then noise of the test signal, not the device. **Do not quote or compare them.** At 88.2 kHz the ringing of one converter read 390 samples on average over 12 test signals, with a standard deviation of 988; without the noise it is 26.

In a run on 2026-12-24 the built-in decoder at 352.8 kHz had this noise at -28 dB, and its filter figures were marked this way. The stopband figure of the alias tones does not depend on the impulse.

For a modulator these figures describe the built-in decoder. They are in the result as `metrics.reference_decoder_only`.

## What is not claimed

1. **That one converter is better than another.** The reference chain is ours, and a device is measured with one modulator or one decoder. [`matrix`](options.md#the-matrix) repeats four figures with others; the full set of tests has one of each.
2. **Audibility.** The figures are levels. Nothing here says that a difference is or is not heard.
3. **AES17 conformance.** Only the 20 kHz band edge and the dBFS reference follow AES17-2020. The tone is 1 kHz and not 997 Hz, the weighting is A and not CCIR-RMS, the THD+N notch is narrower, the dynamic range is read at -60 dB SACD (-66 dBFS), and THD+N at 0 dB SACD.
4. **The same numbers on any machine.** A run is deterministic on one machine and one version. The PCM test signals must match the published list. The bits of the built-in modulator differ between x86-64 and aarch64: its Fourier transform rounds differently in the last digit there, and a modulator turns that into another bit stream. Compared on 2026-12-24 with `modcheck --reference` at DSD64 to DSD1024, 45 of 50 outputs differed and only silence was the same. All 155 rows of the verdict passed or failed alike; the largest difference was 1.6 dB, in the intermodulation at DSD64, a figure at the level of the noise.
5. **That a difference smaller than the repeatability is an improvement or a regression.**
6. **Anything about hardware, native DSD playback or music.** The signals are synthetic and the measurement is of files.
7. **Conclusions on idle tones, limit cycles, stability or filter type** for class A, B and C. They are measured and listed, and not judged. Only `modcheck` judges, against its own limits.

Limits of the method:

- **One level and one tone.** The headline is 1 kHz at 0 dB SACD. A converter that distorts only at other tones or levels can read well there.
- **Ultrasonic content** is not part of SINAD. A decoder that passes all the shaped noise reads well in band.
- **48 kHz family.** The impulse, filter, group delay and multitone figures of a class A device need an output rate of 44.1, 88.2, 176.4 or 352.8 kHz. At other rates they are in `not_run` with the reason.
- **Stopband.** The alias tones exist only for an output rate below 352.8 kHz. The figure is the worst image "or deeper": it contains the noise of the device.
- **Delay.** A time-domain test first finds the delay of the device from one impulse, in whole samples.
- **Null test passbands** are estimates from the spectra of the two outputs. A difference of less than 20 dB, or narrower than two twelfth-octave bands, is not seen.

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
| [dsd2pcm quality tools](https://github.com/dsd-toolbox/dsd2pcm-rs) (MIT OR Apache-2.0) | the Legendre-zero modulator design that the reference modulator extends, and the SoX-DSD filter for each DSD rate |

audioproof can run these programs beside a device. They are separate programs, not part of audioproof and not distributed with it:

| Program | Authors | Licence |
|---|---|---|
| [SoX-DSD](https://github.com/mansr/sox) | Måns Rullgård's DSD work on SoX by Chris Bagwell, Lance Norskog and the SoX contributors | GPL-2.0-or-later |
| ffmpeg | the FFmpeg developers | LGPL-2.1-or-later |
| [dsd2pcm](https://github.com/dsd-toolbox/dsd2pcm-rs) | the dsd2pcm-rs authors | MIT OR Apache-2.0 |

The usual SoX has no DSD and does not count as SoX-DSD.

## See also

- [Command line options](options.md)
- [User guide](user-guide.md)
- [Changelog](../CHANGELOG.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

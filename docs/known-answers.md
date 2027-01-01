[audioproof](../README.md) › [Documentation](README.md) › Known answers

# Known answers

For each figure of the report: the signal with a known answer that it is tested with, and how far the reading may be from that answer. Every change to audioproof runs these tests.

The test signals and the answers of the first table are calculated in [the test file](../crates/audioproof/tests/known_answers.rs), with plain arithmetic. It takes no signal, level or random number from audioproof, only the analyser that is tested. The noise against the level is the exception: its test is beside [its code](../crates/audioproof/src/noise_table.rs) and uses the signals of the program. The signals and the tests are by the authors of audioproof: this is not a check by somebody else.

## Class A, B and C

"Exact" means within 0.0001 dB.

| Figure | Signal with a known answer | Allowed error |
|---|---|---|
| Tone level, THD, THD+N, SINAD, noise beside a tone, largest harmonic | a tone with three harmonics and one other line, at -60, -100 and -140 dB; loud lines at 5 Hz and 20.05 kHz that must not count | exact |
| THD+N of noise | white noise of known power under a tone | 0.25 dB, the chance part of one record |
| THD+N, A-weighted | the same tone and lines, with the weighting calculated from the pole frequencies of IEC 61672-1 | 0.01 dB |
| A-weighting | the table of IEC 61672-1, 10 Hz to 20 kHz | 0.06 dB; the table is rounded to 0.1 dB |
| Wide-band THD and its bound | an 11 kHz tone with harmonics at 22 and 33 kHz | exact |
| Dynamic range | a tone at -60 dB SACD, and one 3 dB lower, beside lines of known power | exact; A-weighted 0.01 dB |
| Noise in bands, A-weighted noise | white noise of known power | 0.05 dB |
| Noise against the level of a tone (`modcheck --noise-modulation`) | white noise from -130 to -120 dBFS, another level beside each tone, through the built-in modulator at DSD128 | 0.1 dB at each level; the change 0.15 dB |
| Noise density at 1 and 20 kHz | the same | 0.4 and 0.2 dB, the chance part |
| Ultrasonic band levels | lines at 30 and 57 kHz | exact |
| Ultrasonic peak | the line at 57 kHz | the right third octave, 0.01 dB |
| IMD SMPTE and CCIF, in each convention | y = x + bx² + cx³, whose products are a formula | exact |
| Multitone level, residual and range | eight tones and two lines between them | exact |
| J-Test | sidebands at -110 and -120 dB; and none | both found, 0.001 dB; none found |
| Linearity | a staircase to -120 dBFS with one step 0.5 dB low | exact |
| Crosstalk | a tone at -93 dB in the other channel | exact |
| Gain and phase between the channels | -0.3 dB and 2.5 degrees | 0.000001 dB and degrees |
| Offset, gain error, polarity | 0.001 of full scale; -0.25 dB; a pulse and its inverse | exact |
| Ringing, filter type | echoes at known places | exact count |
| Ripple, level at a frequency | two equal echoes, whose response is a cosine | exact |
| Corners at -0.1, -1 and -3 dB | a one-pole low-pass | the next line of the spectrum: up to 2.7 Hz too high |
| Group delay | one echo | 0.000001 microseconds |
| Step: overshoot | a second-order system | 0.01 percent points |
| Step: settling | a first-order system | two samples |
| Strongest unwanted tone, in the audio band and above | lines at 3.7 and 31 kHz | exact |
| Overload recovery | a decoder with a disturbance of 30 ms after the burst | read up to 11 ms too long: steps of 5 ms, and a filter that reaches 5.8 ms |

Other test files have the known answers for these:

| Figure | Test file |
|---|---|
| Alias images of a decoder, null of a rate converter, null test | [`step2.rs`](../crates/audioproof/tests/step2.rs) |
| Ringing, corners and group delay of a DSD decoder, read from single bits | [`onebit.rs`](../crates/audioproof/tests/onebit.rs) |
| Noise of a DSD file in 20 to 50 kHz (`file`), beside a tone and in silence, DSD128 to DSD512 | [`fileanalysis.rs`](../crates/audioproof/tests/fileanalysis.rs) |
| Density of ultrasonic noise at a frequency | [`analyse.rs`](../crates/audioproof/tests/analyse.rs) |
| Faults between two channels | [`stereo.rs`](../crates/audioproof/tests/stereo.rs) |
| Stress test: noise, level, time to come back | [`stress.rs`](../crates/audioproof/tests/stress.rs) |
| Rate converters (class D): response, images, aliases, delay | [`resampler.rs`](../crates/audioproof/tests/resampler.rs) |
| Rate converters, two channels: swapped, mixed and copied channels, one a sample late (within 0.01 microseconds), 1 % of one channel in the other (-40 dB, within 0.05 dB at every tone) | the same |
| Rate converters at full scale: an output that goes above it, clips, wraps round or keeps headroom; a true peak of +2.98 dBFS (within 0.02 dB); THD+N of a clipped sine, which is a formula (within 0.02 dB) | the same |
| PCM stages (class E) | [`pcm_stage.rs`](../crates/audioproof/tests/pcm_stage.rs) |

## From -170 to -200 dB

A tone at 0 dB SACD with one small fault: a third harmonic, white noise in the audio band, or a line at 21 kHz, each at -170, -180, -190 and -200 dB. The tests are in [`known_deep.rs`](../crates/audioproof/tests/known_deep.rs).

First as samples of many bits, without a modulator, so that only the decoder and the analyser are tested: all of them are read, at DSD64, DSD128 and DSD256, lines within 0.01 dB and noise within 0.1 dB. Without a fault the reading is below -300 dB.

Then through the reference modulator, so that the decoder gets one bit. The lowest level that is read within 0.5 dB:

| | DSD64 | DSD128 | DSD256 | DSD512 | DSD1024 |
|---|---:|---:|---:|---:|---:|
| Third harmonic, stop band 160 dB | -140 | -170 | -180 | -180 | -170 |
| Third harmonic, 220 dB | -140 | -170 | **-200** | -180 | -170 |
| Line at 21 kHz, 160 dB | -140 | -160 | -190 | -190 | -190 |
| Line at 21 kHz, 220 dB | -140 | -160 | **-200** | **-200** | **-200** |
| THD+N of noise, 160 dB | -130 | -160 | -160 | -170 | -170 |
| THD+N of noise, 220 dB | -130 | -160 | **-180** | **-180** | **-180** |

With [the modulator that looks ahead](options.md#the-modulator-that-feeds-a-decoder), at DSD64: the third harmonic down to -170 dB, the line at 21 kHz to -150 dB and the THD+N of noise to -160 dB, with either stop band. Its own THD+N is -171.4 dB with 160 dB and -171.7 dB with 220 dB.

Tested in steps of 10 dB from -130 to -210 dB, on one x86-64 machine. Each entry is the worst of four runs of the modulator, whose inputs differ in the last digits. At the lowest levels single runs differ by up to 0.2 dB (standard deviation), and up to one run in 30 is more than 0.5 dB off. Every change to audioproof runs the 220 dB depths of DSD128, DSD256 and DSD512 again, and those of the modulator that looks ahead: the median of nine runs has to be within 0.5 dB, and every run within 1 dB.

So the calculation is good to -200 dB, and a one-bit stream is read that far down only for single lines. Up to DSD128 the reference modulator is the limit. From DSD256 on it is **the decoder**: its usual stop band is 160 dB, and the strong noise that every one-bit stream has above the audio band comes through at that level. [`--stop-band 220`](options.md#the-stop-band-of-the-decoder) takes that limit away. THD+N at 0 dB SACD of the reference modulator, the same bits, median of the four runs:

| Stop band | DSD64 | DSD128 | DSD256 | DSD512 | DSD1024 |
|---|---:|---:|---:|---:|---:|
| 160 dB, the usual one | -146.8 | -175.8 | -177.9 | -186.5 | -181.6 |
| 220 dB | -146.8 | -177.7 | -194.6 | -197.3 | -196.4 |

What is left with 220 dB is the reference modulator. At DSD512 and DSD1024 its own third harmonic is what a harmonic below -180 or -170 dB is lost in. A better modulator at DSD256 or above does not show it with 160 dB: its figure is near the first row and is [marked](options.md#the-floor-beside-every-figure).

### The floor of the decoder alone

What the decoder itself adds to a one-bit stream, without the noise and the distortion of the modulator. A block of 0.19 s of the reference modulator's bits, a 1 kHz tone at 0 dB SACD, is repeated without end. Such a stream has single lines only, and a Fourier transform of the bits gives each of them exactly. The table has the sum of all differences between them and what the decoder writes, from 20 Hz to 20 kHz without 55 Hz on each side of the tone, in dB re the tone:

| Stop band | DSD64 | DSD128 | DSD256 | DSD512 | DSD1024 |
|---|---:|---:|---:|---:|---:|
| 160 dB, the usual one | -185.5 | -180.4 | -178.1 | -186.9 | -182.0 |
| 220 dB | -247.9 | -238.5 | -235.8 | -242.4 | -244.6 |

Median of four runs of the modulator, which differ by at most 0.2 dB. The tests are in [`decoder_alone.rs`](../crates/audioproof/tests/decoder_alone.rs) and allow 0.5 dB in the first row; in the second they ask for less than -230 dB.

- The two tables fit: the reading with 220 dB and the floor of the decoder with 160 dB, added as powers, give the reading with 160 dB within 0.3 dB at every rate.
- At DSD64 the decoder is 39 dB below the reference modulator and changes nothing. At DSD128 it is 3 dB below it and costs 2 dB. From DSD256 on it is above it.
- With 220 dB the decoder is at least 39 dB below the reference modulator at every rate, so what is read there is the modulator.
- The noise above the audio band makes this floor, so it belongs to the modulator's bits too: a modulator with more noise there reads a higher one.
- One DSD1024 stream, brought down to DSD64, DSD128 and DSD256 with many bits, has little of that noise. The usual decoder then adds -216.9, -213.4 and -192.4 dB: its calculation is not what limits it.

## Whole sweeps, images and stability

The tests in [`known_sweeps.rs`](../crates/audioproof/tests/known_sweeps.rs) measure class B converters with a fault that is a formula. The built-in modulator writes their DSD. So each row of a sweep has its own answer.

| Figure | Converter with a known answer | Allowed error |
|---|---|---|
| THD+N against frequency, 20 Hz to 5 kHz; wide-band THD, 5 to 20 kHz | a second harmonic that grows by 12 dB for each octave | 0.05 dB |
| THD+N and THD against level, 0 dB SACD, the peak level and -30 dB | the same: 1 dB less for each dB | 0.05 dB |
| IMD of two close tones, 10 to 19.5 kHz | the same | 0.05 dB |
| IMD SMPTE against level | y = x + bx² | 0.05 dB; 0.3 dB at -40 dB |
| Rate table: level, THD+N, THD, SINAD | another gain and another distortion at DSD128 than at DSD64 | 0.05 dB; level 0.001 dB |
| Image rejection | images of -40 and -70 dB for every tone | 0.1 dB |
| Stability: THD+N at the start and the end, drift | distortion that grows by 20 dB during the tone | 0.05 dB |
| Stability: bit density, modulation, longest run | bits that can be counted by hand | exact |

## Loudness and peaks of a file

The `dr` command. The signals are those of [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf) and [EBU Tech 3342](https://tech.ebu.ch/docs/tech/tech3342.pdf), calculated from their description at 44.1, 48 and 96 kHz. The tests are in [`loudness.rs`](../crates/audioproof/tests/loudness.rs). [ffmpeg reads the same signals](tool-comparison.md#loudness-and-true-peak).

| Figure | Signal with a known answer | Tolerance of the document | Allowed here |
|---|---|---|---|
| Integrated loudness | Tech 3341, cases 1 to 5 | 0.1 LU | 0.05 LU |
| Loudness range | Tech 3342, cases 1 to 4 | 1 LU | 0.03 LU |
| True peak | Tech 3341, cases 15 to 19 | +0.2 and -0.4 dB | 0.03 dB |
| K-weighting filter at 48 kHz | the table of [ITU-R BS.1770-5](https://www.itu.int/rec/R-REC-BS.1770) | - | 1e-12 |
| K-weighting filter at 32 to 192 kHz | the response of that table, 20 Hz to 20 kHz | "the same" | 0.05 dB |
| Loudness of one channel | a full-scale 997 Hz sine: -3.01 LUFS | - | 0.01 LU |
| DR, sample peak, crest factor | sines at two levels and two single peaks | - | 0.005 dB, the rounding |
| Clipped runs | runs of 2, 3 and 50 samples, one across two pieces, one at the end | - | exact |

## How a sound seems to a listener

The `listener` command. The authors of both models publish scores for sound files of their own. [`listener-scores.sh`](../scripts/listener-scores.sh) fetches the files and compares; the lab runs it when the code of the scores changes, and every week.

| Score | Files with a published score | Allowed here |
|---|---|---|
| ViSQOL | the 12 cases of music in [`conformance.h`](https://github.com/google/visqol/blob/a1598b143e73441b19d7ca054f55cd8f920565bf/src/include/conformance.h), 1.39 to 4.73 | 0.001 |
| ViSQOL, the model alone | the case in Google's own test: 4.30533 | 0.00001 |
| 2f model, through Seabass | 4 of the 182 cases of [SASSEC at AudioLabs](https://www.audiolabs-erlangen.de/resources/2019-WASPAA-SEBASS), 30 to 100 | 0.5; Seabass allows itself 0.75 |

Without these files, the tests check for ViSQOL that a sound against itself gets the best score, that level and delay do not count, and that more noise and a lower low-pass never give a better score. They are in [`tests.rs`](../crates/audioproof-visqol/src/tests.rs) and [`listener.rs`](../crates/audioproof/tests/listener.rs).

For Bleedless and Fullness, three sounds that the test makes have to get [the scores of the authors' own program](https://github.com/ZFTurbo/Music-Source-Separation-Training/blob/main/utils/metrics.py), within 0.001. A sound against itself gets 100 and 100, more noise never gives a better Bleedless, and a lower level never a better Fullness. The tests are in [`split.rs`](../crates/audioproof/src/split.rs).

### Agreement with listeners

How well the scores order separated voices as people do. In [a listening test by Bereuter and others](https://doi.org/10.5281/zenodo.15911723), people rated 250 passages of 5 s: 50 songs, each through five separators. The table has Spearman's rank correlation of each score with the mean rating, where 1 is the same order and 0 is none. In brackets is the 95 % interval, from draws of whole songs. Measured on 2027-01-01.

| Score | All 250 | 150 from separators that filter | 100 from separators that make the voice anew |
|---|---|---|---|
| 2f model | 0.73 (0.63 to 0.81) | 0.69 (0.57 to 0.78) | 0.75 (0.60 to 0.85) |
| ViSQOL | 0.65 (0.54 to 0.75) | 0.64 (0.51 to 0.76) | 0.66 (0.50 to 0.78) |
| Bleedless | 0.48 (0.37 to 0.57) | 0.61 (0.52 to 0.71) | 0.45 (0.26 to 0.60) |
| Fullness | 0.43 (0.27 to 0.57) | 0.42 (0.26 to 0.55) | 0.42 (0.18 to 0.62) |

So the 2f model is the one to rank separated voices with, and Bleedless and Fullness are not: they say what kind of fault a voice has. People were asked for one rating of the whole sound, and not for what was added or missing. The intervals of the 2f model and ViSQOL overlap.

[`listener-agreement.sh`](../scripts/listener-agreement.sh) repeats it in about ten minutes. It fetches the passages, which are for non-commercial use (CC BY-NC-SA 4.0 in the archive); none of them is in this repository.

## Faults of a voice

The `voice` command. The test makes a voice of four notes with an "s" in each, puts one fault in, and asks for that finding and its place. The tests are in [`voice.rs`](../crates/audioproof/tests/voice.rs).

| What is put in | What has to be found | Place within |
|---|---|---|
| nothing, alone and beside its own song | nothing | |
| a cut in a note at the start and the end, bare, with a fade of 10 ms, and with silence around it | `cut_start` and `cut_end` | 0.01 s |
| a cut in the gaps between the notes | nothing | |
| the first 0.18 s of the next note after the last one | `left_over` | 0.02 s |
| the "s" sounds 6, 10 and 16 dB louder, all or one of them | `sharp` for each | 0.02 s; 0.04 s for the one |
| hiss in place of the last 0.3 s of a note | `sharper` | 0.02 s |
| one note 20, 25 and 30 dB down; the whole voice 30 dB down over a silent bed | `quiet` | 0.2 s |
| the bed 30 and 36 dB up during one note | `under_bed` | 0.25 s |
| the bed 26 dB down, and silent, during one note | a break, and no finding | 0.25 s |

A weaker form of each fault, such as an "s" 2 dB louder or a note 6 dB down, gives no finding, and more of a fault never gives less.

## Tools for AES17 measurements

The filters and signals behind [THD+N, dynamic range and idle noise through filters](options.md#thdn-dynamic-range-and-idle-noise-through-filters). The tests are in [`aes17.rs`](../crates/audioproof/tests/aes17.rs).

| Tool | Signal with a known answer | Allowed error |
|---|---|---|
| Low-pass, 20 kHz | sines from 20 Hz to half the rate, 44.1 to 384 kHz | 0.1 dB up to 20 kHz; 60 dB down or more from 24 kHz |
| Notch | sines at the tone, at the two frequencies 3 dB down, and far from it | tone 140 dB down or more; 0.01 dB |
| CCIR-RMS weighting | sines at the 21 frequencies of the table in ITU-R BS.468-4 | the tolerance of that table, and 0.06 dB, as the table is rounded to 0.1 dB |
| Dithered sine and silence | power, mean and largest sample of the triangular dither with rounding, a quarter of a squared step | 0.05 dB |

### The figures made with them

The tests are in [`filtered.rs`](../crates/audioproof/tests/filtered.rs). The converters are measured as `resampler` and `pcm-stage` do it. SoX and ffmpeg [read the same kind of files](tool-comparison.md).

| Figure | Signal or converter with a known answer | Allowed error |
|---|---|---|
| THD+N of a record | a tone at 20, 997 and 5120 Hz with two harmonics and an offset, 44.1 to 384 kHz | 0.002 dB |
| THD+N against level and frequency | y = x + 0.001 x² + 0.002 x³: a stage at 48 and 96 kHz that is 0.1 s late, and a rate converter from 44.1 to 96 kHz; 20 Hz to 5120 Hz, -40 to 0 dBFS | 0.01 dB |
| Noise of a record | white noise, alone and beside a tone, 44.1 to 192 kHz | 0.06 dB; weighted 0.1 dB |
| Dynamic range, idle noise | a stage that dithers to 16 bits | 0.06 dB; weighted 0.12 dB |
| THD+N down to -60 dBFS | the same stage | 0.2 dB: only 0.5 s of noise is read |
| Full scale that does not come through | a stage that clips at half of full scale | 0.02 dB |
| Maximum level | the same stage: THD+N by the Fourier series of a clipped sine reaches -40 dB between -5.8 and -5.7 dBFS; and a limiter without distortion, 0.3 dB short at -5.72 dBFS | the step of 0.1 dB; output 0.001 dB |
| THD+N against output level | the stage that clips | 0.02 dB |
| Products of two tones in a record | each product at a known level, with tones beside them that do not count, 44.1 to 192 kHz | 0.001 dB |
| Difference-frequency and modulation distortion | y = x + 0.001 x² + 0.002 x³, the stage and the rate converter above | 0.01 dB |
| Crosstalk of a stage | 0.01 % of the left channel in the right one, both 0.3 s late | 0.05 dB |

## What the allowed error covers

It is the error of the calculation from samples to figure, for these signals. It is not the uncertainty of a measured converter. That has more parts:

- **Chance.** Noise and the modulator differ from run to run. [`--repeat 8`](options.md#repeatability-intervals) measures this for your converter; the [floor table](accuracy.md#the-floor-of-the-measurement) shows the range of the built-in chain.
- **The floor of the chain.** Near the [reference floor](accuracy.md#the-floor-of-the-measurement) a figure describes audioproof and not the converter.
- **Tones off the grid.** The signals above have a whole number of periods in the record. At output rates of the 48 kHz family the tones do not, and the window then leaves a floor of about [-160 dB](accuracy.md#what-is-not-claimed).
- **The definition.** Another analyser may count other things: see [AES17 and audioproof](aes17.md).

## Without a test of this kind

- **The other sweep points.** THD+N of the tones of 10 kHz and more has no harmonic in the audio band to read. Rows further down than -30 dB (THD+N) and -40 dB (IMD) show the noise of the chain.
- **The verdict on stability**: tested with made-up readings.
- **Loudness of recordings.** Cases 7 and 8 of Tech 3341 and 5 and 6 of Tech 3342 are recordings, and are not tested. Case 6 of Tech 3341 has five channels; `dr` takes one or two.
- **Loudness below 32 kHz.** By calculation the K-weighting filter is up to 0.4 dB off at a sample rate of 8 kHz.

## See also

- [Comparison with SoX and ffmpeg](tool-comparison.md): the same files read by all three.
- [Accuracy](accuracy.md): what the figures refer to, their floor, and their limits.
- [AES17 and audioproof](aes17.md): what matches AES17-2020 and what differs.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

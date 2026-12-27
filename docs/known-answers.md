[audioproof](../README.md) › [Documentation](README.md) › Known answers

# Known answers

For each figure of the report: the signal with a known answer that it is tested with, and how far the reading may be from that answer. Every change to audioproof runs these tests.

The test signals and the answers are calculated in [the test file](../crates/audioproof/tests/known_answers.rs), with plain arithmetic. It takes no signal, level or random number from audioproof, only the analyser that is tested. The signals and the tests are by the authors of audioproof: this is not a check by somebody else.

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

## Tools for AES17 measurements

No figure uses these filters and signals yet ([AES17 and audioproof](aes17.md)). The tests are in [`aes17.rs`](../crates/audioproof/tests/aes17.rs).

| Tool | Signal with a known answer | Allowed error |
|---|---|---|
| Low-pass, 20 kHz | sines from 20 Hz to half the rate, 44.1 to 384 kHz | 0.1 dB up to 20 kHz; 60 dB down or more from 24 kHz |
| Notch | sines at the tone, at the two frequencies 3 dB down, and far from it | tone 140 dB down or more; 0.01 dB |
| CCIR-RMS weighting | sines at the 21 frequencies of the table in ITU-R BS.468-4 | the tolerance of that table, and 0.06 dB, as the table is rounded to 0.1 dB |
| Dithered sine and silence | power, mean and largest sample of the triangular dither with rounding, a quarter of a squared step | 0.05 dB |

## What the allowed error covers

It is the error of the calculation from samples to figure, for these signals. It is not the uncertainty of a measured converter. That has more parts:

- **Chance.** Noise and the modulator differ from run to run. [`--repeat 8`](options.md#repeatability-intervals) measures this for your converter; the [table of the built-in chain](accuracy.md#repeatability) shows the size, for example 0.14 dB standard deviation for SINAD.
- **The floor of the chain.** Near the [reference floor](accuracy.md#the-last-bits-of-the-design) a figure describes audioproof and not the converter.
- **Tones off the grid.** The signals above have a whole number of periods in the record. At output rates of the 48 kHz family the tones do not, and the window then leaves a floor of about [-160 dB](accuracy.md#known-limits).
- **The definition.** Another analyser may count other things: see [AES17 and audioproof](aes17.md).

## Without a test of this kind

- **Image rejection of a modulator** (class B). Its reading uses the same steps as the alias images, which have a test.
- **Stability of a modulator**: the bit density and the longest run are compared with recorded results; the verdict is tested with made-up readings.
- **THD+N and IMD against frequency or level, and the rate table**: they repeat the figures above for other tones; the sweeps as a whole are compared with recorded results only.

## See also

- [Comparison with SoX and ffmpeg](tool-comparison.md): the same files read by all three.
- [Accuracy](accuracy.md): the validation of the Python version.
- [Methodology limits](methodology-limits.md): what the figures cannot show.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

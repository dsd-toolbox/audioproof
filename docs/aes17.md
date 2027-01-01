[audioproof](../README.md) › [Documentation](README.md) › AES17 and audioproof

# AES17 and audioproof

AES17-2020 is the method of the Audio Engineering Society for measuring digital audio equipment. This page goes through it clause by clause and says what audioproof does in the same way, what it does differently and why, and what it does not do. The AES17 column is put in our own words; for the method itself read [the standard](https://www.aes.org/publications/standards/).

**A figure from audioproof is not an AES17 figure.**

Classes: A is DSD to PCM, B is PCM to DSD, C is DSD to DSD, D is a rate converter, E is a PCM stage that keeps the rate. 0 dB SACD is -6.02 dBFS.

## Conditions and measurement equipment

| Item | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Full-scale level | 3.12 | 0 dBFS is the RMS level of a 997 Hz sine whose peak is positive full scale; a dithered signal is lowered so that the dither fits | 0 dBFS is the RMS level of a full-scale sine | Same |
| Pass band | 3.4, 4.3 | 20 Hz to the upper band edge (the highest frequency that has to be measured): 20 kHz at 44.1 and 48 kHz; at other rates the maker may state another | 20 Hz to 20 kHz in A, B, C and for E's noise. At 44.1 kHz, D's response and its strongest image inside the band stop at 19 845 Hz (0.9 of half the rate), and so does E's response (0.45 of the rate). At lower rates the same factors apply, to E's noise too. D's strongest image of all is looked for over the whole output | Same in A, B, C; D and E stop a little short at 44.1 kHz |
| Test signals | 3.13, 3.14, 5.1.3 | dithered at the input word length (triangular, one LSB peak); "digital zero" is that dither alone | 16 and 24-bit test files are dithered that way. Tones in 32-bit and floating-point files are not; the noise test of A, B and C plays dithered silence at the 32-bit level. The figures through filters of D and E dither at 32 bits, the word length of their file | Different for long words, except in the figures through filters |
| Low-pass filter | 5.2.5 | within 0.1 dB from 20 Hz to the band edge, 60 dB down above 24 kHz (for a 20 kHz edge) | spectrum lines above the band edge are not counted. D's noise and distortion beside 1 kHz reach half the output rate. D and E also have figures behind [such a filter](#the-figures-through-filters) | Different: lines are left out, no filter runs. D has no edge for that figure |
| Weighting filter | 5.2.7 | CCIR-RMS: a curve that follows how loud noise sounds (ITU-R BS.468-4, set 5.6 dB lower so that it is 0 dB at 2 kHz), read with an RMS meter | A-weighted and unweighted; D and E also [with this curve](#the-figures-through-filters) | Different: A-weighting is what most data sheets and reviews show. By calculation white noise reads 3.7 dB lower with it than with CCIR-RMS |
| Notch filter | 5.2.8 | a filter that removes the test tone, with a Q (the tone's frequency over the width of the notch) of 1.2 to 3 | 13.5 Hz to each side of the tone is left out (a Q near 37 at 1 kHz); D and E need no notch, and have [figures with one](#the-figures-through-filters), Q of 2, beside the others | Different: ours counts noise near the tone that the standard's notch removes, and counts low harmonics in full where that notch lowers them slightly. By calculation it reads white noise less than 0.3 dB higher |
| Test tone | 6 | 997 Hz wherever a single mid-band tone is asked for | A, B, C: 999.95 Hz, a whole number of periods in the record; D: near 1 kHz; E: 1000 Hz; the figures through filters of D and E: 997 Hz | Different: our tones fall on spectrum lines |
| Maximum input level | 6.2.1 | measured, where THD+N reaches -40 dB or the output is 0.3 dB short; the other levels are set from it | not measured in A, B, C; found in D and E. A, B, C refer to 0 dB SACD, D to -6 dBFS, E to -20 dBFS | Different: DSD has no usable full scale. D stays below full scale so that no filter clips; E goes up to -1 dBFS in its level and harmonics tests. D and E have a [highest level found by these two limits](#the-figures-through-filters), up to full scale of the file; the other figures through filters still refer to full scale |

The low-pass, the notch, the CCIR-RMS weighting and the dithered 997 Hz sine of this table are [tested tools](known-answers.md#tools-for-aes17-measurements). They are used by the figures of the next section only.

## The figures through filters

`resampler` (D) and `pcm-stage` (E) give [THD+N, maximum level, intermodulation, dynamic range and idle noise](options.md#thdn-dynamic-range-and-idle-noise-through-filters) made with these tools. They keep names of our own, because nobody has compared their conditions with the text of the standard yet. The conditions, and the clause each has to be compared with:

| Condition | Clause | In audioproof |
|---|---|---|
| Levels | 6.2.1 | from full scale of the file, not from a measured maximum input level. When 0 dBFS comes out 0.3 dB short or with THD+N above -40 dB, the result says so, and the levels stay the same |
| Maximum input level | 6.2.1 | the highest level of 997 Hz with THD+N of -40 dB or less and an output at most 0.3 dB short of the gain at -20 dBFS, in steps of 0.1 dB. It ends at 0 dBFS, as a file of whole numbers holds no more |
| Maximum output level | 6.2.6 | the output level at that input level |
| Dither | 5.1.3 | triangular, one step peak, at 32 bits |
| Band | 5.2.5 | 20 kHz at every rate. The low-pass is 6 dB down at 22 kHz and 100 dB down from 24 kHz; at 44.1 and 48 kHz there is none. A constant offset is taken out |
| Notch | 5.2.8 | second order, Q of 2. The best-fitting sine is taken out before it, which does not change the reading: the notch leaves nothing of a steady tone |
| Weighting | 5.2.7 | CCIR-RMS, read as an RMS over the record |
| Time | - | THD+N: 0.5 s of each tone, whole periods. Noise: 4 s |
| THD+N | 6.3.1 | unweighted, against the RMS of everything behind the low-pass, tone included |
| THD+N against frequency | 6.3.2 | -1 and -20 dBFS; 20 Hz to 10 240 Hz in octaves, 997 Hz and 20 kHz |
| THD+N against input level | 6.3.3 | 997 Hz, 0 to -80 dBFS in steps of 10 dB |
| THD+N against output level | 6.3.4 | 997 Hz from the maximum input level down in steps of 10 dB to -80 dBFS at the lowest, each with its output level. The output level is changed by the input level, not by a control of the device |
| Difference-frequency distortion | 6.3.5 | 18 and 20 kHz, equal, the peak of both together at full scale less the room for the dither. 2 and 16 kHz, each and as the root of the sum of squares, against 18 kHz. 22 kHz is outside the band and is not read |
| Modulation distortion | 6.3.6 | 41 and 7993 Hz at 4:1, with the same peak. 7952 and 8034 Hz, each and as the root of the sum of squares, against 7993 Hz |
| Lines | - | the products are read from single lines of a spectrum over 1 s, without a window, behind the low-pass |
| Dynamic range | 6.4.1 | the RMS output level at 0 dBFS and 997 Hz, over the noise beside 997 Hz at -60 dBFS behind notch and weighting |
| Idle noise | 6.4.2 | dither alone at the input; the output behind low-pass and weighting, in dBFS of the output |
| Crosstalk | 6.5.2 | not through filters: 997 Hz and octaves from 20 Hz to 20 kHz (19 845 Hz at 44.1 kHz) at -20 dBFS in one channel, dither alone at 32 bits in the other, both ways. The level of the tone in the other channel against its level in the driven one |
| Channels | - | one, or with `--channels 2` both at the same time with the same tones. Crosstalk always uses two |

The choice of low-pass matters for noise: between one that ends at 20 kHz and one that ends at 24 kHz, both within the limits of 5.2.5, white noise differs by up to 0.8 dB.

## Linear characteristics

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Gain | 6.2.2 | 997 Hz at -20 dB, for devices with input and output of the same kind (digital to digital, or analogue to analogue) | E at -20 dBFS and 1000 Hz, D at -6 dBFS; A, B, C: gain error at 1 kHz and 0 dB SACD | Different: tone; in A, B, C and D also the level |
| Frequency response | 6.2.3 | -20 dB, from 20 Hz in steps of an octave at most, relative to 997 Hz | from 20 Hz in finer steps, relative to 1 kHz; A, B, C at 0 dB SACD, D at -6 dBFS, E at -20 dBFS | Different: level (the same in E) and reference tone |
| Gain matching between channels | 6.2.4 | 997 Hz at -20 dB in all channels at once | A, B, C: at 1 and 10 kHz at 0 dB SACD; A, B, C, D, E: the check of two channels | Different: tones and level |
| Gain stability | 6.2.5 | 997 Hz at -6 dB, over one hour | - | Missing |
| Maximum output level | 6.2.6 | measured like the maximum input level | D and E: the output at the highest level that comes through, [with the same limits](#the-figures-through-filters) | D and E: to be compared. Missing in A, B, C. B and C have a [stress test](options.md#the-stress-test) at full scale, B also 6 dB above it |
| Phase between channels | 6.2.7 | -20 dB, from 20 Hz in steps of an octave at most | A, B, C: phase at 1 and 10 kHz; delay between channels in A, B, C, D, E | Different: fewer frequencies and another level |
| Polarity | 6.2.8 | a burst, an asymmetrical signal or the impulse response, at -20 dB | A, B, C: a pulse; D, E: the sign of the tone | Same quantity, our own signals and levels |

## Non-linear characteristics

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| THD+N, the method | 6.3.1 | low-pass, the standard notch, unweighted, against the total output level | A, B, C: the lines of the tone are left out and the rest of 20 Hz to 20 kHz is taken against the tone, also A-weighted. D: one figure at 1 kHz, up to half the output rate, without images and aliases, unweighted only. E: harmonics and noise apart. D and E also [through filters](#the-figures-through-filters) | Different: notch, and the tone as reference. D and E through filters: to be compared |
| THD+N against frequency | 6.3.2 | -1 dB and -20 dB, from 20 Hz in steps of an octave at most | A, B, C: 0 dB SACD, at 20, 100, 1000, 5000, 10000, 15000 and 20000 Hz. D and E: -1 and -20 dBFS, in octaves, [through filters](#the-figures-through-filters) | Different in A, B, C: one level, another one, and steps of up to 3.3 octaves. D and E: to be compared |
| THD+N against input level | 6.3.3 | 997 Hz from the maximum down to -80 dB in steps of 10 dB at most | A, B, C: from 0 dB SACD down in 3 or 6 dB steps; E: harmonics at 5 levels. D and E: 0 to -80 dBFS in steps of 10 dB, [through filters](#the-figures-through-filters) | Different in A, B, C: starts lower. D and E: to be compared |
| THD+N against output level | 6.3.4 | the same, from the maximum output level | D and E: from the highest level that comes through down in steps of 10 dB, [through filters](#the-figures-through-filters) | D and E: to be compared. Missing in A, B, C: the maximum output level is not found |
| Difference-frequency distortion | 6.3.5 | 18 and 20 kHz, equal, with the peak of a full-scale sine; the second and third-order products against the lower tone | A, B, C: 19 and 20 kHz, and pairs 1 kHz apart centred on 10 to 19.5 kHz; products up to the sixth order against both tones. D and E: [18 and 20 kHz](#the-figures-through-filters) | Different in A, B, C: tones, level, more products and another reference, which alone makes ours read 3 dB lower. D and E: to be compared |
| Modulation distortion | 6.3.6 | 41 and 7993 Hz, 4:1; the first pair of sidebands | A, B, C: 60 Hz and 7 kHz, 4:1 (SMPTE); four pairs of sidebands. D and E: [41 and 7993 Hz](#the-figures-through-filters), the first pair | Different in A, B, C: the tones that reviews use, and more sidebands. D and E: to be compared |
| Gain against level | 6.3.7 | 997 Hz from -5 dB in steps of 5 dB at most, down to near the idle noise | A, B, C: 0 dB SACD to -126 dBFS in 3 or 6 dB steps; E: 14 levels, -1 to -100 dBFS | Different: fixed range and steps. Missing for D |

## Noise

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Dynamic range | 6.4.1 | 997 Hz at -60 dB, notch, CCIR-RMS; the maximum output level over that noise | A, B, C: tone 60 dB below 0 dB SACD, A-weighted and unweighted. E gives the noise beside a -60 dBFS tone. D and E also [through filters](#the-figures-through-filters) | Different: level, weighting and reference. D and E through filters: to be compared |
| Idle channel noise | 6.4.2 | dither alone at the input, low-pass, CCIR-RMS | B: dithered silence, and zero input separately; A, C: dithered silence, and the DSD idle pattern; E: zero input without dither. D and E also with dither alone, [through filters](#the-figures-through-filters) | Different: weighting. B comes near in its signal. D and E through filters: to be compared |
| Out-of-band noise | 6.4.3 | dither alone at the input; what comes out above half the internal rate, through a high-pass. For analogue outputs, and digital devices that raise the rate | B: noise of the DSD stream above 20 kHz by band | Different: bands instead of the filter. Missing for C and D when they raise the rate |
| Signal modulation noise | 6.4.4 | a tone near half the band edge at -5 dB; the rectified output read in third octaves from 50 to 500 Hz | - | Missing |
| Low-level noise modulation | 6.4.5 | how the noise in each third octave changes as a 41 Hz tone goes from -40 dB down below the noise | - | Missing |

## Interference and crosstalk

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Power-line products | 6.5.1 | the mains frequency and its harmonics | - | Does not apply: files have no power supply |
| Crosstalk | 6.5.2 | -20 dB in one channel and dither alone in the other, from 20 Hz in steps of an octave at most | A, B, C: 0 dB SACD at 1 and 10 kHz, both ways, dithered silence in the other channel. D: -20 dBFS from 20 Hz in steps of an octave at most and at 997 Hz, both ways, dither alone in the other channel. E: the same as D | Different: level and frequencies in A, B, C. D and E are close: the band stops at 19 845 Hz at 44.1 kHz, and rates below 32 kHz are not tested |
| Non-linear crosstalk | 6.5.3, 6.5.4 | analogue inputs only | - | Does not apply |
| Input to output leakage | 6.5.5 | devices that can put out a signal of their own | - | Does not apply to a converter |

## Digitisation artefacts

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Jitter susceptibility | 6.6.1 to 6.6.5 | the clock of the device is jittered; 6.6.5 is for rate converters | - | Outside: a file has no clock. The J-Test here shows the arithmetic of a converter |
| Alias products | 6.6.6 | analogue inputs, and digital devices that lower the rate: -20 dB, third-octave steps, relative to 997 Hz | A: tones above half the output rate; D: when the rate goes down | Different: our own tones and levels. Missing for C when it lowers the rate |
| Image products | 6.6.7 | analogue outputs, and digital devices that raise the rate: -20 dB, third-octave steps from 20 Hz, notch and high-pass, or each image by itself | B: images of tones near half the input rate; D: images of all its tones | Different: our own tones and levels, each image by itself. Missing for C when it raises the rate |
| Overload behaviour | 6.6.8 | 997 Hz at 3 dB over the maximum; THD+N above -14 dB points to roll-over (the output jumping or wrapping round instead of clipping). For diagnosis, also of digital paths with gain or an uneven response | B, C: the [stress test](options.md#the-stress-test) at full scale, B also 6 dB above it. A, B, C: recovery after a short burst (A and C at +3.1 dB SACD, B at full scale). D: 997 Hz at 3 dB above full scale in a floating-point file, and THD+N against -14 dB | Different: other tests in A, B, C. D refers to full scale and not to a measured maximum level, and reads THD+N without a filter. Missing for E |

## Digital interface and further measurements

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Interface standards | 6.7.1, 6.7.2, 6.7.4 | stated by the maker | - | Outside: files, no interface |
| Input word length | 6.7.3 | stated, or found by dynamic range or a toggling lowest bit | - | Missing |
| Output word length | 6.7.5 | stated, or the bits that change in the output | the format of the output file | Missing: the bits are not watched |
| Delay (optional) | 6.8.2 | peak of the impulse response or of a cross-correlation, at -20 dB | A, B, C in seconds; D in microseconds; E in samples and ms | Same quantity, our own signals and level |
| Phase response (optional) | 6.8.3 | departure from linear phase | - | Missing: group delay is given instead |
| Group delay (optional) | 6.8.4 | from the phase response, against frequency | A, C, D. For B it would describe our decoder, and is kept apart in `results.json` | Same quantity for A, C, D. Missing for E |

## Outside the scope of a tool that reads files

Voltages and impedances, analogue filters, mains and temperature conditions (4), and clock jitter.

## In audioproof and not in AES17-2020

Multitone as a result (the standard describes it for production tests, in an annex), J-Test sidebands, ringing and step response, stability of a modulator, recovery after an overload, the null test.

## See also

- [Known answers](known-answers.md): the signal behind each figure.
- [Accuracy](accuracy.md#what-is-not-claimed)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

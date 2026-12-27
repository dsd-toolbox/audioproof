[audioproof](../README.md) › [Documentation](README.md) › AES17 and audioproof

# AES17 and audioproof

AES17-2020 is the method of the Audio Engineering Society for measuring digital audio equipment. This page goes through it clause by clause and says what audioproof does in the same way, what it does differently and why, and what it does not do. The AES17 column is put in our own words; for the method itself read [the standard](https://www.aes.org/publications/standards/).

**A figure from audioproof is not an AES17 figure.**

Classes: A is DSD to PCM, B is PCM to DSD, C is DSD to DSD, D is a rate converter, E is a PCM stage that keeps the rate. 0 dB SACD is -6.02 dBFS.

## Conditions and measurement equipment

| Item | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Full-scale level | 3.12 | 0 dBFS is the RMS level of a 997 Hz sine whose peak is positive full scale; a dithered signal is lowered so that the dither fits | 0 dBFS is the RMS level of a full-scale sine | Same |
| Pass band | 3.4, 4.3 | 20 Hz to the upper band edge: 20 kHz at 44.1 and 48 kHz; at other rates the maker may state another | 20 Hz to 20 kHz; lower where the sample rate asks for it: D reads response and images to 0.9 of half the lower rate, E its response to 0.45 of the rate (and below 44.1 kHz its noise too) | Same at the common rates |
| Test signals | 3.13, 3.14, 5.1.3 | dithered at the input word length (triangular, one LSB peak); "digital zero" is that dither alone | 16 and 24-bit test files are dithered that way. Tones in 32-bit and floating-point files are not; the noise test of A, B and C plays dithered silence at the 32-bit level | Different for long words |
| Low-pass filter | 5.2.5 | within 0.1 dB from 20 Hz to the band edge, 60 dB down above 24 kHz (for a 20 kHz edge) | spectrum lines above the band edge are not counted. D's noise and distortion beside 1 kHz reach half the output rate | Different: lines are left out, no filter runs. D has no edge for that figure |
| Weighting filter | 5.2.7 | CCIR-RMS: the curve of ITU-R BS.468-4, 5.6 dB lower (0 dB at 2 kHz), with an RMS meter | A-weighted and unweighted | Different: A-weighting is what most data sheets and reviews show. By calculation white noise reads 3.7 dB lower with it than with CCIR-RMS |
| Notch filter | 5.2.8 | a Q of 1.2 to 3 | 13.5 Hz to each side of the tone is left out (a Q near 37 at 1 kHz); D and E need no notch | Different: ours counts noise and low harmonics next to the tone that the standard's notch removes. By calculation it reads white noise less than 0.3 dB higher |
| Test tone | 6 | 997 Hz wherever a single mid-band tone is asked for | A, B, C: 999.95 Hz, a whole number of periods in the record; D: near 1 kHz; E: 1000 Hz | Different: our tones fall on spectrum lines |
| Maximum input level | 6.2.1 | measured, where THD+N reaches -40 dB or the output is 0.3 dB short; the other levels are set from it | not measured. A, B, C refer to 0 dB SACD, D to -6 dBFS, E to -20 dBFS | Different: DSD has no usable full scale, and D and E stay below it so that no filter clips |

## Linear characteristics

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Gain | 6.2.2 | 997 Hz at -20 dB, between digital input and digital output | E at -20 dBFS and 1000 Hz, D at -6 dBFS; A, B, C: gain error at 1 kHz | Different: tone and level |
| Frequency response | 6.2.3 | -20 dB, from 20 Hz in steps of an octave at most, relative to 997 Hz | from 20 Hz in finer steps, relative to 1 kHz; A, B, C at 0 dB SACD, D at -6 dBFS, E at -20 dBFS | Different: level (the same in E) and reference tone |
| Gain matching between channels | 6.2.4 | 997 Hz at -20 dB in all channels at once | A, B, C: at 1 and 10 kHz at 0 dB SACD; A, B, C, E: the check of two channels | Different: tones and level. Missing for D |
| Gain stability | 6.2.5 | over one hour | - | Missing |
| Maximum output level | 6.2.6 | measured like the maximum input level | - | Missing. B and C have a [stress test](options.md#the-stress-test) at full scale and above |
| Phase between channels | 6.2.7 | -20 dB, from 20 Hz in steps of an octave at most | A, B, C: phase at 1 and 10 kHz; delay between channels in A, B, C, E | Different: fewer frequencies and another level. Missing for D |
| Polarity | 6.2.8 | a burst, an asymmetrical signal or the impulse response, at -20 dB | A, B, C: a pulse; D, E: the sign of the tone | Same quantity, our own signals and levels |

## Non-linear characteristics

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| THD+N, the method | 6.3.1 | low-pass, the standard notch, unweighted, against the total output level | the lines of the tone are left out, the rest of 20 Hz to 20 kHz is taken against the tone; also A-weighted | Different: notch, and the tone as reference |
| THD+N against frequency | 6.3.2 | -1 dB and -20 dB, from 20 Hz in steps of an octave at most | A, B, C: 0 dB SACD, 20 Hz to 20 kHz | Different: one level, another one. Missing for D and E |
| THD+N against input level | 6.3.3 | 997 Hz from the maximum down to -80 dB in steps of 10 dB at most | A, B, C: from 0 dB SACD down in 3 or 6 dB steps; E: harmonics at 5 levels | Different: starts lower; harmonics alone in E. Missing for D |
| THD+N against output level | 6.3.4 | the same, from the maximum output level | - | Missing as described: the maximum output level is not found |
| Difference-frequency distortion | 6.3.5 | 18 and 20 kHz, equal, with the peak of a full-scale sine | A, B, C: 19 and 20 kHz, and pairs from 10 to 19.5 kHz | Different: the pair that reviews use, and another level. Missing for D and E |
| Modulation distortion | 6.3.6 | 41 and 7993 Hz, 4:1 | A, B, C: 60 Hz and 7 kHz, 4:1 (SMPTE) | Different: the pair that reviews use. Missing for D and E |
| Gain against level | 6.3.7 | 997 Hz from -5 dB in steps of 5 dB at most, down to near the idle noise | A, B, C: 0 dB SACD to -126 dBFS in 3 or 6 dB steps; E: 14 levels, -1 to -100 dBFS | Different: fixed range and steps. Missing for D |

## Noise

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Dynamic range | 6.4.1 | 997 Hz at -60 dB, notch, CCIR-RMS; the maximum output level over that noise | A, B, C: tone 60 dB below 0 dB SACD, A-weighted and unweighted. E gives the noise beside a -60 dBFS tone | Different: level, weighting and reference. Missing for D |
| Idle channel noise | 6.4.2 | dither alone at the input, low-pass, CCIR-RMS | B: dithered silence, and zero input separately; A, C: dithered silence, and the DSD idle pattern; E: zero input without dither | Different: weighting. B comes near in its signal; E does not dither. Missing for D |
| Out-of-band noise | 6.4.3 | dither alone at the input; what comes out above half the internal rate, through a high-pass. For analogue outputs, and digital devices that raise the rate | B: noise of the DSD stream above 20 kHz by band | Different: bands instead of the filter. Missing for D when it raises the rate |
| Signal modulation noise | 6.4.4 | a tone near half the band edge at -5 dB; the rectified output read in third octaves from 50 to 500 Hz | - | Missing |
| Low-level noise modulation | 6.4.5 | how the noise in each third octave changes as a 41 Hz tone goes from -40 dB down below the noise | - | Missing |

## Interference and crosstalk

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Power-line products | 6.5.1 | the mains frequency and its harmonics | - | Does not apply: files have no power supply |
| Crosstalk | 6.5.2 | -20 dB in one channel and dither alone in the other, from 20 Hz in steps of an octave at most | A, B, C: 0 dB SACD at 1 and 10 kHz, both ways, dithered silence in the other channel. E: a check that the channels are not swapped or mixed | Different: level and frequencies. Missing for D |
| Non-linear crosstalk | 6.5.3, 6.5.4 | analogue inputs only | - | Does not apply |
| Input to output leakage | 6.5.5 | devices that can put out a signal of their own | - | Does not apply to a converter |

## Digitisation artefacts

| Measurement | Clause | AES17-2020 | audioproof | Result |
|---|---|---|---|---|
| Jitter susceptibility | 6.6.1 to 6.6.5 | the clock of the device is jittered; 6.6.5 is for rate converters | - | Outside: a file has no clock. The J-Test here shows the arithmetic of a converter |
| Alias products | 6.6.6 | analogue inputs, and digital devices that lower the rate: -20 dB, third-octave steps, relative to 997 Hz | A: tones above half the output rate; D: when the rate goes down | Different: our own tones and levels |
| Image products | 6.6.7 | analogue outputs, and digital devices that raise the rate: -20 dB, third-octave steps from 20 Hz, notch and high-pass, or each image by itself | B: images of tones near half the input rate; D: images of all its tones | Different: our own tones and levels, each image by itself |
| Overload behaviour | 6.6.8 | 997 Hz at 3 dB over the maximum; THD+N above -14 dB points to roll-over. For diagnosis, also of digital paths with gain or an uneven response | B, C: the [stress test](options.md#the-stress-test) at full scale and above | Different: another test. Missing for D and E |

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
- [Methodology limits](methodology-limits.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

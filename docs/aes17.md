[audioproof](../README.md) › [Documentation](README.md) › AES17 and audioproof

# AES17 and audioproof

AES17 is the standard of the Audio Engineering Society for measuring digital audio equipment. This page says, measurement by measurement, what audioproof does in the manner of AES17, what it does differently and why, and what it does not do.

**A figure from audioproof is not an AES17 figure.**

## Where the AES17 column comes from

We do not own the standard. The column is taken from public descriptions of it, which cover the editions of 1998 and 2015. **We have not read the text of the 2020 edition and found no public description of its methods**, apart from one quotation in a forum post, so a difference may be missing here. The letters after an entry name its source and, below, the edition it describes. Clause numbers are given only where a public source has them, and are those of 2015 unless another edition is named.

- [P] [Prism Sound, dScope Series III Applications Manual](https://resources.prismsound.com/tm/dS3_Applications_Manual_LTRnc.pdf), part 4 (1998)
- [D] [dechamps, audiotools](https://github.com/dechamps/audiotools/blob/master/README.md) (2015)
- [R] [Room EQ Wizard help](https://www.roomeqwizard.com/help/help_en-GB/html/spectrum.html) (2015)
- [F] [FADGI, Audio A-to-D Converter Performance, 20 August 2012](https://www.digitizationguidelines.gov/audio-visual/documents/ADC_performIntro_20120820.pdf) (1998)
- [A] [Audio Precision, AES convention paper, 2003](https://www.cieri.net/Documenti/Misure%20audio/Audio%20Precision%20-%20AES%20Convention%20(2003)%20-%20Testing%20Challenges%20in%20Personal%20Computers%20Audio%20Devices.pdf) (1998)
- [T] [Texas Instruments, application report SLAA114, 2001](https://www.ti.com/lit/an/slaa114/slaa114.pdf) (1998)
- [S] [Audio Science Review, a forum thread on the notch](https://www.audiosciencereview.com/forum/index.php?threads/topping-d90le-sinad-measurement-with-e1da-cosmos-apu-notch.35288/) (2015; forum posts, a secondary source)
- [Q] [QuantAsylum forum, a thread on the notch](https://forum.quantasylum.com/t/mono-and-aes-17-notch/787) (2015 and 2020; forum posts, a secondary source)

Classes: A is DSD to PCM, B is PCM to DSD, C is DSD to DSD, D is a rate converter, E is a PCM stage that keeps the rate. 0 dB SACD is -6.02 dBFS.

## Conditions

| Item | AES17 | audioproof | Result |
|---|---|---|---|
| 0 dBFS | RMS of a full-scale sine (3.12.1) [D, P] | the same | Same |
| Upper band edge | 20 kHz in most cases [P] | 20 kHz; lower where the sample rate asks for it: D reads response and images to 0.9 of half the lower rate, E its response to 0.45 of the rate (and below 44.1 kHz its noise too) | Same in most cases |
| Low-pass at the band edge | a steep filter (5.2.5) [D, P]; (4.2.1.1 of 1998) [T] | spectrum lines above the band edge are not counted; D's noise and distortion beside 1 kHz reach half the output rate | Different: sharper than a filter. D has no edge for that figure |
| Lower end of the band | not settled from public sources | 20 Hz; D's noise and distortion have no lower limit | Not settled |
| Test tone | 997 Hz [P, D, R, F] | A, B, C: 999.95 Hz, 743 whole periods in the record; D: near 1 kHz; E: 1000 Hz | Different: a whole number of periods needs no filter. In A to D the tone does not repeat within the record, which is what 997 Hz is for. In E it does |
| Notch | wide: Q 1 to 5 [P]; in 2015 half an octave to each side of the tone, 707 to 1414 Hz at 1 kHz [R, S, Q] (5.2.8) [D] | 13.5 Hz to each side of the tone; none needed in D and E | Different: ours counts noise and low harmonics that a wide notch removes. By calculation it reads white noise less than 0.4 dB higher. A wide notch also counts the noise close to a weak tone as tone [Q] |
| Weighting of noise | CCIR-RMS: the curve of ITU-R BS.468, 5.6 dB lower, RMS meter (5.2.7) [D, P, A] | A-weighted and unweighted | Different: A-weighting is what most data sheets and reviews show. By calculation white noise reads 3.7 dB lower with it than with CCIR-RMS |
| Reference level | the maximum level of the device (6.2.1) [D] | A, B, C: 0 dB SACD; D: -6 dBFS; E: -20 dBFS | Different: DSD has no usable full scale, and D and E stay below it so that no filter clips |

## Linear response

| Measurement | AES17 | audioproof | Result |
|---|---|---|---|
| Frequency response | -20 dBFS, from 10 Hz, third octaves [P] | from 20 Hz; A, B, C at 0 dB SACD, D at -6 dBFS, E at -20 dBFS | Different: level and lowest frequency |
| Maximum level against frequency | level at 1 % THD+N or 0.3 dB compression [P] | - | Missing. B and C have a [stress test](options.md#the-stress-test) at full scale and above |
| Phase response | listed [P] | - | Missing: group delay is given instead |
| Group delay | listed [P] | A, C, D | Missing for E. For B it would describe our decoder, and is kept apart in `results.json` |
| Phase between channels | -20 dBFS, third octaves [P] | A, B, C at 1 and 10 kHz; delay between channels in A, B, C, E | Different: fewer frequencies. Missing for D |
| Delay | in ms and samples [P] | A, B, C in seconds; D in microseconds; E in samples and ms | Same quantity, our own signal |
| Polarity | an asymmetric square wave [P] | A, B, C: a pulse; D, E: the sign of the tone | Same quantity, our own signal |

## Level, distortion

| Measurement | AES17 | audioproof | Result |
|---|---|---|---|
| Gain against level | from -5 dBFS in 5 dB steps to near the noise [P, F] | A, B, C: -6 to -126 dBFS in 3 or 6 dB steps; E: 14 levels, -1 to -100 dBFS | Different: fixed range. Missing for D |
| THD+N against frequency | -1 and -20 dBFS [P] | A, B, C at 0 dB SACD, 20 Hz to 20 kHz | Different: one level. Missing for D and E |
| THD+N against level | 0 to -80 dBFS in 10 dB steps [P] (6.3.4) [D] | A, B, C: with the steps above; E: harmonics at 5 levels | Different: steps, and harmonics alone in E. Missing for D |
| IMD, two high tones | 18 and 20 kHz, 1:1 [P, F, R] | A, B, C: 19 and 20 kHz, and pairs from 10 to 19.5 kHz | Different: the pair that reviews use. Missing for D and E |
| IMD, low and high tone | 41 Hz and 7993 Hz, 4:1 [P, F] | A, B, C: 60 Hz and 7 kHz, 4:1 (SMPTE) | Different: the pair that reviews use. Missing for D and E |
| Overload behaviour | for analogue inputs: distortion as the level goes past full scale [P, F] | B, C: the [stress test](options.md#the-stress-test) at full scale and above | Does not apply as described: there is no analogue input. Ours is another test |
| Signal modulation noise | noise beside a loud tone [P] | - | Missing |
| Low-level noise modulation | change of the noise with a 41 Hz tone from -40 dBFS down [P] | - | Missing |

## Noise

| Measurement | AES17 | audioproof | Result |
|---|---|---|---|
| Dynamic range | tone 60 dB below maximum, notch, CCIR-RMS (6.4.1) [D, P] | A, B, C: tone 60 dB below 0 dB SACD, A-weighted and unweighted | Different: level and weighting. E gives the noise beside a -60 dBFS tone. Missing for D |
| Idle channel noise | digital zero, CCIR-RMS [P] | B: dithered silence, and zero input separately; A, C: dithered silence, and the DSD idle pattern; E: zero input | Different: weighting, and dither, because a modulator fed with zeros can fall into a pattern. Missing for D |
| Spectrum of idle noise | third octaves [P] | A, B, C: a plot; E: third octaves | Different: finer in A to C, no weighting |
| Power-line products | 50 or 60 Hz and harmonics [P] | - | Does not apply: files have no power supply |
| Out-of-band spurious components | what is above the band edge with no signal, for analogue outputs [P] | B: noise of the DSD stream above 20 kHz by band; A, C: noise from 20 to 96 kHz as far as the output rate carries it | Our own, for files. Missing for D and E |

## Aliases, images, crosstalk

| Measurement | AES17 | audioproof | Result |
|---|---|---|---|
| Aliases | for analogue inputs [P] | A, D: tones above half the output rate | Our own, for files |
| Images | for analogue outputs [P] | B: images of tones near half the input rate; D: images of all its tones | Our own, for files |
| Crosstalk | -20 dBFS, octave steps from 10 Hz, both ways [P] | A, B, C: 0 dB SACD at 1 and 10 kHz, both ways | Different: level and frequencies. E: only a check that the channels are not swapped or mixed. Missing for D |
| Non-linear crosstalk | listed [P] | - | Missing |
| Input to output leakage | with muted outputs [P] | - | Does not apply: a converter has no mute |

One forum post [Q] quotes the 2020 edition, 6.3.1, as measuring the residual of THD+N unweighted. We have not checked it.

## Outside the scope of a tool that reads files

Voltages and impedances, analogue filters, common-mode rejection, clock jitter and its rejection, gain stability over an hour, interface formats. The J-Test in audioproof shows the arithmetic of a converter, not its clock.

## In audioproof and not in the descriptions of AES17 we read

Multitone, J-Test sidebands, ringing and step response, stability of a modulator, recovery after an overload, the null test.

## See also

- [Known answers](known-answers.md): the signal behind each figure.
- [Methodology limits](methodology-limits.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

[audioproof](../README.md) › [Documentation](README.md) › Methodology limits

# Methodology limits

What audioproof can and cannot claim today, in plain words. A hostile methodology review of 0.1.2 found the analysers sound against known answers and the claims too strong; this page is the list of claims that are not yet supported, and what stands behind each one.

> The figures, commands and file names on this page belong to the Python version 0.1.x, which was the reference for the Rust version. The Rust version is held against its recorded results ([tests](../crates/audioproof/tests/parity_quick.rs)). The files it names are in the history of this repository, at commit `9bf11baa8789`.

## What a report supports today

- This tool reads this file, at this level, rate and format, on these synthetic signals. The figures are checked against known answers and cross-checked with SoX and ffmpeg by the authors (see [accuracy](accuracy.md)).
- Release-to-release tracking of the authors' own tools on a fixed suite, on the same host with the same settings, reported as raw figures with the reference floor and the output format stated. This is self-measurement. A change of less than 1 dB is not interpreted, unless both results were measured with `--repeat 8` and `compare` marks it.

## Not claimed yet

1. That any converter is higher quality than, or wins against, any other. The reference chain is ours, and one device is not independent of it (items 2 and 3).
2. Any ranking of decoders that depends on one output rate, one modulator or one output format. In particular nothing is claimed against a tool that writes 24-bit integer: its file format sets a floor of its own (see [the output format](#output-format)).
3. Any ranking of PCM to DSD modulators against SoX-DSD from one setting. SoX-DSD is run at `sdm-8` by default and a report names its level mapping; its other documented settings and a matched modulation depth are separate runs.
4. Audibility of anything. The reports give measured levels and, where a threshold from the literature is cited, name the source and say whether the authors have read it. They make no statement that a difference is or is not heard. The null test gives a depth, not a verdict on hearing.
5. AES17 measurements or conformance. Only the 20 kHz band edge and the dBFS-re-sine convention follow AES17-2020; see [what follows AES17](#what-follows-aes17).
6. Independent validation. Every check so far was made by the authors with their own tools. There is no outside analyser, no Audio Precision, REW, Multitone Analyzer or DeltaWave reading, and no outside reviewer yet.
7. That anyone gets the same numbers on any machine. A run is deterministic on the same package versions. `audioproof stimuli` compares every test signal of the quick profile with a [published list](options.md#the-published-test-signals); PCM signals must match, the reference modulator's bitstream is reported. A platform that has not been checked is not claimed.
8. That a difference smaller than a measured repeatability interval is an improvement or a regression. A result has intervals only when it was measured with `--repeat` ([options](options.md#repeatability-intervals)); `compare` then says which figures differ, not which converter is better.
9. Anything about idle tones, limit cycles, modulator stability (except the [faults of the stress test](options.md#the-stress-test)), polarity, filter type or ultrasonic safety. These are measured or listed, and not concluded.
10. Anything about hardware DACs, native DSD playback or music. The signals are synthetic; the null test reads one recording and says how far apart two decoders are on it, not which is right.

## What is not covered by the figures

- **One stimulus family.** Class A devices are fed DSD made by the built-in modulator only. A decoder tuned to that modulator's spectrum, or one that reads differently on another modulator's noise, is not found by `quick` and `run`. Class B devices are judged through the built-in decoder only. [`audioproof matrix`](options.md#the-matrix) repeats four figures with other modulators and decoders; the full set of tests has one of each.
- **One level and one tone.** The headline is 1 kHz at 0 dB SACD (-6.02 dBFS). Nothing is tested above +3.1 dB SACD for class A. A converter that distorts only at other tones or levels can read well in the headline.
- **Ultrasonic content** is not scored by SINAD, which integrates 20 Hz to 20 kHz with a brick wall. A decoder that passes all the shaped noise reads well in band.
- **Repeatability.** Without `--repeat` every figure is one deterministic run: one dither seed, tone phase and record. With it, the interval covers these and the sub-sample offset, and nothing else ([accuracy](accuracy.md#intervals-in-a-result)). How far the signal alone moves a figure is [below](#the-chance-part-of-a-single-run).
- **Ringing, group delay and filter corners of a class A device** are read from single bits that are turned round in a DSD stream ([how](accuracy.md#the-filter-of-a-dsd-decoder)). That finds what a linear converter does at a low level. A limiter, or a filter that changes with the music, is not seen. When the output is too noisy to read -60 dB, there is no figure and no plot, and `impulse` says why.
- **The second channel.** One channel is measured unless you ask for two. Without [`--channels 2`](options.md#two-channels) only the crosstalk test looks at both: order, gain, delay, polarity and length.
- **Near the tone.** Energy within 13.5 Hz of the tone is not counted (the notch), which hides skirt noise close to the carrier.

## What the figures refer to

**Every figure refers to the level of the input.** Before anything else, a 1 kHz tone at 0 dB SACD goes through the converter, once for each DSD rate and, for a modulator, each PCM rate it is fed. What it comes out louder or quieter is taken out of the whole output. Only then are noise, dynamic range, aliases, images, multitone and plots read.

- **Why:** a converter that turns the level down turns its noise down as well. Against a fixed level its noise, dynamic range, alias and image figures would look better, although the music lost as much. Up to 0.2.0 that was so.
- **The level stands in every result,** as `metrics.level`: `measured_db` is what the converter does, `declared_db` what `gain_db` in the suite file says, `deviation_db` the difference. `gain_error_db` is that difference too, and `gate` and `compare` judge it. A declaration changes no figure.
- **The word length still counts.** The noise of a 24-bit output lies at a fixed distance below its full scale. A converter that writes 12 dB lower brings it 12 dB closer to the music, and the figures show that.
- **Not covered:** a converter whose level depends on the signal, such as a limiter that already works at 0 dB SACD. Its figures refer to its level at that tone.
- **A mute on silence cannot be seen in the noise figures.** They are read with 32-bit dither as input. A converter that switches its output off there reads as if it had no noise. The dynamic range does see it: it is read beside a tone at -60 dB SACD, and a converter that turns that tone down loses as much range as noise.
- **Stability is read from the bits the converter writes.** One that turns the level down before its modulator never drives it to the peak level. It is then stable at that input, which says less than for a converter at full level; `metrics.level` shows it.
- A converter more than 40 dB quieter than its input, or without a clear tone in its output, is not measured.

## The chance part of a single run

Class A and C devices are fed DSD from the built-in modulator, and a modulator is chaotic: a change in the last bits of its input gives another bit stream with another noise pattern. A figure close to that noise moves with it, although nothing about the device changed.

Measured on 2026-12-23: dsd2pcm 0.2.0, class A, quick profile, fed 24 signals that differ only by 1 part in 10^12 in level.

| dsd2pcm filter | THD, lowest to highest | SINAD, lowest to highest | DR(A), lowest to highest |
|---|---|---|---|
| `fast`, cutoff 40, 88.2 kHz | -147.4 to -145.2 dB | 121.9 to 122.2 dB | 126.4 to 126.6 dB |
| `fast`, cutoff wide, 176.4 kHz | -140.5 to -138.2 dB | 116.0 to 116.3 dB | 120.2 to 120.4 dB |

What follows from it:

- **A THD near -145 dB from one run has a chance part of more than 2 dB.** Quote it with its spread, or as a round number. SINAD and dynamic range move by a few tenths.
- **Compare two builds on the same signal.** One run of the program feeds every device the same bits, so the chance part is the same for both. Two runs with different versions of the program, or on different processors, may not be.
- The spread belongs to the device and the figure. Other filters and other figures need their own; it is measured only for these two.
- Class B devices are fed PCM, so our modulator adds no chance part to them. A device with a modulator of its own has its own.

**The wide-band THD can jump.** `thd_wide_vs_frequency` counts a harmonic above the audio band only when it stands 10 dB above the noise beside it. At DSD64 the 5th harmonic of a 5, 10 or 15 kHz tone is close to that line. In 24 runs of the built-in modulator whose inputs differ by 1 part in 10^12, the figure for 10 kHz was -91.4 to -90.0 dB 23 times and -60.4 dB once. The harmonic was there every time, 5 to 11 dB above the noise. Use `thd_wide_vs_frequency_bound` to compare devices: it counts every harmonic together with the noise in its place, and does not jump.

**Results of version 0.1.2 can read slightly better, and the reason is not fully traced.** Measure the old build again with the new version; do not compare a new result with an old page.

- For dsd2pcm 0.2.0, first filter, the stored DR(A) is 0.1 dB above the highest of the 24 values. Its THD and SINAD lie inside.
- For the converter of sacdfs 0.9.0, measured on 2026-12-24 with 12 test signals in five settings, the stored SINAD is 0.06 to 0.17 dB above the median. Two of the five values lie inside the range of the 12, three are 0.02 to 0.04 dB above it. Both stored image levels lie inside, 0.6 and 2.4 dB below the median.

## Noise during a loud signal

The [stress test](options.md#the-stress-test) reads the noise while a signal plays at full scale, without a reference. Its signals repeat every 50 ms, so all their energy lies at multiples of 20 Hz. What the output has between these lines, 20 Hz to 20 kHz, does not come from the signal: it is noise. This has limits:

- **Limiting is not seen as noise.** A limiter that does the same in every repeat adds distortion that repeats too, and that falls on the lines. It shows in `level_change_db` only, the level on the lines against the input.
- **A modulator can fall into step with the signal.** Its noise then repeats as well and falls on the lines. A very low noise figure during a loud signal can mean that, and is no sign of quality.
- **What changes slowly looks like noise.** A gain that still moves puts energy beside the lines.
- **The noise at the lines is not read.** It is taken to be like the noise beside them.
- **Recovery is followed for one second,** from 20 ms after the end of the loud signal, because the filters ring there. A converter that needs longer reads "does not come back".
- **The delay of the converter is measured at one PCM rate.** If it differs at another, the recovery time there is wrong by the difference.
- **Class C gets its loud signals from a simple modulator** that survives them. It repeats the same bits every 50 ms, so its own noise falls on the lines. The level is compared with what these bits hold.

## Null test passbands

The null test estimates where each device is cut from its own spectrum against the other's, because both decode the same music. It is an estimate, not a measurement of a filter:

- It detects a device that is 20 dB or more below the other, relative to the ratio in 200 Hz to 8 kHz, over at least two twelfth-octave bands in a row. A smaller difference, or a narrower one, is not seen.
- It looks only from 2 kHz up. A cut below 2 kHz is not reported as a passband.
- The cut it gives is the lower edge of the first band of the departure, so it is good to about one band (6 %). A device that is cut at a lower frequency than the other is seen directly; the other's bandwidth is read from where the departure ends, which is also where the music or the other device's own noise ends.
- It needs energy to compare: a band counts only where the stronger device is within 70 dB of its own level in the mid band. Music that stops below the cut leaves nothing to see, and the cut is then not found.
- A cut at or above 20 kHz does not change the null band; it is recorded and said to be information.

## Output format

A converter that writes integer PCM adds rounding noise whatever its decoder does. The report records every output's word length, kind and rate, and states the SINAD that its word length allows both for plain rounding and for TPDF dither (24-bit at 44.1 kHz: 140.7 and 135.9 dB, against a reference floor of 147 dB). A figure between 6 dB under the dithered bound and 6 dB over the plain bound is marked "not judged: output format" and is not ranked. Whether a file was dithered is not detected, which is why both bounds are given. A FLAC output is converted to 32-bit float through ffmpeg before analysis: exact for 24-bit and below, lossy for 32-bit integer FLAC.

## Fairness of a comparison

- Every device's version (what its `--version` prints, or the version declared in the suite) and the SHA-256 of its executable are recorded in `provenance.json`. A tool that prints no version is recorded as such.
- A comparison of devices measured at different output rates or formats is marked "not like-for-like", and distortion and noise are not compared. The run prints a warning.
- The SoX-DSD adapter defaults to `sdm-8`, not `clans-8`, and records which level mapping it used: SoX-DSD maps PCM full scale to 50 % modulation, so the 0 dB SACD test tone enters at 25 % unless `input_gain_db = 6.0206` is set. Both mappings are legitimate; a report must name the one used, and a published comparison should show both.
- Settings are taken from each tool's documentation, not agreed with its maintainers. No maintainer has reviewed a result.

## What follows AES17

The AES17-2020 clauses below were checked against the standard itself.

| Item | AES17-2020 | audioproof |
|---|---|---|
| Band edge and the dBFS reference (a sine whose peak is full scale) | 20 kHz; 0 dBFS is a full-scale sine | the same |
| Test tone | 997 Hz | 1 kHz, adjusted to a whole number of cycles in the record |
| Weighting | CCIR-RMS (ITU-R BS.468 shifted by -5.63 dB), clause 5.2.7 | A-weighting where a weighted figure is shown; unweighted for SINAD |
| THD+N notch | Q between 1.2 and 3, clause 5.2.8 | the window's main lobe is cut out of the spectrum, about 13.5 Hz either side of the tone (Q of about 37 at 1 kHz) |
| Dynamic range | 997 Hz at -60 dB re maximum input level, CCIR-RMS, clause 6.4.1 | -66 dBFS (-60 dB SACD), A-weighted |
| THD+N levels | -1 dB and -20 dB re maximum level, clause 6.3.2 | 0 dB SACD (-6.02 dBFS) |
| Stimulus dither | at the input word length, clause 5.1.3 | 32-bit-level dither on the stimuli |

So a figure here is not an AES17 figure and cannot be laid beside an Audio Precision reading without these differences in mind. A profile that follows the standard is on the roadmap.

## What would close each gap

A matrix of third-party modulators and decoders; a pinned container with the competitor builds and kept device outputs; readings from outside analysers; a pre-registered protocol with a maintainer review window of at least 14 days; an outside reader of the method. None is done yet.

## See also

- [Accuracy](accuracy.md)
- The rules for conclusions: `docs/conclusions.md` at commit `9bf11baa8789`, a page of the Python version
- [Roadmap](roadmap.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

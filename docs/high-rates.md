[audioproof](../README.md) › [Documentation](README.md) › DSD512 and DSD1024

# DSD512 and DSD1024

How audioproof judges a PCM-to-DSD or DSD-to-DSD modulator at 22.5792 MHz (DSD512) and 45.1584 MHz (DSD1024), and at 24.576 and 49.152 MHz in the 48 kHz family: one command, a fixed set of measurements, a pass limit for each, and a check of the meter itself.

> The commands and options on this page are those of the Rust version. The figures belong to the Python version 0.1.x, which was the reference for it, unless a table names a commit. The Rust version is held against its recorded results ([tests](../crates/audioproof/tests/parity_quick.rs)). The files it names are in the history of this repository, at commit `9bf11baa8789`.

## Contents

- [The command](#the-command)
- [What is measured, how, and the limit](#what-is-measured-how-and-the-limit)
- [Where the limits come from](#where-the-limits-come-from)
- [Lower rates beside the high ones](#lower-rates-beside-the-high-ones)
- [A DSD source](#a-dsd-source)
- [The floor beside every figure](#the-floor-beside-every-figure)
- [The level at the loop](#the-level-at-the-loop)
- [The noise against the level](#the-noise-against-the-level)
- [The meter's own floor](#the-meters-own-floor)
- [Use it in a converter's CI](#use-it-in-a-converters-ci)
- [The same bits on two machines](#the-same-bits-on-two-machines)
- [File sizes, time and memory](#file-sizes-time-and-memory)
- [What the kit could and could not do before](#what-the-kit-could-and-could-not-do-before)
- [What is not covered](#what-is-not-covered)

## The command

<!-- docs-run: skip="needs a modulator to measure; MODULATOR stands for its program" -->
```sh
audioproof modcheck --command "MODULATOR {input} {output} --rate {rate}" --rates 512 1024 -o modcheck
```

`{input}` is the file the modulator reads (a stereo 32-bit WAV at 88.2 kHz, 64-bit float with `--input-format float64` or `--at-loop`, or a DSF file with a [DSD source](#a-dsd-source)), `{output}` the DSF file it must write and `{rate}` the DSD rate in Hz. The command is run once per signal and rate, without a shell. The result is `modcheck/modcheck.json` (every figure, its limit and its verdict, per rate), `modcheck/modcheck.md` (one table) and the exit status:

| Status | Meaning |
|---|---|
| 0 | Every judged rate meets every limit |
| 1 | A limit is missed, a signal could not be measured (also when the command cannot be started), or no rate of DSD512 or above was measured. Also an unknown rate, a call without `--command`, `--reference` or `--compare`, `--at-loop` or `--input-format` with a DSD source, `--at-loop` with `pcm32` files, and a refused file in the `--stimuli` folder |
| 2 | Any other bad option. With `--compare`, see [the same bits on two machines](#the-same-bits-on-two-machines) |

| Option | Meaning |
|---|---|
| `--command TEMPLATE` | The modulator, with `{input}`, `{output}` and `{rate}` |
| `--reference` | Measure the built-in reference modulator instead: [the meter's own floor](#the-meters-own-floor) |
| `--compare A.json B.json` | Compare the output bits recorded in two results: [the same bits on two machines](#the-same-bits-on-two-machines) |
| `--rates RATE ...` | `64`, `128`, `256`, `512`, `1024`, `512x48` and `1024x48` (48 kHz family) or a rate in Hz; default `512 1024` |
| `--form gate\|full` | `gate` (default) is the short form; `full` adds the rows marked full in the table below |
| `--source SOURCE` | Feed `pcm` (default), or `dsd64`, `dsd128` or `dsd256` made by the reference modulator: [a DSD source](#a-dsd-source) |
| `--in-rate HZ` | PCM rate of the generated signals (default 88200) |
| `--stimuli DIR` | Keep the command's input files there and use the ones already there; not with `--reference` |
| `--gain-db DB` | Level the modulator takes away on purpose, added again before anything is read, such as `6.0206` for half the level (default 0) |
| `--at-loop` | Raise the test signals by `--gain-db` instead of the output: [the level at the loop](#the-level-at-the-loop) |
| `--input-format FORMAT` | `pcm32` (default) or `float64`: the samples of the WAV files the command reads. A 32-bit file is a [floor of its own](#the-floor-beside-every-figure) at 191.8 dB. `--at-loop` always writes `float64` |
| `--stop-band DB` | `160` (default) or `220`: the stop band of the [decoder that reads the output](options.md#the-stop-band-of-the-decoder), and the floors. The limits were set with 160 |
| `--noise-modulation` | Read [the noise against the level](#the-noise-against-the-level) too |
| `--no-floor` | Leave out [the floors beside the figures](#the-floor-beside-every-figure) and the time they take |
| `--timeout SECONDS` | Longest time the command may take for one file (default 3600) |
| `-o DIR` | Folder for the result (default `modcheck`) |

Rates of DSD512 and above are judged. A lower rate is a reference row: it is measured with the same signals and printed in the same table, and it does not decide the exit status.

## What is measured, how, and the limit

Every signal is generated by the command (no music, no recorded file), goes to both channels, and is 1.2 to 2.7 seconds long in the gate form. The modulator's DSD is decoded by the reference decoder to 352.8 kHz (384 kHz for the 48 kHz family), which is flat to 141 kHz, and a 262144-point window (0.74 s) is analysed with the 7-term Blackman-Harris window the rest of the kit uses. Levels follow the kit: 0 dB SACD is a sine at half of full modulation (-6.02 dBFS), noise is in dBFS re the rms of a full-scale sine. The limits apply at DSD512 and above.

| Figure | Limit | Form | Method |
|---|---|---|---|
| Level at 1 kHz, 0 dB SACD, with `--gain-db` | within +- 0.1 dB | gate | The tone that comes out against the one that went in. A converter that lowers the level on purpose says so, for example `--gain-db 6.0206` for half the level; every other figure is then read at the level of the input |
| Noise 20 Hz-20 kHz, zero input | at most -140 dBFS | gate | Exact digital silence in; the power in the band, mean of 4 spectra |
| Noise 20 Hz-50 kHz, zero input | at most -130 dBFS | gate | The same record, wider band |
| Noise 20 Hz-100 kHz, zero input | at most -120 dBFS | gate | The same record, wider band |
| Dynamic range 20 Hz-20 kHz (-60 dB method) | at least 134 dB | gate | 1 kHz at -60 dB SACD; the 0 dB SACD level over everything in the band but the tone |
| Dynamic range 20 Hz-50 kHz | at least 124 dB | gate | The same record, wider band |
| Dynamic range 20 Hz-100 kHz | at least 114 dB | gate | The same record, wider band |
| THD+N, 1 kHz at 0 dB SACD | at most -130 dB | gate | Everything in 20 Hz to 20 kHz but the tone, re the tone |
| THD (harmonics 2-9), 1 kHz at 0 dB SACD | at most -135 dB | gate | The harmonics' own bins, re the tone |
| THD+N, 1 kHz at -20 dB SACD | at most -110 dB | gate | As at 0 dB SACD |
| THD, 1 kHz at -20 dB SACD | at most -110 dB | gate | As at 0 dB SACD |
| THD+N, 1 kHz at +3.1 dB SACD (peak) | at most -125 dB | gate | The loudest level SACD allows (71.43 % modulation) |
| Bitstream not saturated at the peak level | must hold | gate | No window of 28 bits is all ones or all zeros |
| IMD, 19 + 20 kHz (CCIF) | at most -125 dB | gate | Two equal tones peaking at 0 dB SACD; difference products to the third order, re the tones |
| IMD, 60 Hz + 7 kHz 4:1 (SMPTE) | at most -125 dB | gate | Sidebands of 7 kHz at multiples of 60 Hz, re the 7 kHz tone |
| Largest idle tone 20 Hz-20 kHz, zero input | at most -140 dBFS | gate | The strongest spectral line of the silence record: a bin 15 dB above the median of the 200 bins around it |
| Largest idle tone 20-100 kHz, zero input | at most -130 dBFS | gate | The same, above the audio band |
| Largest spurious tone 20 Hz-20 kHz, -100 dB SACD input with DC | at most -140 dBFS | gate | 1 kHz at -100 dB SACD on a DC offset of 0.0001 (a DC input is what makes a modulator whistle); the strongest line that is not the tone |
| Largest spurious tone 20-100 kHz, -100 dB SACD input with DC | at most -130 dBFS | gate | The same, above the audio band |
| DC with zero input | at most -120 dBFS | gate | The mean of the silence record |
| Level error at -60 dB SACD re 0 dB SACD | within +- 0.5 dB | gate | The level of the -60 dB SACD tone against the 0 dB SACD tone |
| Level error at -100 dB SACD re 0 dB SACD | within +- 0.5 dB | gate | The same for the -100 dB SACD tone |
| Dynamic range lost 0.5 s after a full-scale burst | at most 3 dB | gate | 1 kHz at -60 dB SACD with a 50 ms burst at digital full scale (25 ms of sine, then 25 ms of square wave, the most a PCM file can carry); the dynamic range of the window that starts 0.5 s after the burst against the one without a burst |
| Bitstream not saturated after the burst | must hold | gate | From 0.1 s after the burst, no window of 28 bits is all ones or all zeros |
| Noise 100 kHz-1 MHz, zero input | at most -25 dBFS | gate | The spectrum of the bits themselves, no decoder: 31 spectra of 65536 points |
| Passband ripple 20 Hz-20 kHz, peak to peak | at most 0.1 dB | gate | One impulse at 0 dB SACD in silence; the magnitude of its transform over 0.1 s around the peak |
| Group delay variation 20 Hz-20 kHz | at most 50 us | gate | The same record; largest minus smallest group delay in the band |
| Polarity kept | must hold | gate | The impulse comes out with the sign it went in with |
| Channel gain difference at 1 kHz | within +- 0.01 dB | gate | Both channels carry the same tone |
| Channel phase difference at 1 kHz | within +- 0.1 deg | gate | The same record |
| Two runs give the same bits | must hold | gate | The 0 dB SACD tone is converted twice; the SHA-256 of the bits of both channels must be equal |
| Multitone distortion-free range to 20 kHz | at least 120 dB | full | The kit's 32-tone multitone, three periods, decoded to 44.1 kHz; the weakest tone over the strongest bin between the tones (44.1 kHz family only) |
| Largest level error, -20 to -100 dB SACD | within +- 0.5 dB | full | Tones at -20, -40, -60, -80 and -100 dB SACD against the 0 dB SACD tone |
| THD+N, 100 Hz at 0 dB SACD | at most -130 dB | full | As at 1 kHz |
| THD+N, 10 kHz at 0 dB SACD | at most -130 dB | full | As at 1 kHz |
| THD+N, 19.9 kHz at 0 dB SACD | at most -130 dB | full | As at 1 kHz |
| Bitstream not saturated over a 20 s hold at the peak level | must hold | full | 1 kHz at +3.1 dB SACD for 20 s; every bit is scanned |
| THD+N drift over the hold | within +- 1 dB | full | THD+N of the last window minus the first |

Reported and not judged, in `modcheck.json`: the device delay, the A-weighted noise and dynamic range, the largest harmonic, the power of the bitstream in each band from 20 kHz to half the DSD rate (`out_of_band`, with the frequency where the shaped noise is densest), the period of a limit cycle when the zero-input bitstream repeats exactly (a repeating pattern whose energy sits near half the DSD rate is ideal silence, so it is a fact, not a fault; the idle-tone rows judge what it puts below 100 kHz), the modulation range at the peak level, whether the bitstream saturated during the burst, and whether the two channels are bit for bit the same.

When the band of a response row is narrower than 20 kHz because the input rate is below 44.1 kHz times 1.01 (`--in-rate 44100`), the band ends at 0.45 times the input rate; `response_band_hz` in the result says which band was used.

## Where the limits come from

The limits were written down and committed before the command had been run once, on any modulator. A limit that the first results show to be wrong is to be changed in the open, with the result that showed it, not quietly. They are choices, stated here so they can be argued with:

- **20 Hz to 20 kHz: 24-bit transparency.** A 24-bit source with TPDF dither carries -141.9 dBFS of noise in 20 kHz at 44.1 kHz. The noise limit, -140 dBFS, asks the modulator to add no more than about that. The dynamic range limit (134 dB) is the same level read with the -60 dB tone present, and the THD+N limit at 0 dB SACD (-130 dB) leaves 4 dB for distortion on top of that noise.
- **To 50 and 100 kHz: the reason for these rates.** DSD64 keeps its shaped noise just above the audio band. A DSD512 or DSD1024 stream that still has it there has gained nothing, so the limits ask for 20 bits to 100 kHz (-120 dBFS) and 10 dB less noise to 50 kHz (-130 dBFS).
- **100 kHz to 1 MHz: -25 dBFS.** The band a wide-band amplifier still passes. A one-bit stream always carries the same total power (+3 dBFS), so a modulator can only choose where its noise goes, and the first limit written here, -60 dBFS, was out of reach: the reference modulator read -35.4 dBFS at DSD512 and -44.4 dBFS at DSD1024, and of four other designs tried only one, at DSD1024, came below -60 (the table after this list). The limit is now 10 dB above the reference modulator's DSD512 figure and below its DSD256 figure, so a DSD512 stream that keeps as much noise in this band as a DSD256 stream does not pass. This is still the least certain of the limits.
- **Idle tones:** a single line may not stand above the whole noise allowed in its band.
- **Distortion and IMD:** 5 dB above the noise limit as it reads in each of these tests.
- **Response:** 0.1 dB and 50 microseconds are far outside what a linear-phase interpolator does. They are engineering limits and say nothing about hearing; a minimum-phase design with a low input rate can exceed the group delay limit on purpose, and its author should then say so.
- **Channel match and determinism:** a digital modulator has no reason to treat two channels differently or to give other bits for the same input. A modulator with random dither fails the determinism row by design; seed it.

Noise 100 kHz-1 MHz with zero input, in dBFS, of the reference modulator's designs (measured on 2026-12-09 on an x86-64 machine):

| Design of the reference modulator | DSD64 | DSD128 | DSD256 | DSD512 | DSD1024 |
|---|---:|---:|---:|---:|---:|
| The one it uses at that rate (order 8 at DSD64, order 7 above) | 1.4 | -8.0 | -21.8 | -35.4 | -44.4 |
| Order 8, out-of-band gain 1.3 | | | | -30.8 | -22.1 |
| Order 7, out-of-band gain 1.3 | | | | -38.4 | -48.4 |
| Order 5, out-of-band gain 1.3 | | | | -41.5 | -58.7 |
| Order 5, out-of-band gain 1.5 | | | | -37.2 | -62.6 |

To change a limit, change `LIMITS` in `crates/audioproof/src/modcheck.rs` and this page together.

## Lower rates beside the high ones

<!-- docs-run: skip="needs a modulator to measure; MODULATOR stands for its program" -->
```sh
audioproof modcheck --command "MODULATOR {input} {output} --rate {rate}" --rates 64 128 256 512 1024 --form full -o table
```

writes one table with a column per rate. The DSD64, DSD128 and DSD256 columns are marked as reference rows: the limits are printed for them but not applied, because a DSD64 stream cannot be quiet to 100 kHz. A figure that is worse at DSD512 than at DSD256 is then in plain sight in one row.

The next table is one run of the reference modulator with one set of coefficients. Its distortion and noise move by several dB with the last bits of those coefficients, and the range is measured only up to DSD256 ([accuracy](accuracy.md#the-last-bits-of-the-design)). Read the column of a high rate as an indication, and do not rank a modulator against it.

The reference modulator at the five rates, gate form (audioproof was called dsd-measure then: `dsd-measure modcheck --reference --form gate --rates 64 128 256 512 1024`, main `6f2f596`, x86_64 CI runner, 13 Dec 2026). DSD64, 128 and 256 are reference rows (not judged).

| Figure | Limit | DSD64 | DSD128 | DSD256 | DSD512 | DSD1024 |
|---|---:|---:|---:|---:|---:|---:|
| Noise 20 Hz-20 kHz, zero input | at most -140 dBFS | -159.1 | -183.7 | -180.0 | -190.4 | -178.0 |
| Noise 20 Hz-50 kHz, zero input | at most -130 dBFS | -59.8 | -107.0 | -152.1 | -183.9 | -177.6 |
| Noise 20 Hz-100 kHz, zero input | at most -120 dBFS | -34.2 | -57.1 | -104.8 | -150.1 | -177.0 |
| Dynamic range 20 Hz-20 kHz (-60 dB method) | at least 134 dB | 148.2 | 176.1 | 177.1 | 184.0 | 176.2 |
| Dynamic range 20 Hz-50 kHz | at least 124 dB | 50.4 | 96.0 | 139.9 | 178.0 | 175.1 |
| Dynamic range 20 Hz-100 kHz | at least 114 dB | 19.0 | 48.1 | 93.1 | 137.8 | 173.5 |
| THD+N, 1 kHz at 0 dB SACD | at most -130 dB | -146.9 | -175.7 | -177.8 | -186.6 | -181.6 |
| THD (harmonics 2-9), 1 kHz at 0 dB SACD | at most -135 dB | -164.3 | -183.9 | -196.5 | -207.6 | -197.4 |
| THD+N, 1 kHz at -20 dB SACD | at most -110 dB | -127.5 | -156.5 | -158.2 | -168.0 | -163.9 |
| THD, 1 kHz at -20 dB SACD | at most -110 dB | -148.2 | -174.1 | -173.5 | -186.7 | -177.7 |
| THD+N, 1 kHz at +3.1 dB SACD (peak) | at most -125 dB | -129.2 | -145.0 | -149.1 | -149.9 | -145.5 |
| Bitstream not saturated at the peak level | must hold | yes | yes | yes | yes | yes |
| IMD, 19 + 20 kHz (CCIF) | at most -125 dB | -133.8 | -163.7 | -196.3 | -204.7 | -198.1 |
| IMD, 60 Hz + 7 kHz 4:1 (SMPTE) | at most -125 dB | -145.1 | -179.1 | -183.3 | -194.8 | -188.2 |
| Largest idle tone 20 Hz-20 kHz, zero input | at most -140 dBFS | none | none | -182.0 | none | none |
| Largest idle tone 20-100 kHz, zero input | at most -130 dBFS | none | none | none | none | none |
| Largest spurious tone 20 Hz-20 kHz, -100 dB SACD with DC | at most -140 dBFS | -163.2 | -196.2 | -187.5 | -191.4 | -182.4 |
| Largest spurious tone 20-100 kHz, -100 dB SACD with DC | at most -130 dBFS | none | none | none | none | none |
| DC with zero input | at most -120 dBFS | -160.4 | -158.2 | -199.9 | -211.4 | below -250 |
| Level error at -60 dB SACD re 0 dB SACD | within +-0.5 dB | 0.000 | -0.000 | -0.000 | 0.000 | -0.000 |
| Level error at -100 dB SACD re 0 dB SACD | within +-0.5 dB | 0.000 | -0.000 | -0.000 | -0.000 | 0.000 |
| Noise 100 kHz-1 MHz, zero input | at most -25 dBFS | 1.4 | -8.0 | -21.8 | -35.4 | -44.4 |
| Passband ripple 20 Hz-20 kHz, peak to peak | at most 0.1 dB | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| Group delay variation 20 Hz-20 kHz | at most 50 us | 0.603 | 0.046 | 0.114 | 0.054 | 0.264 |
| Polarity kept | must hold | yes | yes | yes | yes | yes |
| Channel gain difference at 1 kHz | within +-0.01 dB | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 |
| Channel phase difference at 1 kHz | within +-0.1 deg | -0.000 | -0.000 | -0.000 | -0.000 | -0.000 |
| Two runs give the same bits | must hold | yes | yes | yes | yes | yes |
| Self-check: a -110 dB third harmonic read back | within +-0.5 dB | -0.034 | -0.046 | -0.046 | -0.046 | -0.046 |
| Self-check: 18-bit dither noise read back | within +-0.5 dB | -0.131 | -0.133 | -0.133 | -0.133 | -0.133 |

The two rows after a full-scale burst are not measured on the reference modulator, which has no overload protection. Verdict: DSD512 PASS, DSD1024 PASS.

| Rate | Modulator | Analysis |
|---|---:|---:|
| DSD64 | 4.2 s | 1.6 s |
| DSD128 | 6.7 s | 1.5 s |
| DSD256 | 13.1 s | 2.5 s |
| DSD512 | 25.3 s | 4.6 s |
| DSD1024 | 50.3 s | 7.5 s |

The whole gate run for the five rates took 117.4 s (1:58 wall clock), peak memory 662 MiB (678 312 KiB resident, `/usr/bin/time -v`). The aarch64 run is not measured yet.

The full form on the same five rates (x86_64 CI runner, run 1584, main `ca9bced`) passed at DSD512 and DSD1024. The whole run took 689.5 s (11:30 wall clock), peak memory 2021 MiB (2 069 604 KiB resident, `/usr/bin/time -v`). The nine extra signals include the 20 s hold and the 16 s multitone:

| Rate | Reference modulator | Analysis |
|---|---:|---:|
| DSD64 | 15.2 s | 5.1 s |
| DSD128 | 30.4 s | 5.3 s |
| DSD256 | 77.1 s | 10.6 s |
| DSD512 | 133.8 s | 19.3 s |
| DSD1024 | 361.6 s | 30.8 s |

## A DSD source

With `--source dsd64`, `dsd128` or `dsd256` the modulator is fed DSD files of that rate: the same signals, encoded by the reference modulator. A converter cannot be quieter than its source, and a DSD source carries its own shaped noise above 20 kHz. So the source files themselves are read first, through the same analysis, and each noise and distortion limit becomes the stated limit plus the source's own figure, added as powers, plus 0.5 dB: the device may add no more than the limit to what it was given. The response rows (ripple, group delay) are the device's curves minus the source's, and the level rows are the device's error minus the source's. `source_figures` in the result holds what the source read, and each verdict row carries the limit that was applied.

**Take the rate your converter is meant for.** A DSD64 source hides what a converter from DSD128 or DSD256 does, because the source is the louder part. THD+N at 0 dB SACD of the source alone, which is also what a converter that changes nothing reads ([test](../crates/audioproof/tests/decoders.rs)), on an x86-64 runner:

| Source | THD+N |
|---|---:|
| `dsd64` | -147.1 dB |
| `dsd128` | -175.8 dB |
| `dsd256` | -178.0 dB; the stop band of the decoder is the limit here ([`--stop-band 220`](options.md#the-stop-band-of-the-decoder)) |

What this means for a rate converter: in 20 Hz to 20 kHz the source is the reference modulator at the rate of the source, whose own floor is in every report of the kit, so the limits there move by what that floor adds; above 20 kHz the limit is in effect "no more than the source's own noise plus 0.5 dB", which a converter that passes the source's ultrasonic noise meets and one that adds to it does not.

The burst file is made in three parts. The reference modulator has no overload protection, so one run over the whole signal would stay saturated to the end of the file, and the two rows after the burst would judge the source. The parts before, in and after the burst are encoded apart, each from a modulator at rest: the file saturates during the burst and is clean after it, so what the two rows find is the device's (`test_the_burst_rows_judge_the_device_and_not_the_dsd64_source`).

## The floor beside every figure

A figure of a very good modulator can be that of the test and not its own. So two more columns stand in the table:

- **Floor at a rate**: the built-in reference modulator at that rate, given the same samples, decoded and analysed in the same way. It is the floor of a design and not of the meter: a better modulator reads beyond it.
- **Test file**: what the input reads by itself, without a modulator. A 32-bit file at 88.2 kHz holds the 0 dB SACD tone with 191.8 dB, whatever the modulator does. With `--input-format float64` the file holds it with more than 250 dB and is no limit any more; the modulator has to calculate in 64 bits to gain from that. With `--source` and a DSD rate it is that source.

A figure within 6 dB of one of them, or beyond it, has a `*`: the converter may be better than the figure says. Figures that noise does not limit, such as the level and the ripple, have no floor, and neither has the DC: the mean of a short record comes out by chance. `-` means that there is none: digital silence in a file has no noise. In `modcheck.json` every row has `reference_db`, `test_signal_db` and `at_floor`. The mark changes no verdict.

The reference modulator runs once more for each rate, which takes the time in the [table](#lower-rates-beside-the-high-ones). `--no-floor` leaves that out. It reaches only rates that are a whole multiple of `--in-rate`: for `512x48` use `--in-rate 96000`, otherwise the table says that there is no floor.

At DSD256 and above the floor is that of the meter after all. The noise that the decoder's stop band of 160 dB lets through is louder than what the modulator leaves in the audio band, and a better modulator reads [about the same](known-answers.md#from--170-to--200-db). `--stop-band 220` takes that away: the reference modulator at DSD256 then reads -194 dB THD+N at 0 dB SACD and not -178 dB. The table and `decoder_stop_band_db` in `modcheck.json` name the decoder. Use `--input-format float64` with it, or the test file is the next limit.

The floor is one run of a chaotic loop. Eight runs whose input differs in the last digits give the THD+N at 0 dB SACD within 0.5 dB of their median at DSD64 and DSD128 ([test](../crates/audioproof/tests/floors.rs)). Close to the peak level it varies [more](accuracy.md#the-last-bits-of-the-design).

## The level at the loop

Many modulators turn the level down before their loop, for headroom. A figure then belongs to a lower level than its name says, and two converters are not compared at the same one. So the table has the column **Loop input**: the level in dB SACD at which the test signal reaches the loop. It is the level of the signal and what the converter does to it, measured with the tone at 0 dB SACD and not taken from `--gain-db`. Two tones and the multitone count as a sine with the same peak. `-` means that there is no single level: digital silence, the impulse, the burst. In `modcheck.json` it is `loop_input_db_sacd`.

`--gain-db` says that the level is lower on purpose. There are two places to make up for it:

| | Test signals | Output | Loop input of the 0 dB SACD row, for half the level | What the figures say |
|---|---|---|---|---|
| `--gain-db 6.0206` | as they are | raised by 6.0206 dB | -6.02 dB SACD | the converter as it is used |
| `--gain-db 6.0206 --at-loop` | raised by 6.0206 dB | as it is | 0.00 dB SACD | its modulator at full level |

With `--at-loop` a converter that halves the level reads what one without attenuation reads ([test](../crates/audioproof/tests/bad_devices.rs)). Use it to compare modulators, and never put the two kinds of rows into one table: `gain_at` in `modcheck.json` is `output` or `input`. The peak level and the burst are above full scale in the raised files, so these are 64-bit float WAV, and the converter must neither refuse nor clip them. `--at-loop` works with PCM only: a DSD source cannot be made louder.

## The noise against the level

The noise of a good modulator stays the same whatever it plays. With `--noise-modulation` the report has one more table for each rate: the noise from 20 Hz to 20 kHz at digital silence and beside a 1 kHz tone at -100, -80, -60, -40, -20 and 0 dB SACD.

<!-- docs-run: skip="takes minutes" -->
```sh
audioproof modcheck --reference --noise-modulation --rates 128 256 --stop-band 220 -o noise
```

- **Noise** is everything in the band but the tone: 13.5 Hz to either side of 1 kHz are left out, at silence too. Harmonics count as noise here, so a rise at 0 dB SACD can be distortion: compare it with the THD row.
- **Eight runs for each level**, with another start phase of the tone each time. The table has the median, the lowest and the highest. Silence has nothing to vary: there it is eight stretches of one file, one after the other.
- **The change** below the table is the largest median less the smallest, over the six levels with a tone. Silence is not part of it, because a loop at exact silence can fall into a pattern without noise.
- **Loop input, test file, floor and `*`** are those of the [floor](#the-floor-beside-every-figure) and [level](#the-level-at-the-loop) sections. The change of the built-in modulator stands beside yours.
- **Not judged.** There is no limit. A level that could not be measured is an error, and the status is 1.

White noise of a known level is read [within 0.1 dB](known-answers.md#class-a-b-and-c) at each of them. The built-in modulator, medians in dBFS, on an x86-64 runner:

| Tone, dB SACD | DSD64 | DSD128 | DSD128, `--stop-band 220` | DSD256, `--stop-band 220` |
|---|---:|---:|---:|---:|
| silence | -159.1 | -184.1 | -191.5 | -201.0 |
| -100 | -159.1 | -183.2 | -190.5 | -196.1 |
| -80 | -159.0 | -183.8 | -190.3 | -196.2 |
| -60 | -154.6 | -181.2 | -182.8 | -196.3 |
| -40 | -153.4 | -180.8 | -182.2 | -196.3 |
| -20 | -153.5 | -182.6 | -184.7 | -196.3 |
| 0 | -152.9 | -181.7 | -183.5 | -196.0 |
| **Change, -100 to 0** | **6.2** | **3.0** | **8.3** | **0.3** |

So use `--stop-band 220` from DSD128 on: with 160 dB what comes through the decoder covers the quiet levels, and the change reads too small.

It is 88 seconds of sound for each rate, about four times the gate form, and as much again for the floor. In `modcheck.json` the table is `rates[].noise_modulation`. `--stimuli` does not keep these files, and `--compare` does not look at them.

## The meter's own floor

<!-- docs-run: skip="takes minutes at DSD1024" -->
```sh
audioproof modcheck --reference --rates 512 1024 -o floor
```

measures the built-in reference modulator (a documented open design, see `docs/design.md` at commit `9bf11baa8789`) with the same signals and the same analysis. Its bitstream is as close to an ideal one as the kit can make at these rates, so what this run reads is the floor of the meter: the reference modulator, the reference decoder and the analysis together. A device figure can be trusted as the device's own when it is well above this floor, and every limit must be well above it too.

In this mode one more signal is measured: the 0 dB SACD tone with two defects of known size added before the modulator, a third harmonic at -110 dB and white noise of an 18-bit TPDF dither. Both must be read back within 0.5 dB, so the run also shows that the meter reads a defect that is there.

| Figure | Limit |
|---|---|
| Self-check: a -110 dB third harmonic read back | within +- 0.5 dB |
| Self-check: 18-bit dither noise read back | within +- 0.5 dB |

The two rows after a full-scale burst are not part of this run. The reference modulator has no overload protection: fed the burst, its loop stayed saturated to the end of the signal at DSD64, DSD512 and DSD1024, which is what those rows are there to find in a converter. It is a reference for signals inside its range, so it is not given the burst, and the result names the two rows in `rows_not_measured`. That the rows read a stream correctly is tested apart, on a stream that saturates during the burst and recovers and on one that does not (`test_the_burst_rows_tell_a_stream_that_recovers_from_one_that_does_not`).

The slow tests of the Python version ran this at DSD512 and required that the reference modulator meets every limit of this run and that both defects are read back (`test_the_reference_modulator_meets_every_limit_at_dsd512`), and at DSD64 that the defects are read back. A test of the Rust version runs `modcheck --reference` at DSD512, and the [ARM check](ci.md#the-arm-check) runs it at five rates on every release candidate. The floor figures themselves are not in this page yet. At DSD1024 the run was made once by hand (2026-12-09, 119 s, peak memory 800 MiB; DSD512: 40 s, 575 MiB): the figures were inside the limits except the burst rows and the 100 kHz-1 MHz noise against its first limit, both described on this page.

The table of a device has these figures [beside its own](#the-floor-beside-every-figure).

The reference modulator is also the named reference to compare a converter with: the kit has no other modulator that runs at DSD512 or DSD1024 (the pinned SoX-DSD of [Reference tools](reference-tools.md) stops at DSD256).

## Use it in a converter's CI

One step, one exit status. `MODULATOR` is the converter under test:

<!-- docs-run: skip="a CI step for another project; needs its modulator" -->
```sh
audioproof modcheck --command "MODULATOR {input} {output} --rate {rate}" --rates 512 1024 -o modcheck
```

- **Result:** `modcheck/modcheck.json`. `pass` is the verdict; `rates[].verdict[]` has one row per limit with `key`, `value`, `limit` and `pass`; `rates[].errors[]` names a signal that could not be measured.
- **Gate form:** ten signals, 19 seconds of audio per rate, each converted once and the 0 dB SACD tone twice. On an x86_64 CI runner the analysis took 4.6 s at DSD512 and 7.5 s at DSD1024 and the reference modulator 25.3 s and 50.3 s (table above); the five-rate run took 117 s.
- **Full form:** `--form full --rates 64 128 256 512 1024` for the validation before a release. It adds nine signals, among them a 20 s hold and a 16 s multitone. On an x86_64 CI runner the five-rate run took 689.5 s with a peak of 2021 MiB (table above), so it belongs in the release validation, not in a gate.
- **Disk:** the modulator's output files are deleted one by one as they are analysed, so the gate needs room for one file at a time. The longest gate signal is 2.7 s: 29 MiB at DSD1024; the 20 s hold of the full form is 215 MiB.
- **A DSD-to-DSD converter:** add `--source` with the rate it reads, such as `dsd64`.
- **Needs:** the `audioproof` program and the converter, nothing else.
- **Time limit:** a converter that takes longer than an hour for one file is stopped, and that signal fails. For a CI step this is long: set it with `--timeout SECONDS`.

This check is absolute: it compares a build with fixed limits. It does not replace `audioproof gate`, which compares a build with the previous release.

## The same bits on two machines

A modulator that is deterministic gives the same bits on x86-64 and on aarch64 when its arithmetic does not depend on the processor. To check it, run the gate on both machines with the same input files and compare the two results:

<!-- docs-run: skip="needs a modulator and two machines" -->
```sh
audioproof modcheck --command "MODULATOR {input} {output} --rate {rate}" --stimuli stimuli -o x86
audioproof modcheck --compare x86/modcheck.json arm/modcheck.json
```

Both results must come from a version that has `--compare`: older ones do not say what the input was.

The first run writes the input files into `stimuli/`; carry that folder to the second machine and give it to the same command there, with `-o arm`. A kept WAV file that is not the signal of the run is refused; of a kept DSD file only the size and the format (rate, channels, length) are checked. A command that changes its input file is an error.

What is compared is the SHA-256 of the bits of both channels, not of the file, so a header field cannot hide or cause a difference. The exit status of `--compare`:

| Status | Meaning |
|---|---|
| 0 | Every output is bit for bit the same |
| 1 | At least one output differs for the same input |
| 2 | No difference found, but not everything could be compared: the inputs differ, a signal has no output in one or both results (the converter failed), or a signal or rate is in one result only. Also a file that is not a result, or an option that has no effect with `--compare` |

Every signal that is not the same is named in a line of its own.

`--reference` can be compared the same way, without `--stimuli`: the built-in modulator reads no file, and the result holds the hash of the samples it was given. Two machines whose mathematics library rounds a sine differently have different samples there, and `--compare` then says that the inputs differ.

**The built-in modulator itself does not give the same bits on x86-64 and aarch64.** Its Fourier transform uses other instructions on each processor and rounds differently in the last digit, and a modulator turns that into another bit stream. Compared on 2026-12-24 with the same input at DSD64 to DSD1024: 45 of 50 outputs differ, only silence is the same. All 155 rows of the verdict pass or fail alike on both machines; the largest difference is 1.6 dB, in the intermodulation at DSD64, a figure at the level of the noise. So compare a device's results with a `--reference` run from the same machine.

## File sizes, time and memory

Plain DSD is one bit per sample and channel:

| Rate | Stereo, per minute | Gate form, all files of one rate |
|---|---:|---:|
| DSD64 | 40.4 MiB | 14 MiB |
| DSD256 | 161.5 MiB | |
| DSD512 | 323.0 MiB | 111 MiB |
| DSD1024 | 646.0 MiB | 223 MiB |

That is why the gate uses generated signals of a second or two and never a music file: a five-minute stereo track is 3.2 GiB at DSD1024.

The last column is the 21 seconds of stereo DSD a modulator writes for one rate in the gate form (the ten signals, one of them twice); the files are deleted one at a time. Memory: the files are read in ranges and only the analysed stretch is decoded, so the largest array is the bits of one stretch (one byte per bit while it is analysed: 38 MiB for a tone window at DSD1024, about 420 MiB for the multitone of the full form). The run time is stored in the result (`seconds`, and `timing_s` per rate), and `--stats` prints it with the peak memory; for the gate form on five rates the peak was 662 MiB (table above).

## What the kit could and could not do before

Checked for this page, at 22.5792, 45.1584, 24.576 and 49.152 MHz:

| Part | State | Evidence |
|---|---|---|
| DSF and DFF readers and writers, DSF to DFF conversion | Worked: the rate is a header number | tests of the Python version |
| Reference decoder | Worked: whole stages to 352.8 and 44.1 kHz (384 and 48 kHz in the 48 kHz family) | tests of the Python version |
| Reference modulator | Runs at these rates with the DSD256 designs (order 7 and below); from a 48 kHz-family input for the 48 kHz family | The slow test of the Python version at DSD512 |
| Reading a long file | Worked in ranges (`DsdFile`); the whole-file reader needs one byte of memory per bit | This page, memory |
| `audioproof run` on a class B device at these rates | Not usable as a gate: its profiles are sized for DSD64 (a 60 s hold is 2.7 GiB of bits at DSD1024), it has no limits, no noise figure to 50 or 100 kHz, nothing above 192 kHz, no idle-tone, DC-input or determinism test | `modcheck` is the answer |
| Spectrum up to half the DSD rate | Did not exist | `out_of_band` in the result |

## What is not covered

- **Hearing.** As everywhere in the kit, the figures are measurements.
- **Crosstalk.** Both channels carry the same signal; a modulator that mixes its channels is seen by `audioproof run` (class B), not here.
- **Music.** The signals are synthetic.
- **A DSD source above DSD256**, and a PCM source of more than one rate in one run.
- **The multitone in the 48 kHz family** (its period is a whole number of samples on the 44.1 kHz grid only).
- **Recovery time** is read at one point, 0.5 s after the burst, not as a curve.
- **Repeatability** of these figures has not been measured as an ensemble; a figure close to its limit should be read with that in mind.

## See also

- [The gate](options.md#the-gate), which compares a build with the previous release
- [Command line options](options.md)
- [Accuracy](accuracy.md) and [methodology limits](methodology-limits.md)
- The design of the reference modulator and decoder: `docs/design.md` at commit `9bf11baa8789`, a page of the Python version

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

[audioproof](../README.md) › [Documentation](README.md) › Comparison with SoX and ffmpeg

# Comparison with SoX and ffmpeg

The same files read by audioproof, SoX and ffmpeg, with every difference, also where audioproof is the one that is off. SoX and ffmpeg share no code with audioproof: each uses its own filters and its own level meter.

Made on 2026-12-30 with the code after audioproof 0.4.0, SoX 14.4.2 and ffmpeg 8.1.4.

## The result

- **Pure tones and an offset:** all three give the known answer within 0.001 dB, down to harmonics at -140 dB.
- **White noise:** all three are within 0.035 dB of the known answer. Part of that is chance.
- **Through a notch, and with CCIR-RMS weighting:** all are within 0.01 dB and 0.042 dB of the known answer. SoX has no such weighting.
- **Two tones, and crosstalk:** all three give the known answer within 0.002 dB, down to products at -116 dB.
- **The built-in chain:** the three agree within 0.06 dB.
- **Loudness and true peak:** audioproof and ffmpeg are within 0.021 of the known answer, in LU and dB.
- **One short record is less exact.** A report takes THD+N from one record of 0.74 s. For a tone at -60 dB SACD through the built-in chain, such a record is up to 0.43 dB off.

## Signals with a known answer

The last three columns are the reading minus the known answer, in dB. THD+N is against the tone, levels are dBFS, and an offset of 1 is 0 dB.

| File | Reading | Known answer, dB | audioproof | SoX | ffmpeg |
|---|---|---:|---:|---:|---:|
| tone -6 dBFS, harmonics -100 and -106 dB | tone level | -6.000 | +0.000 | +0.000 | -0.000 |
| tone -6 dBFS, harmonics -100 and -106 dB | THD+N | -99.027 | +0.000 | -0.000 | -0.001 |
| tone -6 dBFS, harmonics -100 and -106 dB | THD+N, notch | -99.420 | -0.000 | +0.001 | +0.001 |
| tone -6 dBFS, harmonics -120 and -126 dB | tone level | -6.000 | +0.000 | +0.000 | -0.000 |
| tone -6 dBFS, harmonics -120 and -126 dB | THD+N | -119.027 | +0.000 | -0.000 | -0.001 |
| tone -6 dBFS, harmonics -120 and -126 dB | THD+N, notch | -119.420 | -0.000 | +0.001 | +0.001 |
| tone -6 dBFS, harmonics -140 and -146 dB | tone level | -6.000 | +0.000 | +0.000 | -0.000 |
| tone -6 dBFS, harmonics -140 and -146 dB | THD+N | -139.027 | +0.000 | -0.000 | -0.001 |
| tone -6 dBFS, harmonics -140 and -146 dB | THD+N, notch | -139.420 | -0.000 | +0.002 | +0.001 |
| tone -60 dBFS, harmonics -90 and -96 dB | tone level | -60.000 | +0.000 | +0.000 | -0.000 |
| tone -60 dBFS, harmonics -90 and -96 dB | THD+N | -89.027 | +0.000 | +0.000 | -0.001 |
| tone -60 dBFS, harmonics -90 and -96 dB | THD+N, notch | -89.420 | -0.000 | +0.001 | +0.001 |
| tone -6 dBFS and white noise | tone level | -6.000 | -0.000 | -0.000 | -0.000 |
| tone -6 dBFS and white noise | THD+N | -114.428 | -0.008 | -0.025 | -0.014 |
| tone -6 dBFS and white noise | THD+N, notch | -114.236 | -0.006 | +0.010 | -0.006 |
| tone -60 dBFS and white noise | noise beside the tone, CCIR-RMS | -98.804 | +0.024 | - | +0.008 |
| white noise, rms 1e-4 | level, no filter | -76.990 | +0.005 | +0.003 | +0.003 |
| white noise, rms 1e-4 | noise, 20 Hz to 20 kHz | -80.428 | -0.007 | -0.003 | -0.001 |
| white noise, rms 1e-4 | noise, 20 to 40 kHz | -80.424 | +0.009 | +0.001 | +0.002 |
| white noise, rms 1e-4 | noise, CCIR-RMS | -78.726 | -0.019 | - | -0.039 |
| white noise, rms 3e-6 | level, no filter | -107.447 | +0.003 | -0.003 | -0.003 |
| white noise, rms 3e-6 | noise, 20 Hz to 20 kHz | -110.886 | +0.016 | +0.024 | +0.027 |
| white noise, rms 3e-6 | noise, 20 to 40 kHz | -110.881 | -0.008 | -0.035 | -0.034 |
| white noise, rms 3e-6 | noise, CCIR-RMS | -109.184 | +0.042 | - | +0.026 |
| white noise, rms 1e-7 | level, no filter | -136.990 | -0.006 | -0.005 | -0.005 |
| white noise, rms 1e-7 | noise, 20 Hz to 20 kHz | -140.428 | -0.009 | -0.005 | -0.004 |
| white noise, rms 1e-7 | noise, 20 to 40 kHz | -140.424 | +0.001 | -0.021 | -0.022 |
| white noise, rms 1e-7 | noise, CCIR-RMS | -138.726 | -0.012 | - | -0.026 |
| 18 and 20 kHz, products -80 and -86 dB | difference-frequency distortion | -79.027 | +0.000 | +0.000 | -0.000 |
| 18 and 20 kHz, products -110 and -116 dB | difference-frequency distortion | -109.027 | +0.000 | -0.000 | -0.000 |
| 41 and 7993 Hz, sidebands -80 and -86 dB | modulation distortion | -79.027 | +0.000 | -0.001 | -0.001 |
| 41 and 7993 Hz, sidebands -110 and -116 dB | modulation distortion | -109.027 | +0.000 | +0.001 | +0.002 |
| offset 0.001 under a tone | offset | -60.000 | -0.000 | +0.000 | +0.000 |
| 997 Hz, -100 dB of it in the other channel | crosstalk | -100.000 | -0.000 | -0.000 | -0.000 |

- **Noise has a part of chance.** The known answer is that of endless noise. The power of 5.9 s of it varies by 0.013 dB (one standard deviation).
- **THD+N, notch** is [the reading of `resampler` and `pcm-stage` through filters](options.md#thdn-dynamic-range-and-idle-noise-through-filters): a notch with a Q of 2, and a low-pass that falls from 20 to 24 kHz. ffmpeg's low-pass is steep, so it is set to 21 653 Hz, where it lets the same noise through.
- **Two tones:** the two products together, against the tone at 18 kHz or 7993 Hz, as in the IMD line of `resampler` and `pcm-stage`. The sidebands beat 82 times a second, so they are read over whole seconds, which hold whole beats: 5 s by SoX and ffmpeg, 4 s by audioproof, whose low-pass needs the rest.
- **CCIR-RMS:** ffmpeg gets the curve as the table of ITU-R BS.468-4, which is rounded to 0.1 dB. audioproof calculates it from the formula of the network.
- **SoX reads the band of 20 to 40 kHz slightly low.** Its filters need 150 Hz at each end of the band. By calculation that takes about 0.01 dB of white noise.
- **audioproof differs from the other two by up to 0.03 dB in noise.** Its window counts some parts of the stretch more than others. SoX and ffmpeg count every sample the same.

## The built-in chain

A 1 kHz tone through the built-in modulator to DSD64 and through the built-in decoder to 88.2 kHz. There is no known answer, so the last two columns are the difference from audioproof.

| File | Reading | audioproof, dB | SoX | ffmpeg |
|---|---|---:|---:|---:|
| built-in chain, DSD64, 0 dB SACD | tone level | -6.021 | -0.000 | -0.000 |
| built-in chain, DSD64, 0 dB SACD | THD+N | -146.944 | -0.023 | -0.002 |
| built-in chain, DSD64, 0 dB SACD | noise, 20 to 40 kHz | -67.091 | -0.013 | -0.009 |
| built-in chain, DSD64, -60 dB SACD | tone level | -66.021 | +0.000 | -0.000 |
| built-in chain, DSD64, -60 dB SACD | THD+N | -87.678 | -0.053 | -0.038 |
| built-in chain, DSD64, -60 dB SACD | noise, 20 to 40 kHz | -68.129 | +0.023 | +0.023 |

## One record, as in a report

The tables above use 5.9 s. A report takes THD+N from one record of 0.74 s, so its noise differs more from record to record. Here audioproof reads eight such records in a row. The last two columns are the difference from what SoX reads over the whole stretch.

| File | THD+N by SoX, 5.9 s, dB | lowest of 8 records | highest |
|---|---:|---:|---:|
| tone -6 dBFS and white noise | -114.453 | -0.077 | +0.019 |
| built-in chain, DSD64, 0 dB SACD | -146.967 | -0.052 | +0.272 |
| built-in chain, DSD64, -60 dB SACD | -87.731 | -0.376 | +0.429 |

Compare two THD+N figures near the noise only when they differ by more than this, or measure with [`--repeat 8`](options.md#repeatability-intervals).

## Loudness and true peak

The signals of [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf) and [EBU Tech 3342](https://tech.ebu.ch/docs/tech/tech3342.pdf), and white noise, as stereo files at 48 kHz. audioproof reads them as in `audioproof dr`, ffmpeg with its filter `ebur128`. SoX has no loudness meter. The last two columns are the reading minus the known answer.

| File | Reading | Known answer | audioproof | ffmpeg |
|---|---|---:|---:|---:|
| Tech 3341, 1 | loudness, LUFS | -23.000 | +0.010 | +0.000 |
| Tech 3341, 2 | loudness, LUFS | -33.000 | +0.010 | +0.000 |
| Tech 3341, 3 | loudness, LUFS | -23.000 | -0.010 | -0.021 |
| Tech 3341, 4 | loudness, LUFS | -23.000 | -0.010 | -0.021 |
| Tech 3341, 5 | loudness, LUFS | -23.000 | +0.020 | +0.015 |
| Tech 3342, 1 | loudness range, LU | 10.000 | +0.000 | +0.000 |
| Tech 3342, 2 | loudness range, LU | 5.000 | +0.000 | +0.000 |
| Tech 3342, 3 | loudness range, LU | 20.000 | +0.000 | +0.000 |
| Tech 3342, 4 | loudness range, LU | 15.000 | +0.000 | +0.000 |
| Tech 3341, 15 | true peak, dBTP | -6.000 | -0.020 | -0.021 |
| Tech 3341, 16 | true peak, dBTP | -6.000 | -0.010 | -0.021 |
| Tech 3341, 17 | true peak, dBTP | -6.000 | -0.010 | -0.021 |
| Tech 3341, 18 | true peak, dBTP | -6.000 | -0.010 | -0.021 |
| Tech 3341, 19 | true peak, dBTP | 3.000 | +0.000 | -0.016 |
| white noise, rms 0.05 | loudness, LUFS | -19.873 | +0.003 | -0.002 |

- **audioproof gives two decimals**, so 0.005 of each difference can be rounding.
- **The known peaks are rounded in the document.** The amplitudes it names, 0.50 and 1.41, are -6.02 and +2.98 dB.

## How each program reads

All read the same samples of the same 64-bit WAV file at 88.2 kHz: 5.9 s, starting 5 s into the file.

| Program | Band | Tone taken out | Level |
|---|---|---|---|
| audioproof | lines of a spectrum | 21 lines round the tone | sum of the lines |
| SoX | `sinc` | `sinc`, 60 Hz wide, twice | `stat` |
| ffmpeg | `asubcut` and `firequalizer` | `bandreject`, 20 Hz wide | `astats` |

For the readings through a notch, audioproof uses its own low-pass, notch and weighting, SoX `sinc` and `bandreject`, and ffmpeg `bandreject` and `firequalizer`. For two tones and for crosstalk, audioproof reads single lines or fits a sine; the other two use the same filters as above.

Two traps for your own comparison:

- **ffmpeg's `asupercut` is not steep enough for decoded DSD.** With it as the 20 kHz limit, THD+N of the chain read 3.4 dB too high, because noise above 20 kHz came through.
- **SoX's `stats` shows two decimals only.** `stat -s 2.147483648` gives the same level in billionths of full scale.

## Repeat it

<!-- docs-run: skip="needs a Rust toolchain, a C compiler and large downloads" -->
```sh
sh scripts/compare-tools.sh
```

It downloads the source of both programs, checks the SHA-256, builds them, and prints the tables. It ends with status 1 when a difference is above its limit:

| What | Limit |
|---|---:|
| tones, offset and crosstalk | 0.002 dB |
| files with white noise | 0.05 dB |
| CCIR-RMS weighting | 0.1 dB |
| the chain | 0.1 dB |
| one record of 0.74 s | 0.6 dB |
| loudness | 0.05 LU |
| loudness range | 0.1 LU |
| true peak | 0.1 dB |

It runs once a week, and with every change to the analysers ([continuous integration](../CONTRIBUTING.md#checks)).

## What it does not show

- **Other figures.** Intermodulation of class A, B and C, jitter, A-weighting and the filter figures are not compared here. [Known answers](known-answers.md) has their tests.
- **A professional analyser.** None has read these files.

## See also

- [Known answers](known-answers.md)
- [Accuracy](accuracy.md): what the figures refer to, their floor, and their limits.
- [Sources and credit](accuracy.md#sources-and-credit)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

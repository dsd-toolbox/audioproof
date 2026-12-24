[audioproof](../README.md) › [Documentation](README.md) › Reference tools

# Reference tools

audioproof compares its results with a few third-party tools, each run as a black box. This page says what they are, in which version they were used, and what to know when you use them.

> The figures, commands and file names on this page belong to the Python version 0.1.x, which was the reference for the Rust version. The Rust version is held against its recorded results ([tests](../crates/audioproof/tests/parity_quick.rs)). The files it names are in the history of this repository, at commit `9bf11baa8789`.

## The tools

| Tool | What it is for | Licence | Source |
|---|---|---|---|
| SoX-DSD | PCM to DSD with the `sdm` and `clans` modulators, and DSD to PCM | GPL-2.0-or-later | [mansr/sox](https://github.com/mansr/sox), commit `0be259eaa9ce3f3fa587a3ef0cf2c0b9c73167a2` |
| sacd_extract | SACD image to DSF or DSDIFF, the usual extraction reference | GPL-2.0-or-later | [sacd-ripper](https://github.com/sacd-ripper/sacd-ripper), tag `0.3.9.3` (commit `a3d981c935c3224217e2842cd492f9351106c81e`) |
| ffmpeg | Extra DSD to PCM decoder | LGPL-2.1-or-later | Fedora 43 `ffmpeg-free` 7.1.5 |
| SoX (stock) | Resampling and level references | GPL-2.0-or-later | Fedora 43 `sox` 14.4.2 |

Credit: SoX-DSD is Måns Rullgård's DSD work on top of SoX by Chris Bagwell, Lance Norskog and the SoX contributors. It is the tool used for DSD upconversion in many published listening comparisons. sacd_extract comes from the sacd-ripper project, and its 0.3.9.3 release is the enhanced client by euflo. FFmpeg is by the FFmpeg developers.

audioproof never copies code from these tools. Each tool is built in its own container and run as a separate program, so the GPL applies to the tool and not to audioproof. sacd_extract is also a clean-room boundary: its build system is run unchanged and its source is not read.

## What to know

- Fedora's `ffmpeg-free` has only the interleaved DSD decoders (`dsd_lsbf`, `dsd_msbf`). It cannot decode DSF, which is planar: feed it DSDIFF (`.dff`) files, or decode DSF with SoX-DSD.
- SoX-DSD scales its DSD output down by half, which leaves headroom for the modulator. Compare its files at -6 dB, or apply `gain 6.02` after decoding.
- sacd_extract 0.3.9.3 does not compile with GCC 15 under default flags, because newer compilers treat pointer-type mismatches as errors.

The container files that built these versions went with the Python version. They are at commit `9bf11baa8789`, in `containers/`, with the wrapper `tools/reftool.sh`.

## The FLAC reference image

`containers/audio-verify` is current. It builds an image with what a check of a FLAC decoder needs:

| Part | Version | Licence |
|---|---|---|
| `flac` and `metaflac`, the reference programs | [xiph/flac](https://github.com/xiph/flac) 1.5.0 | BSD-3-Clause (library), GPL-2.0-or-later (programs) |
| FLAC decoder testbench of the IETF CELLAR working group: 64 common, 11 uncommon and 11 faulty FLAC files | [flac-test-files](https://github.com/ietf-wg-cellar/flac-test-files), commit `aa7b0c6cf32994c106ae517a08134c28a96ff5b2` | CC0 1.0 |

The build stops when a download or one corpus file differs from its recorded SHA-256, when a file is missing or added, when the licence file is not CC0 1.0, or when `flac` does not decode all 64 common files.

<!-- docs-run: skip="needs a container engine and large downloads" -->
```sh
podman build -t audio-verify-flac -f containers/audio-verify/Containerfile containers/audio-verify
sh containers/audio-verify/check-image.sh podman audio-verify-flac
```

Without a container engine, `sh containers/audio-verify/build-reference.sh FOLDER` puts the same programs and files into an empty folder.

From the release after 0.3.0 on, each release also publishes the image for Linux on x86-64 as `ghcr.io/dsd-toolbox/audio-verify-flac`. Its tag is the version of audioproof, and there is no `latest`. This takes the 64 common files out of it, for [`--corpus`](audio-verify/README.md):

<!-- docs-run: skip="needs a container engine and a published image" -->
```sh
docker create --name audio-verify-flac ghcr.io/dsd-toolbox/audio-verify-flac:VERSION
docker cp audio-verify-flac:/opt/corpus/flac-test-files/subset corpus
docker rm audio-verify-flac
```

`gh attestation verify oci://ghcr.io/dsd-toolbox/audio-verify-flac:VERSION --repo dsd-toolbox/audioproof` checks where it was built. The source of the GPL programs is in the image, in `/opt/flac/share/source`.

## A check with a tone

Tone test: a 5 s, 1 kHz, 24-bit, 96 kHz mono sine at -6 dBFS peak (RMS -9.01 dBFS), converted to DSD64 and back to 96 kHz PCM, measured over the middle 80 % with a Hann-windowed FFT. Run on 2026-11-23 with rootless Podman on a Ryzen AI Max+ 395 (not an isolated timing run, so treat times as indicative).

| Path | Frequency (Hz) | RMS (dBFS) | Encode (s) | Decode (s) |
|---|---:|---:|---:|---:|
| SoX-DSD `sdm-8`, decoded by SoX-DSD | 1000.000 | -15.03 | 23.3 | 0.8 |
| SoX-DSD `sdm-8`, decoded by ffmpeg (DSDIFF) | 1000.000 | -15.03 | 27.0 | 0.8 |
| SoX-DSD `clans-8`, decoded by SoX-DSD | 1000.000 | -15.03 | 27.5 | 0.7 |
| SoX-DSD `clans-8`, decoded by ffmpeg (DSDIFF) | 1000.000 | -15.03 | 28.9 | 0.9 |

The frequency is exact. The level is 6.02 dB below the input in every path, and both decoders agree. SoX-DSD scales its DSD output down by half, which leaves headroom for the modulator, so compare its files at -6 dB or apply `gain 6.02` after decoding. The `sdm-8` run reports `failed to converge` 121 times, `clans-8` 5 times; these are the modulator's own warnings, not errors.

sacd_extract was checked on a synthetic SACD image with stereo and multichannel areas: `-P` prints the disc information and `-2 -s` writes one DSF per track.

## See also

- [Documentation index](README.md)
- [mansr/sox](https://github.com/mansr/sox)
- [sacd-ripper](https://github.com/sacd-ripper/sacd-ripper)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

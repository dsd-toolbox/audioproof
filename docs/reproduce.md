[dsd-measure](../README.md) › [Documentation](README.md) › Reproduce a number

# Reproduce a number

What it takes to get a published figure again, and what is checked for you.

## What is pinned

- **Python dependencies.** `requirements.lock` holds NumPy, SciPy, matplotlib and their dependencies with the SHA-256 of every wheel, for Python 3.11 and newer on every platform. Install with `pip install --require-hashes -r requirements.lock` and then `pip install --no-deps .`. The build of dsd-measure itself downloads its build backend (setuptools 77 or newer) without a pin or hash; that one download is not locked.
- **The base image.** `containers/dsd-measure/Containerfile` starts from a Fedora 43 image named by digest and installs from the lock. A published comparison names the digest of the image it ran in.
- **The test signals.** `stimuli.sha256` lists the SHA-256 of every file of the quick profile's signal set (the WAV files that go to a class B device and the DSF files the reference modulator makes for a class A device), with the versions and the machine that made it.

## What is checked

`dsd-measure stimuli --check stimuli.sha256` makes the signals again and compares. Two rules, because the two kinds of signal are different:

- **PCM signals** (sines, noise, two-tone and multitone signals from fixed seeds) must be identical on every machine. A difference is a failure.
- **DSD signals** are the bitstream of the reference modulator, which is chaotic: one part in 10^14 at its input writes another stream with the same statistics ([Accuracy](accuracy.md#repeatability)). Another SciPy, compiler or CPU may write other bits. A difference is reported, and fails the check only with `--strict-dsd`. It means that the figures of a class A device that are read near the floor are another draw from the same distribution, within the repeatability, not that they are wrong.

The CI workflow `stimuli` (on a release tag, nightly and by hand) runs the check on Linux x86-64 and macOS with Python 3.11 and 3.13 and writes which signals differ into the job summary. Until a platform has been run, "the same signals on any machine" is not claimed for it.

## What the check found

The table was made with Python 3.15, NumPy 2.5.5 and SciPy 1.18.1 on one x86-64 machine (36 PCM and 40 DSD files). Checked 2026-11-24:

| Where | PCM files | DSD files |
|---|---|---|
| The same machine again (cache off) | 36 of 36 identical | 40 of 40 identical |
| The pinned image (Fedora 43, Python 3.14.10, same NumPy and SciPy) | 36 of 36 identical | 40 of 40 identical |
| A second x86-64 machine, Python 3.14.10, locked versions (NumPy 2.5.5, SciPy 1.18.1) | 36 of 36 identical | 40 of 40 identical |
| The same second machine, Python 3.11, locked versions for 3.11 (NumPy 2.4.6, SciPy 1.17.1) | 36 of 36 identical | 2 of 40 identical |

So the PCM signals are the same everywhere checked, and the reference modulator's bitstream is the same for the same NumPy and SciPy and different for another pair of versions, as its chaos predicts. The lock keeps the versions that make the bits; a figure made on other versions is another draw from the same distribution and is compared with the [repeatability](accuracy.md#repeatability), not with a byte. macOS is checked by the `stimuli` workflow when it first runs; it is not claimed before. No ARM machine has been tested, so nothing is claimed for ARM. The [ARM test plan](arm-test-plan.md) says what will be tested.

## Reproduce

<!-- docs-run: skip="builds a container image with Podman" -->
```sh
podman build -f containers/dsd-measure/Containerfile -t dsd-measure:local .
podman run --rm dsd-measure:local stimuli --check /opt/dsd-measure/stimuli.sha256
```

The competitor tools are pinned in their own images ([Reference tools](reference-tools.md)). Keeping every device's output files with `workdir` in the suite keeps the audio that a published figure was read from; without it the files are deleted after analysis.

## Limits

The image digest of a rebuilt image changes with the build date; what is pinned is its inputs. Hashes of device outputs are in `provenance.json`; the outputs themselves are only kept if you ask. The image's `gcc`, `python3` and `python3-devel` come from dnf and are not version-pinned. This page does not claim that any figure is the same on any machine.

## See also

- [Methodology limits](methodology-limits.md)
- [Accuracy](accuracy.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

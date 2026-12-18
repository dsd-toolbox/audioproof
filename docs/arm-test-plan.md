[dsd-measure](../README.md) › [Documentation](README.md) › ARM (aarch64 Linux) test plan

# ARM (aarch64 Linux) test plan

What is tested on 64-bit ARM Linux, where, and what is not. Status (18 Dec 2026): ARM is restored on real ARM hardware only (the lab runner, labels `lab-arm64` and `lab-arm64-fuse`; owner order of 18 Dec 2026, no emulation, no nightly schedule). **No result is claimed here until a leg has run green on it; the run times are recorded here when measured.** The legs below exist in `.forgejo/workflows/arm64.yml` and are skipped, with a notice, until the lab has a runner for them. This page claims no result.

## What is published for ARM

| Artifact | What it is on aarch64 | Proved on aarch64 Linux so far | Proved by the legs below |
|---|---|---|---|
| `pipx install git+https://github.com/dsd-toolbox/dsd-measure@TAG` | Python code, NumPy and SciPy from their aarch64 wheels, and the C modulator `csrc/dsm.c` built on first use by the system `cc` (`-O2 -ffp-contract=off`, no `-march`, no intrinsics) | no | install from the lock, the signals, the tests, the full report, SIMD against scalar |
| `containers/dsd-measure/Containerfile` (Fedora 43 base, pinned by digest, built by the user) | the same install in an image; the pinned digest has not been checked for an aarch64 variant | no | the same steps in a Fedora 43 container (not the digest-pinned image: see limits) |
| Reference tool images (`containers/sox-dsd`, `sacd-extract`, `ffmpeg-sox`) | built from source; no ARM build has been tried | no | not covered |
| macOS on Apple Silicon | arm64, but macOS, not Linux | the `stimuli` workflow on GitHub's macOS runner (signals only) | not covered here |

Until now only x86-64 Linux has been tested on GitHub's and the lab's runners.

## Product rule: ARM must equal x86-64

- **PCM test signals** (sines, noise, multitones from fixed seeds): byte-identical to `stimuli.sha256`. Any difference fails.
- **DSD test signals**: the reference modulator is chaotic, so another CPU may write other bits ([Reproduce a number](reproduce.md)). A difference is reported, not failed. This is why the figures below are compared with the repeatability and not byte for byte.
- **Figures**: `dsd-measure gate` of the committed x86-64 reference-chain reports (`examples/reference-chain`) against the ARM report of the same suite, full profile. The tolerance is the gate's: three standard deviations of the repeatability ([Accuracy](accuracy.md#repeatability)), and no figure may be worse or missing. The analytic tolerances of [Accuracy](accuracy.md) apply to the whole test suite on ARM unchanged (0.002 dB for levels, 0.15 dB for distortion and noise).
- **SIMD against scalar**: the C modulator and its pure-Python scalar twin (`use_c=False`) must write identical bits for the same input (no tolerance); and the fast analysis tests run again with NumPy's optional CPU features and OpenBLAS's core switched down to the generic one (`NPY_DISABLE_CPU_FEATURES`, `OPENBLAS_CORETYPE`), against the same tolerances.

## The plan

One slot, 6 cores and 7 GiB: the legs run one at a time. "Needs" is what must exist before the leg can run; the legs are written now and skip until then.

| Leg | Where | When | Blocks a release | Needs |
|---|---|---|---|---|
| `arm-pr`: lock install, signals check, fast tests, SIMD against scalar, on Fedora 43 (glibc 2.42, Python 3.14) | container on the board | by hand (the gate leg follows after 0.1.4) | no: ARM follows the other platforms (owner, 11 Dec 2026) | runner `lab-arm64` with a container engine (the jobs use `container:` images; the engine is the one the runner's own container backend uses, Docker-compatible socket or rootless Podman for the runner's account), outbound HTTPS to registry.fedoraproject.org, docker.io and quay.io (images are pulled at run time; if the host cannot reach them, mirror the images into the lab registry and change the `image:` lines), repository variable `LAB_ARM64=yes` |
| `arm-wide`, first row: as above plus the slow tests and the full reference-chain report against the x86-64 one | container on the board | by hand (the gate leg follows after 0.1.4) | no, for the same reason | same |
| `arm-wide`, other rows: Debian 12 (glibc 2.36, Python 3.11), Debian 13 (Python 3.13), Ubuntu 24.04 (Python 3.12), CentOS Stream 10 (Python 3.12): lock install, signals, fast tests | containers on the board | by hand | no (reported) | same |
| Kernels 5.14 to 7.3 under KVM (the board's guest images) | VM, one at a time, 2 GiB | not planned as a leg | no | a guest image with Python and a compiler, and a way to start it from a job; the tests do not depend on the kernel, so this is the last item |
| Bare board, RHEL 9.8 | host | by hand once | no | none |

The full leg also runs the DSD512 and DSD1024 modulator check on the reference modulator ([High rates](high-rates.md), gate form at five rates): about 2 minutes more and 0.7 GiB of memory at its peak on x86-64 (not yet measured on the board). Its folder is not kept; only the sha256 of `modcheck.json` is printed.

## Not covered

- **musl** (Alpine) and other userlands not in the table: the lock has no checked musl wheels. Not tried.
- **UBI and RHEL userlands with Python older than 3.11**: not supported by the product.
- **FUSE**: the product mounts nothing, so `lab-arm64-fuse` is not used.
- **The digest-pinned Fedora image** of the Containerfile and the reference tool images on ARM.
- **Real converters**: no device under test is attached to the board.
- **macOS on ARM and Windows on ARM.**
- **Performance**: run times on the board are logged, not compared, and no speed claim is made for ARM.
- Everything above, and the whole table, until the first run is linked from the pull request that made this page.

## Open points until the first runs

- **Container jobs on the board.** The legs use `container:` images. If the runner's backend cannot run them, the legs fail; they are not required checks, so no merge waits for them. The first run shows whether it works.
- **No runner while `LAB_ARM64` is `yes`.** A queued job has no timeout, so a leg stays pending while the runner is down. Unset `LAB_ARM64` for that time; the notice job then says the legs were skipped.
- **Node.js on Debian 12.** The `arm-wide` row for Debian 12 installs `nodejs` from the distribution (18.x) to run `actions/checkout@v4`. Not verified: the first nightly run shows whether the checkout step works there. If it fails, that row is the cause, not the code.

## See also

- [Release test plan](release-test-plan.md)
- [Lab CI](lab-ci.md)
- [Reproduce a number](reproduce.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

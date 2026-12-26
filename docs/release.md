[audioproof](../README.md) › [Documentation](README.md) › Release

# Release

How an audioproof release is made and checked.

## Before the tag

A release candidate tag, for example `v0.2.0-rc1`, starts the release gate. The final tag is made by rule on exactly the same commit, and only when the gate and the checks on GitHub are green there. The gate runs:

1. **One version everywhere:** in `Cargo.toml`, `audioproof --version`, the top section of [the changelog](../CHANGELOG.md) and the tag. Both packages build. The program has [the same bytes](#build-a-release-file-again) when it is built in another folder, under another home folder.
2. **Every test** in a release build, and the library without the command line. That includes the limits for program size, number of dependencies and peak memory, and the quick profile against recorded results for class A, B and C.
3. **The full profile** of the built-in decoder and modulator, with the rate table at DSD128 and DSD256, against the stored results of 0.1.4.
4. **Five minutes of fuzzing** for each file reader.
5. **The documentation:** page layout, links, facts and the markers of the command blocks.

**Projects that use audioproof are told and asked.** With the release candidate, an issue "How to prepare for X.Y.Z" says what changes and which commit to test. The projects that are known to use audioproof run their tests with it and answer there. The projects that are known are our own, so this is a test and not a waiting period: the final tag waits for their results and names no time for answers from others. The release is published as soon as its draft is checked. A fault that somebody reports later goes into the next version.

For that, the changelog section has to say what they need: new and changed functions and options, new error codes and exit statuses, changed defaults, a new analysis version, and what does **not** change. An entry that breaks a caller starts with "**Breaking".

The checks on GitHub cover Linux on x86-64 and ARM, and Windows; macOS runs every night. Class C is not in the full profile, because no correct older result of it exists: the quick profile holds it against class A in the audio band, and one test against a calculated tone.

## The files

The final tag starts `release.yml` on GitHub. It runs the whole test suite on each system, builds the program there, and makes a **draft** release with:

- one archive each for Linux x86-64, Linux ARM (both glibc 2.34 or newer) and Windows x86-64; the Windows program is not signed. Each has the licence texts of the Rust crates in the program
- a software bill of materials for each archive, `NAME.cdx.json` (CycloneDX 1.6), in releases after 0.4.0: every Rust crate with its version, licence and checksum, which crate needs which, the SHA-256 of the program, and the version of the compiler
- `SHA256SUMS` for all of them, and build provenance: `gh attestation verify FILE --repo dsd-toolbox/audioproof`. With `--predicate-type https://cyclonedx.org/bom`, the same command shows that the archive has an attested bill of materials; the downloaded `NAME.cdx.json` itself is checked like every other file, by its sum and its provenance
- the section of this version from the changelog, and below it "Tested before release": what was run on this commit, counted from the job records

The same run builds a container image from the unpacked Linux x86-64 file, runs it on a good and a broken FLAC file, and only then pushes it to `ghcr.io/dsd-toolbox/audioproof` with the token of that run (the right to write packages exists in that one job), with build provenance. The tags are the version and `X.Y`, and `latest` only when this is the newest final release. It does so before anybody looks at the draft, and the release does not wait for it. The version tag goes first, and `X.Y` and `latest` follow after the provenance is in the registry. Re-running the jobs of a release run builds the image again and moves the version tag to a new digest; rerun only a failed `publish-image`, not the build. Base: `ubi9/ubi-micro`, pinned by digest. GitHub makes a new package private: after the first push, an owner of the organisation sets it to public once, in the settings of the package, and links it to this repository.

Look at the draft, download one file and check its sum, then publish it. macOS builds from source. Nothing is uploaded to crates.io.

A manual run of `release.yml` is a dry run: the same tests, files and image, and no release; nothing is pushed.

## Build a release file again

The Linux archives of releases after 0.4.0 can be built again, bit for bit. Two things have to be the same: the commit, and the compiler and linker. The folder, the home folder and the user do not matter.

1. Open `NAME.cdx.json` of the release. `metadata.tools` has the versions of `rust`, `gcc`, `binutils` and `glibc-devel` that made the program.
2. Start the container image that [release.yml](../.github/workflows/release.yml) names at that tag (`ubi9/ubi@sha256:...`), on the same kind of processor.
3. In the container, with the version in place of `X.Y.Z`:

<!-- docs-run: skip="needs a container and a published version" -->
```sh
dnf -y --setopt=install_weak_deps=False install rust-toolset binutils git-core tar gzip python3
rpm -q rust gcc binutils glibc-devel
git clone --depth 1 --branch vX.Y.Z https://github.com/dsd-toolbox/audioproof
cd audioproof
sh scripts/release-file.sh pack dist
sha256sum dist/*
```

If `rpm -q` shows other versions than the bill of materials, install those first, for example `dnf install gcc-VERSION`. Then compare the sums with `SHA256SUMS`. `sh scripts/repeat-release-file.sh dist` does the same comparison between two folders on one machine.

| File | Repeats |
|---|---|
| Linux x86-64 | yes; checked in the release gate and in each release run |
| Linux ARM | each release run checks it on ARM, and stops if it does not |
| Windows x86-64 | not claimed: the archive has the time of the build in it, and nobody has compared the program |
| Container image | no: it has the time of the build in it. The program in it is the one of the Linux x86-64 archive |

<!-- docs-audit:begin -->
## After the release: run the docs audit

After the release: run the docs audit. Do it once the tag, the packages and the release notes are public, and before the release is announced.

1. Run the `docs-audit` workflow from the Actions tab of the repository (Run workflow). It runs the docs lint, the link check with external URLs and the docs facts check, and fails if any of them does.
2. Open the checklist it prints: every page that mentions a version, a command-line option or a platform, to compare with the release just published. Fix each mismatch in a docs-only change, or write down why it is right.
3. Record the result in the release notes or the release checklist: the workflow run, and how many checklist items were fixed.

Every project also runs this audit each month (the `docs-monthly` workflow in the DSD Toolbox repository), so a missed audit shows up within a month.
<!-- docs-audit:end -->

## See also

- [Contributing](../CONTRIBUTING.md)
- [Changelog](../CHANGELOG.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

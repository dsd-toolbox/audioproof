# Contributing

Bug reports, new adapters and new measurements are welcome, in English.

## Report a fault

[Open an issue](https://github.com/dsd-toolbox/audioproof/issues/new) with the version (`audioproof --version`), the platform, the command, and what you expected. Attach `results.json` if there is one. A vulnerability goes to the [private form](SECURITY.md#reporting-a-vulnerability) instead.

## Propose a change

1. For anything large, open an issue first.
2. Fork the repository, make the change on a branch, and run the commands under "Set up".
3. Open a pull request against `main`. The checks of the documentation and the security analysis run there.
4. The maintainers run [all other checks](#checks) and answer in the pull request. They bring an accepted change into `main` with you as co-author, and then close the pull request.

## Set up

You need a [Rust toolchain](https://rustup.rs), 1.85 or newer.

<!-- docs-run: skip="needs a Rust toolchain; the tests run for minutes" -->
```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --release --workspace --locked
```

Use the release build: the tests analyse minutes of DSD, and the memory tests measure what a user gets.

## Rules

- Every figure has a known-answer test: a signal whose result you can state in advance.
- A change that can alter a result is named in the changelog. The comparison with the recorded reference results (`crates/audioproof/tests/parity_quick.rs`) stays green without a wider tolerance.
- A change to an option changes [docs/options.md](docs/options.md) in the same pull request; a test compares the page with the help text.
- Pages keep the layout of the existing ones: breadcrumb, one `#` title, a short lead, a See also list.
- Tools whose source you may not read are run as separate programs only.
- No host names, private addresses, local paths or personal details in files or commits. `scripts/audit-public.sh` checks this against a list of names that is kept outside the repository; without the list it fails.

## Checks

| Check | When | What it does |
|---|---|---|
| `rust-lint` | pull request, main | public-text audit (the published files also against the names only the public repository's list has), `cargo fmt`, `clippy` (also with the feature `visqol`) and `cargo doc` without warnings, `cargo deny` (licences, advisories, sources, duplicate versions) for the workspace and for `examples/flac-decoder` |
| `rust-test` | pull request | the library without the command line, then every test in a release build except those of `rust-profile` and `rust-devices`: known answers, peak memory, program size and number of crates, hostile files, cancelling |
| `rust-profile` | pull request | the two longest test files: whole measurements with converters of known faults, and the quick profile against the recorded reference results |
| `rust-devices` | pull request | the next longest test files: bad converters through every command that takes one, `compare-devices`, the decoders, the measurement floors and the look-ahead modulator |
| `rust-checked` | pull request, main | the tests of the library's rules and of the command line in a build with overflow checks; then the [audio-verify action](docs/audio-verify/README.md#as-a-github-action) on a Rust FLAC decoder, and on a command that has to fail |
| `rust-fuzz` | pull request that changes a file reader; weekly | 60 seconds of fuzzing for each reader, and 10 minutes for each once a week. It does not block the merge; read a red run before merging |
| `compare-tools` | pull request that changes the analysers or the comparison; weekly | [the same files read by audioproof, SoX and ffmpeg](docs/tool-comparison.md). It does not block the merge; read a red run before merging |
| `listener-scores` | pull request that changes the scores of `listener`; weekly | [the scores that Google and AudioLabs publish](docs/known-answers.md#how-a-sound-seems-to-a-listener), against those of `listener`. It does not block the merge; read a red run before merging |
| `workflows` | pull request, main | security audit of the GitHub workflows and check of the release page text |
| `docs` | pull request | page layout, links, facts and marked command blocks |
| `CI` on GitHub | after a merge, nightly | every test on Linux x86-64, Linux on ARM and Windows, and a build with Rust 1.85; on Linux x86-64 the library without the command line, the README quick start, licence texts, the bill of materials and the `audio-verify` action; nightly also the full profile of class A and B against the recorded results, on Linux x86-64 |
| `docs` on GitHub | GitHub pull request, after a merge, weekly | page layout, links, facts and the markers of the command blocks; weekly also external links and the marked commands themselves |
| `release` on GitHub | release tag, by hand | every test on Linux x86-64, Linux on ARM and Windows, the [release files](#the-files), a second build of the Linux files that has to give [the same bytes](#build-a-release-file-again), and the container image |
| `macOS` on GitHub | nightly | every test on macOS |
| `macOS retry` on GitHub | every two hours | starts the newest `macOS` run again if GitHub had no Mac for it, up to 10 attempts; a run whose tests failed is not repeated |
| ARM check | release candidate, by hand | `modcheck --reference` at DSD64 to DSD1024 on aarch64 hardware. It blocks nothing: a red run on a candidate opens an issue. The run keeps `modcheck.json` to [compare the bits with x86-64](docs/options.md#the-modulator-check) |
| CodeQL | GitHub pull request, tag, nightly | security analysis |

`fast-ok` is green only when `rust-lint`, `rust-test`, `rust-profile`, `rust-devices`, `rust-checked`, `workflows` and `docs` are. A new check goes into that list. The tests of peak memory and of the number of threads read `/proc`, so they run on Linux only.

### After a merge

A merge does not repeat `rust-test`, `rust-profile`, `rust-devices` and `docs`: GitHub runs their checks on the same commit, and the [release gate](#before-the-tag) runs them again before a release.

| Check | After a merge | Release gate |
|---|---|---|
| every test of `rust-test`, `rust-profile` and `rust-devices` | `CI` on GitHub | yes |
| the library without the command line | `CI` on GitHub | yes |
| program size | the limit of 6 MB, in `CI` on GitHub | the limit, and 4.8 MB for the Linux program, because the Windows one is 20 to 27 % larger |
| page layout, links, facts, markers of the command blocks | `docs` on GitHub | yes |

The 4.8 MB warning for the Linux program runs on pull requests and in the gate only, because pull requests build no Windows program.

The recorded reference results come from the last Python version, 0.1.4. No check runs Python code of this product; the scripts that made the results are in the history, at commit `9bf11baa8789`.

## Releases

### Before the tag

A release candidate tag such as `v0.4.0-rc1` starts the release gate. The final tag is made on the same commit, and only when the gate and the checks on GitHub are green there. The gate runs:

1. **One version everywhere:** `Cargo.toml`, `audioproof --version`, the top section of the [changelog](CHANGELOG.md) and the tag. Both packages build. The program has [the same bytes](#build-a-release-file-again) when it is built in another folder, under another home folder.
2. **Every test** in a release build, and the library without the command line. That includes the limits for program size, number of dependencies and peak memory, and the quick profile against recorded results for class A, B and C.
3. **The full profile** of the built-in decoder and modulator, with the rate table at DSD128 and DSD256, against the stored results of 0.1.4.
4. **Five minutes of fuzzing** for each file reader.
5. **The documentation:** page layout, links, facts and the markers of the command blocks.

**Projects that use audioproof are told and asked.** With the release candidate, an issue "How to prepare for X.Y.Z" says what changes and which commit to test. The projects that are known to use audioproof run their tests with it and answer there. Because those projects are our own, this is a test and not a waiting period: the final tag waits for their results and names no time for answers from others. The release is published as soon as its draft is checked. A fault that somebody reports later goes into the next version.

For that, the changelog section has to say what they need: new and changed functions and options, new error codes and exit statuses, changed defaults, a new analysis version, and what does **not** change. An entry that breaks a caller starts with "**Breaking".

The checks on GitHub cover Linux on x86-64 and ARM, and Windows; macOS runs every night. Class C is not in the full profile, because no correct older result of it exists: the quick profile holds it against class A in the audio band, and one test against a calculated tone.

### The files

The final tag starts `release.yml` on GitHub. It runs the whole test suite on each system, builds the program there, and makes a **draft** release with:

- one archive each for Linux x86-64, Linux ARM (both glibc 2.34 or newer) and Windows x86-64; the Windows program is not signed. Each has the licence texts of the Rust crates in the program
- a software bill of materials for each archive, `NAME.cdx.json` (CycloneDX 1.6), in releases after 0.4.0: every Rust crate with its version, licence and checksum, which crate needs which, the SHA-256 of the program, and the version of the compiler
- `SHA256SUMS` for all of them, and build provenance: `gh attestation verify FILE --repo dsd-toolbox/audioproof`. With `--predicate-type https://cyclonedx.org/bom`, the same command shows that the archive has an attested bill of materials; the downloaded `NAME.cdx.json` itself is checked like every other file, by its sum and its provenance
- the section of this version from the changelog, and below it "Tested before release": what was run on this commit, counted from the job records

The same run builds a container image from the unpacked Linux x86-64 file, runs it on a good and a broken FLAC file, and only then pushes it to `ghcr.io/dsd-toolbox/audioproof` with the token of that run (the right to write packages exists in that one job), with build provenance. The tags are the version and `X.Y`, and `latest` only when this is the newest final release. It does so before anybody looks at the draft, and the release does not wait for it. The version tag goes first, and `X.Y` and `latest` follow after the provenance is in the registry. Re-running the jobs of a release run builds the image again and moves the version tag to a new digest; rerun only a failed `publish-image`, not the build. Base: `ubi9/ubi-micro`, pinned by digest. GitHub makes a new package private: after the first push, an owner of the organisation sets it to public once, in the settings of the package, and links it to this repository.

Look at the draft, download one file and check its sum, then publish it. macOS builds from source. Nothing is uploaded to crates.io.

A manual run of `release.yml` is a dry run: the same tests, files and image, and no release; nothing is pushed.

### Build a release file again

The Linux archives of releases after 0.4.0 can be built again, bit for bit. Two things have to be the same: the commit, and the compiler and linker. The folder, the home folder and the user do not matter.

1. Open `NAME.cdx.json` of the release. `metadata.tools` has the versions of `rust`, `gcc`, `binutils` and `glibc-devel` that made the program.
2. Start the container image that [release.yml](.github/workflows/release.yml) names at that tag (`ubi9/ubi@sha256:...`), on the same kind of processor.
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

## Dependencies

- A new crate needs a reason in the pull request: what it saves, and who maintains it. [A test](crates/audioproof/tests/weight.rs) limits the number of crates in the program.
- Crates come from crates.io only. `Cargo.lock` fixes their versions and checksums, and every build uses `--locked`.
- `cargo deny` refuses other sources, licences that are not permissive, two versions of one crate, and crates with a published vulnerability: [deny.toml](deny.toml).
- Dependabot proposes updates once a week, a version at the earliest 7 days after its release: [dependabot.yml](.github/dependabot.yml).

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

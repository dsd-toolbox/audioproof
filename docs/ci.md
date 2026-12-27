[audioproof](../README.md) › [Documentation](README.md) › Continuous integration

# Continuous integration

Which check runs where, and what it proves.

| Check | When | What it does |
|---|---|---|
| `rust-lint` | pull request, main | public-text audit (the published files also against the names only the public repository's list has), `cargo fmt`, `clippy` and `cargo doc` without warnings, `cargo deny` (licences, advisories, sources, duplicate versions) for the workspace and for `examples/flac-decoder` |
| `rust-test` | pull request | the library without the command line, then every test in a release build except those of `rust-profile`: known answers, peak memory, program size and number of crates, hostile files, cancelling |
| `rust-profile` | pull request | the two longest test files: whole measurements with converters of known faults, and the quick profile against the recorded reference results |
| `rust-checked` | pull request, main | the tests of the library's rules and of the command line in a build with overflow checks; then the [`audio-verify` action](audio-verify/action.md) on a Rust FLAC decoder, and on a command that has to fail |
| `rust-fuzz` | pull request that changes a file reader; weekly | 60 seconds of fuzzing for each reader, and 10 minutes for each once a week. It does not block the merge; read a red run before merging |
| `compare-tools` | pull request that changes the analysers or the comparison; weekly | [the same files read by audioproof, SoX and ffmpeg](tool-comparison.md). It does not block the merge; read a red run before merging |
| `workflows` | pull request, main | security audit of the GitHub workflows |
| `docs` | pull request | page layout, links, facts and marked command blocks |
| `CI` on GitHub | after a merge, nightly | every test on Linux x86-64, Linux on ARM and Windows, and a build with Rust 1.85; on Linux x86-64 the library without the command line and the `audio-verify` action; nightly also the full profile of class A and B against the recorded results, on Linux x86-64 |
| `docs` on GitHub | GitHub pull request, after a merge, weekly | page layout, links, facts and the markers of the command blocks; weekly also external links and the marked commands themselves |
| `release` on GitHub | release tag, by hand | every test on Linux x86-64, Linux on ARM and Windows, the [release files](release.md#the-files), a second build of the Linux files that has to give [the same bytes](release.md#build-a-release-file-again), and the container image |
| `macOS` on GitHub | nightly | every test on macOS |
| `macOS retry` on GitHub | every two hours | starts the newest `macOS` run again if GitHub had no Mac for it, up to 10 attempts; a run whose tests failed is not repeated |
| CodeQL | GitHub pull request, tag, nightly | security analysis |

The tests of peak memory and of the number of threads read `/proc`, so they run on Linux only.

`fast-ok` is green only when `rust-lint`, `rust-test`, `rust-profile`, `rust-checked`, `workflows` and `docs` are. A new check goes into that list.

## After a merge

A merge does not repeat `rust-test`, `rust-profile` and `docs`: GitHub runs their checks on the same commit, and the [release gate](release.md#before-the-tag) runs them again before a release.

| Check | After a merge | Release gate |
|---|---|---|
| every test of `rust-test` and `rust-profile` | `CI` on GitHub | yes |
| the library without the command line | `CI` on GitHub | yes |
| program size | the limit of 6 MB, in `CI` on GitHub | the limit, and 4.8 MB for the Linux program, because the Windows one is 20 to 27 % larger |
| page layout, links, facts, markers of the command blocks | `docs` on GitHub | yes |

The 4.8 MB for the Linux program are checked on pull requests and in the gate only. It is a warning in advance: pull requests build no Windows program.

No check runs Python code of this product. The recorded reference results come from the last Python version; the scripts that made them are in the history of this repository, at commit `9bf11baa8789`.

## The ARM check

Real aarch64 hardware runs `modcheck --reference` at DSD64 to DSD1024. The tests run on aarch64 in the public CI, after every merge. The ARM check starts on a release candidate and by hand. It blocks nothing: a red run on a candidate opens an issue. Emulation is not used, and fuzzing runs on x86-64 only.

The board has 6 cores and 7 GiB of memory. No step comes near that limit. Measured on 24 Dec 2026:

| Step | Time | Peak memory of the largest process |
|---|---:|---:|
| Build | 2 min 36 s | 507 MiB |
| `modcheck`, five rates | 5 min 7 s | 250 MiB |

The run keeps its `modcheck.json`, to [compare the bits with x86-64](high-rates.md#the-same-bits-on-two-machines).

## See also

- [Release](release.md)
- [Contributing](../CONTRIBUTING.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

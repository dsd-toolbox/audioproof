# Contributing

Bug reports, new adapters and new measurements are welcome. Please open an issue first for anything large.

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
| `rust-lint` | pull request, main | the public-text audit, `cargo fmt`, `clippy` and `cargo doc` without warnings, `cargo deny` |
| `rust-test` | pull request, main | the library without the command line, then every test in a release build |
| `rust-checked` | pull request, main | the tests of the library's rules and of the command line in a build with overflow checks, then the [audio-verify action](docs/audio-verify/README.md#as-a-github-action) on a right decoder and on a command that has to fail |
| `rust-fuzz` | pull request that changes a file reader; weekly | 60 seconds of fuzzing for each reader, 10 minutes each week. It does not block a merge |
| `workflows` | pull request, main | security audit of the GitHub workflows |
| `docs` | pull request, main | page layout, links, facts and marked command blocks |
| `CI` on GitHub | after a merge, nightly | every test on Linux x86-64, Linux on ARM and Windows, and a build with Rust 1.85; nightly also the full profile of class A and B against the recorded results |
| `macOS` on GitHub | nightly | every test on macOS |
| ARM check | release candidate, by hand | `modcheck --reference` at DSD64 to DSD1024 on aarch64 hardware. It blocks nothing: a red run on a candidate opens an issue |
| CodeQL | pull request on GitHub, tag, nightly | security analysis |

A pull request needs `rust-lint`, `rust-test`, `rust-checked`, `workflows` and `docs`. The tests of peak memory and of the number of threads read `/proc`, so they run on Linux only.

The recorded reference results come from the last Python version, 0.1.4. No check runs Python code of this product; the scripts that made the results are in the history, at commit `9bf11baa8789`.

## Releases

A release candidate tag such as `v0.3.0-rc1` starts the release gate. The final tag is made on the same commit, and only when the gate and the checks on GitHub are green there. The gate runs:

1. **One version everywhere:** `Cargo.toml`, `audioproof --version`, the top section of the [changelog](CHANGELOG.md) and the tag.
2. **Every test** in a release build, with the limits for program size, number of dependencies and peak memory.
3. **The full profile** of the built-in decoder and modulator, with the rate table at DSD128 and DSD256, against the stored results of 0.1.4.
4. **Five minutes of fuzzing** for each file reader.

The final tag starts `release.yml` on GitHub. It runs the tests on each system, builds the program there and makes a draft release with one archive each for Linux x86-64, Linux on ARM and Windows x86-64, `SHA256SUMS`, build provenance and the changelog section. Nothing is uploaded to crates.io. A manual run of `release.yml` is a dry run: the same tests and files, and no release.

<!-- docs-audit:begin -->
## After the release: run the docs audit

After the release: run the docs audit. Do it once the tag, the packages and the release notes are public, and before the release is announced.

1. Run the `docs-audit` workflow from the Actions tab of the repository (Run workflow). It runs the docs lint, the link check with external URLs and the docs facts check, and fails if any of them does.
2. Open the checklist it prints: every page that mentions a version, a command-line option or a platform, to compare with the release just published. Fix each mismatch in a docs-only change, or write down why it is right.
3. Record the result in the release notes or the release checklist: the workflow run, and how many checklist items were fixed.

Every project also runs this audit each month (the `docs-monthly` workflow in the DSD Toolbox repository), so a missed audit shows up within a month.
<!-- docs-audit:end -->

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

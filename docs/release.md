[dsd-measure](../README.md) › [Documentation](README.md) › Release

# Release

How a dsd-measure release is made and checked.

## Before the tag

The first Rust release still needs its release gate; no tag is made before it exists. It has to cover:

1. Every check of [continuous integration](ci.md) on the exact commit, on Linux, Windows and macOS.
2. The full profile against the recorded reference results, for class A, B and C. Class A and B are compared nightly (`parity_full` in `tests/parity_quick.rs`); for class C no full-profile run of the Python version was recorded.
3. The limits for binary size, peak memory, number of dependencies and run time.
4. The same version in `Cargo.toml`, `dsd-measure --version` and the top section of [the changelog](../CHANGELOG.md).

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

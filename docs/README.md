[dsd-measure](../README.md) › Documentation

<img src="https://raw.githubusercontent.com/dsd-toolbox/dsd-measure/main/docs/assets/icon-256.png" alt="" width="96">

# Documentation

The documentation index for dsd-measure, the deterministic measurement kit for DSD and PCM converters.

## Install

- [Install](install.md): Linux, macOS and Windows (WSL).

## Use

- [User guide](user-guide.md): measure a converter, read the report, troubleshooting.
- [Command line options](options.md): commands, the suite file and the null test.
- [Use dsd-measure in your project's CI](ci-gate.md): the release gate as a GitHub Actions step, with worked examples.
- [audio-verify](audio-verify/README.md): a CI check that proves a codec bit-exact or within measured limits; [disclosure policy](audio-verify/disclosure-policy.md) and [results](audio-verify/results.md).
- [DSD512 and DSD1024](high-rates.md): the modulator check for the high DSD rates, its limits and the meter's own floor.
- [Web interface](web-ui.md): `dsd-measure ui`, compare converters, compare and analyse files in the browser.

## Reference

- [Conclusions](conclusions.md): the rules, thresholds and sources behind each report's conclusions.
- [Methodology limits](methodology-limits.md): what the tool can and cannot claim today, and what follows AES17.
- [Reproduce a number](reproduce.md): pinned dependencies and image, and the check that a machine makes the same test signals.
- [Measurement footprint](footprint.md): what is measured, why and how.
- [Accuracy](accuracy.md): how the numbers are validated, with tolerances, repeatability, cross-tool agreement and known limits.
- [Performance](performance.md): run times by release and what makes a run fast.
- [Reference tools](reference-tools.md): pinned black-box tools to compare against.
- [Icon](assets/README.md): the project icon and its files.

## Internals

- [Design](design.md): modules and decisions.
- [Web UI design](design/webui.md): architecture, API, security model and test plan of `dsd-measure ui`.
- [The Rust port](../rust/README.md): its state, how to build it, and what it still lacks.
- [Numeric port: oracle and tolerance table](design/rust-oracle.md): the Python oracle, vectors and tolerance table for the Rust port.
- [Guided front end plan](design/guided-front-end.md): what a macOS or Windows user who is not a programmer still needs, and the milestones.
- [Memory gate (web UI and file analysis)](memory-gate.md): the heap-flat conditions, margins and gate runs.
- [ARM test plan (aarch64 Linux)](arm-test-plan.md): where the ARM legs run, board limits, leg times.

## Project

- [Roadmap](roadmap.md): what is planned and what has been done.
- [Continuous integration](ci.md): which check runs on a pull request, which runs after merge, and where a new check goes.
- [Release test plan](release-test-plan.md): the repeatable checks that run before every release.
- [Release](release.md): how a release is gated, tagged and audited.
- [Changelog](../CHANGELOG.md), [contributing](../CONTRIBUTING.md) and [security](../SECURITY.md).

## See also

- [Measurement footprint](footprint.md)
- [User guide](user-guide.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

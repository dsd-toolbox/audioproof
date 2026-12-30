[audioproof](../README.md) › [Documentation](README.md) › OpenSSF criteria

# OpenSSF criteria

Which criteria of the OpenSSF for a well-kept project audioproof meets, with the evidence for each. This is our own reading. audioproof has no entry on the badge site yet, so it has no badge.

Read on 2026-12-26, with the public settings of that day; level 2 of the Baseline on 2026-12-30. Level 2 is meant for projects with two maintainers or more.

| List | Criteria | Met | Not met | Open | Does not apply |
|---|---:|---:|---:|---:|---:|
| [Best Practices, "passing"](https://www.bestpractices.dev/en/criteria/0) | 67 | 53 | 1 | 3 | 10 |
| [Baseline 2026.08.28, level 1](https://baseline.openssf.org/versions/2026-08-28) | 24 | 20 | 0 | 4 | 0 |
| [Baseline 2026.08.28, level 2](https://baseline.openssf.org/versions/2026-08-28#level-2) | 19 | 12 | 6 | 1 | 0 |

"Open" means that the repository cannot show it: it is a setting that only an administrator sees, or a statement that only the maintainer can make.

## What is open

- **For an administrator of the organisation:** is a second factor demanded, what may a member do by default, which accounts are exempt from the rule for `main`, and does GitHub refuse a push that contains a secret?
- **For the maintainer:** the two statements about knowledge of secure software, and whether a private report came in during the last 6 months.
- **A setting to correct:** the rule for `main` waits for four checks of the old Python version, `gate (ubuntu-24.04)`, `gate (macos-15)`, `test (3.11)` and `test (3.13)`. They no longer exist, so GitHub cannot merge a pull request there. `OSPS-QA-03.01` of level 2 depends on it.
- **For the maintainer, for level 2:** who has access and in which role, a time in which a report of a vulnerability is answered, and whether contributors sign off their commits.
- **To be written, for level 2:** a description of the design with its actors, and a security assessment.

## Best Practices, "passing"

### Basics

| Criterion | State | Evidence |
|---|---|---|
| `description_good` | Met | The first sentence of the [README](../README.md) |
| `interact` | Met | README: Platforms, Quick start and Documentation; [CONTRIBUTING](../CONTRIBUTING.md) |
| `contribution` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Propose a change" |
| `contribution_requirements` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Rules" |
| `floss_license` | Met | MIT OR Apache-2.0: [Cargo.toml](../Cargo.toml) |
| `floss_license_osi` | Met | The OSI has approved both |
| `license_location` | Met | [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE) |
| `documentation_basics` | Met | The [README](../README.md) and the [documentation index](README.md) |
| `documentation_interface` | Met | [Command line options](options.md) and the [library API](library.md) |
| `sites_https` | Met | Repository, releases and container image are on GitHub, with HTTPS |
| `discussion` | Met | [Issues](https://github.com/dsd-toolbox/audioproof/issues) |
| `english` | Met | All pages are in English; [CONTRIBUTING](../CONTRIBUTING.md) takes reports in English |
| `maintained` | Met | [Changelog](../CHANGELOG.md): the newest release is of December 2026 |

### Change control

| Criterion | State | Evidence |
|---|---|---|
| `repo_public` | Met | [The repository](https://github.com/dsd-toolbox/audioproof) |
| `repo_track` | Met | The git history |
| `repo_interim` | Met | `main` gets every merge, not only releases |
| `repo_distributed` | Met | git |
| `version_unique` | Met | One version for each release; the [release gate](../CONTRIBUTING.md#before-the-tag) compares it in four places |
| `version_semver` | Met | Versions have the form X.Y.Z |
| `version_tags` | Met | [Tags](https://github.com/dsd-toolbox/audioproof/tags) `vX.Y.Z` |
| `release_notes` | Met | [Changelog](../CHANGELOG.md); its section is on the release page |
| `release_notes_vulns` | Does not apply | No vulnerability has been published. [SECURITY](../SECURITY.md) says where one would be named |

### Reporting

| Criterion | State | Evidence |
|---|---|---|
| `report_process` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Report a fault" |
| `report_tracker` | Met | [Issues](https://github.com/dsd-toolbox/audioproof/issues) |
| `report_responses` | Met | No case yet: the repository is younger than the two months at which counting starts |
| `enhancement_responses` | Met | No case yet, for the same reason |
| `report_archive` | Met | Closed issues stay public |
| `vulnerability_report_process` | Met | [SECURITY](../SECURITY.md) |
| `vulnerability_report_private` | Met | [SECURITY](../SECURITY.md): the private form of GitHub, which is switched on |
| `vulnerability_report_response` | Open | Reports are private. With none in the last 6 months it does not apply |

### Quality

| Criterion | State | Evidence |
|---|---|---|
| `build` | Met | `cargo build --release --locked`; `CI` runs the README's quick start after each merge |
| `build_common_tools` | Met | Cargo |
| `build_floss_tools` | Met | Rust on Linux needs free software only |
| `test` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Set up"; the tests are in the repository |
| `test_invocation` | Met | `cargo test` |
| `test_most` | Not met | Suggested only. The share of the code that the tests reach is not measured |
| `test_continuous_integration` | Met | [Continuous integration](../CONTRIBUTING.md#checks) |
| `test_policy` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Rules" |
| `tests_are_added` | Met | The newest functions have their own test files: [compare_devices.rs](../crates/audioproof/tests/compare_devices.rs), [stress.rs](../crates/audioproof/tests/stress.rs), [stereo.rs](../crates/audioproof/tests/stereo.rs), [audio_verify_encoder.rs](../crates/audioproof/tests/audio_verify_encoder.rs) |
| `tests_documented_added` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Rules" |
| `warnings` | Met | `clippy`, `cargo doc` and `cargo fmt` in `rust-lint`: [Continuous integration](../CONTRIBUTING.md#checks) |
| `warnings_fixed` | Met | A warning fails `rust-lint` |
| `warnings_strict` | Met | Every warning of the default `clippy` groups is an error, and both crates forbid `unsafe` code. The `pedantic` group is not used |

### Security

| Criterion | State | Evidence |
|---|---|---|
| `know_secure_design` | Open | A statement about a person: the maintainer has to make it |
| `know_common_errors` | Open | The same |
| `crypto_published` | Does not apply | The program has no security function that uses cryptography. SHA-256 names files and programs; MD5 is the checksum that the FLAC format prescribes |
| `crypto_call` | Met | Both come from the crates `sha2` and `md-5`: [Cargo.toml](../crates/audioproof/Cargo.toml) |
| `crypto_floss` | Does not apply | No security function uses cryptography |
| `crypto_keylength` | Does not apply | No security function uses cryptography |
| `crypto_working` | Does not apply | No security function uses cryptography |
| `crypto_weaknesses` | Does not apply | No security function uses cryptography |
| `crypto_pfs` | Does not apply | No security function uses cryptography |
| `crypto_password_storage` | Does not apply | No security function uses cryptography |
| `crypto_random` | Does not apply | No security function uses cryptography |
| `delivery_mitm` | Met | HTTPS, and build provenance for each file: [The files](../CONTRIBUTING.md#the-files) |
| `delivery_unsigned` | Met | `SHA256SUMS` comes over HTTPS and has build provenance too |
| `vulnerabilities_fixed_60_days` | Met | No [advisory](https://github.com/dsd-toolbox/audioproof/security/advisories) is published. `cargo deny` compares the crates with the list of known vulnerabilities |
| `vulnerabilities_critical_fixed` | Met | No case yet |
| `no_leaked_credentials` | Met | A search of the history for private keys and common access tokens, on 2026-12-26, found none |

### Analysis

| Criterion | State | Evidence |
|---|---|---|
| `static_analysis` | Met | [CodeQL](../.github/workflows/codeql.yml) runs on each release tag. For 0.3.0 and 0.4.0 it was green before the release was published |
| `static_analysis_common_vulnerabilities` | Met | CodeQL uses its security queries |
| `static_analysis_fixed` | Met | A finding fails the CodeQL run; the runs up to 2026-12-26 are green |
| `static_analysis_often` | Met | CodeQL each night, `clippy` for each change |
| `dynamic_analysis` | Met | Fuzzing of each file reader before a release: [release gate](../CONTRIBUTING.md#before-the-tag), [targets](../fuzz/Cargo.toml) |
| `dynamic_analysis_unsafe` | Does not apply | The project's own code is Rust without `unsafe` |
| `dynamic_analysis_enable_assertions` | Met | `rust-checked` tests with overflow checks and assertions: [Continuous integration](../CONTRIBUTING.md#checks) |
| `dynamic_analysis_fixed` | Met | No finding is open. An earlier one, in the AIFF reader, is [fixed](https://github.com/dsd-toolbox/audioproof/issues/17) |

## Baseline, level 1

| Criterion | State | Evidence |
|---|---|---|
| `OSPS-AC-01.01` | Open | Setting: whether the organisation demands a second factor cannot be read from outside |
| `OSPS-AC-02.01` | Open | GitHub asks for a role when somebody is added. The default right of the organisation's members cannot be read from outside |
| `OSPS-AC-03.01` | Open | A [rule](https://github.com/dsd-toolbox/audioproof/rules) for `main` demands a pull request. Changes still reach `main` without one, so at least one account is exempt. Which ones cannot be read from outside |
| `OSPS-AC-03.02` | Met | The same [rule](https://github.com/dsd-toolbox/audioproof/rules) forbids deleting `main` |
| `OSPS-BR-01.01` | Met | The workflows pass names of tags and branches as quoted variables; [zizmor](../.github/workflows/zizmor.yml) looks for the unsafe form |
| `OSPS-BR-01.03` | Met | Workflows for pull requests use no secret, and none uses `pull_request_target` |
| `OSPS-BR-03.01` | Met | HTTPS only |
| `OSPS-BR-03.02` | Met | HTTPS, and [build provenance](../CONTRIBUTING.md#the-files) |
| `OSPS-BR-07.01` | Open | [.gitignore](../.gitignore) leaves out key files. Whether GitHub refuses a push with a secret is a setting that cannot be read from outside |
| `OSPS-DO-01.01` | Met | [README](../README.md) and [command line options](options.md) |
| `OSPS-DO-02.01` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Report a fault" |
| `OSPS-GV-02.01` | Met | [Issues](https://github.com/dsd-toolbox/audioproof/issues) |
| `OSPS-GV-03.01` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Propose a change" |
| `OSPS-LE-02.01` | Met | MIT OR Apache-2.0 |
| `OSPS-LE-02.02` | Met | The same licences |
| `OSPS-LE-03.01` | Met | [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE) |
| `OSPS-LE-03.02` | Met | Each release file has both, and the texts of the crates in the program: [release workflow](../.github/workflows/release.yml) |
| `OSPS-QA-01.01` | Met | [The repository](https://github.com/dsd-toolbox/audioproof) |
| `OSPS-QA-01.02` | Met | The git history |
| `OSPS-QA-02.01` | Met | [Cargo.toml](../crates/audioproof/Cargo.toml) and [Cargo.lock](../Cargo.lock) |
| `OSPS-QA-04.01` | Met | audioproof is one repository. The [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox#projects) lists the others; the program contains the crate `dsd2pcm` of one of them |
| `OSPS-QA-05.01` | Met | No built program is in the repository |
| `OSPS-QA-05.02` | Met | The binary files are icons, short audio files for the tests and the fuzzer, and recorded test signals and results |
| `OSPS-VM-02.01` | Met | [SECURITY](../SECURITY.md): the private form reaches the maintainers |

## Baseline, level 2

| Criterion | State | Evidence |
|---|---|---|
| `OSPS-AC-04.01` | Met | Every [workflow](../.github/workflows) starts with the right to read only; a job that needs more names it |
| `OSPS-BR-02.01` | Met | One version for each release: [release gate](../CONTRIBUTING.md#before-the-tag) |
| `OSPS-BR-04.01` | Met | [Changelog](../CHANGELOG.md); its section is on the release page |
| `OSPS-BR-05.01` | Met | Cargo with `--locked` |
| `OSPS-BR-06.01` | Met | `SHA256SUMS` has the hash of each file, and build provenance: [The files](../CONTRIBUTING.md#the-files) |
| `OSPS-DO-06.01` | Met | [CONTRIBUTING](../CONTRIBUTING.md#dependencies), "Dependencies" |
| `OSPS-DO-07.01` | Met | [README](../README.md), "Quick start": the Rust toolchain and its lowest version |
| `OSPS-GV-01.01` | Not met | No page names the people with access to settings and releases |
| `OSPS-GV-01.02` | Not met | No page describes roles |
| `OSPS-GV-03.02` | Met | [CONTRIBUTING](../CONTRIBUTING.md), "Rules" |
| `OSPS-LE-01.01` | Not met | Contributors do not state for each commit that they may give it |
| `OSPS-QA-03.01` | Open | The rule for `main` waits for checks that no longer exist, and changes reach `main` past it: "What is open" |
| `OSPS-QA-06.01` | Met | `rust-test` before each merge: [Continuous integration](../CONTRIBUTING.md#checks) |
| `OSPS-SA-01.01` | Not met | The [library API](library.md) describes the modules, and no page the actors and what they do |
| `OSPS-SA-02.01` | Met | [Command line options](options.md) and the [library API](library.md) |
| `OSPS-SA-03.01` | Not met | [SECURITY](../SECURITY.md) names what can be attacked; no assessment is written down |
| `OSPS-VM-01.01` | Not met | [SECURITY](../SECURITY.md) says how to report, and names no time for the answer |
| `OSPS-VM-03.01` | Met | [SECURITY](../SECURITY.md): the private form |
| `OSPS-VM-04.01` | Met | [Advisories](https://github.com/dsd-toolbox/audioproof/security/advisories) and the changelog; no case yet |

## See also

- [Continuous integration](../CONTRIBUTING.md#checks)
- [Release](../CONTRIBUTING.md#releases)
- [Security policy](../SECURITY.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

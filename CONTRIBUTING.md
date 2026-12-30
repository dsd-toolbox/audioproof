# Contributing

Bug reports, new adapters and new measurements are welcome, in English.

## Report a fault

[Open an issue](https://github.com/dsd-toolbox/audioproof/issues/new) with the version (`audioproof --version`), the platform, the command, and what you expected. Attach `results.json` if there is one. A vulnerability goes to the [private form](SECURITY.md#reporting-a-vulnerability) instead.

## Propose a change

1. For anything large, open an issue first.
2. Fork the repository, make the change on a branch, and run the commands under "Set up".
3. Open a pull request against `main`. The checks of the documentation and the security analysis run there.
4. The maintainers run [all other checks](docs/ci.md) and answer in the pull request. They bring an accepted change into `main` with you as co-author, and then close the pull request.

## Set up

<!-- docs-run: skip="needs a Rust toolchain" -->
```sh
cargo test --release --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

[Continuous integration](docs/ci.md) lists every check.

## Rules

- Every metric has a known-answer test: a synthetic signal whose result you can state in advance.
- A new function, option or file format comes with its tests, in the same pull request.
- A change that can alter a result is named in the changelog, and the comparison with the recorded reference results stays green without a wider tolerance.
- Documentation follows the page layout of the existing pages: breadcrumb, one `#` title, a short lead, a See also list.
- Tools whose source you may not read (for example proprietary or restricted decoders) are run as black boxes only; adapters never need their source.
- Update the README and `docs/` in the same pull request.

## Dependencies

- A new crate needs a reason in the pull request: what it saves, and who maintains it. [A test](crates/audioproof/tests/weight.rs) limits the number of crates in the program.
- Crates come from crates.io only. `Cargo.lock` fixes their versions and checksums, and every build uses `--locked`.
- `cargo deny` refuses other sources, licences that are not permissive, two versions of one crate, and crates with a published vulnerability: [deny.toml](deny.toml).
- Dependabot proposes updates once a week, a version at the earliest 7 days after its release: [dependabot.yml](.github/dependabot.yml).

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

## Public-text audit

`scripts/audit-public.sh` checks tracked files and commit identities against a list of
private names that is kept outside the repository. Locally it reads the file named by
`DSDM_PRIVATE_NAMES_FILE` (default `~/.config/dsd-measure/private-names.regex`, mode 0600);
in CI it reads the `PRIVATE_NAMES` repository secret (masked in the job log). With no list, or a list it cannot
use, the audit fails.

# Contributing

Bug reports, new adapters and new measurements are welcome. Please open an issue first for anything large.

## Set up

<!-- docs-run: skip="sets up a development tree and runs the whole test suite; the CI and localci test jobs run it" -->
```sh
python3 -m venv .venv
.venv/bin/pip install -e '.[dev]'
PYTHON=.venv/bin/python make check
```

`make check` (which `scripts/ci.sh` calls) runs the lint (ruff) and the fast tests under a memory cap when `systemd-run` exists. A pull request runs that short set; the full suite, on Python 3.11 to 3.14, runs on GitHub after merge. [Continuous integration](docs/ci.md) lists every check. CI installs from the hash-locked `requirements.lock` and `requirements-dev.lock` (pytest, pytest-xdist, ruff, pyyaml); regenerate the dev lock with `uv pip compile --universal --generate-hashes --python-version 3.11` when you change the dev tools. A `zizmor` workflow audits changes under `.github/`, and Dependabot proposes updates to the pinned actions.

## Rules

- Every metric has a known-answer test: a synthetic signal whose result you can state in advance.
- A change that can alter a result, on any processor, bumps `REFERENCE_CHAIN_VERSION` and the changelog.
- Documentation follows the page layout of the existing pages: breadcrumb, one `#` title, a short lead, a See also list.
- Tools whose source you may not read (for example proprietary or restricted decoders) are run as black boxes only; adapters never need their source.
- Update the README and `docs/` in the same pull request.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

## Public-text audit

`scripts/audit-public.sh` checks tracked files and commit identities against a list of
private names that is kept outside the repository. Locally it reads the file named by
`DSDM_PRIVATE_NAMES_FILE` (default `~/.config/dsd-measure/private-names.regex`, mode 0600);
in CI it reads the `PRIVATE_NAMES` repository secret (masked in the job log). With no list, or a list it cannot
use, the audit fails.

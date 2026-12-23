# Agent notes: dsd-measure

Facts taken from this repository's own CONTRIBUTING.md; read it first.

## Build and test
Before every push run `make check`. A pull request runs the short checks (ruff, fast tests, docs, a build, a one-minute fuzz). The full suite, sanitizers, platform wheels and ClusterFuzzLite run on GitHub after merge and nightly. The candidate gate stays with the release. See [docs/ci.md](docs/ci.md).
<!-- docs-run: skip="needs a development checkout with the Makefile and a Python environment" -->
```
make check                       # PYTHON=.venv/bin/python make check to pick the interpreter
```
`make check` runs ruff and the fast tests (not marked slow) under a memory cap when `systemd-run` exists; `scripts/ci.sh` just calls it. Update the README and `docs/` in the same pull request.

## The Rust port
`rust/` is a Cargo workspace of its own; read [rust/README.md](rust/README.md). The Python tool is the reference: fix a fault there first, then carry it over with the same test data. A pull request that changes only `rust/` runs only the Rust jobs.

## Quality gates and where they run
Per change: `make check` and the continuous-integration checks on the pull request. Before a release a candidate gate runs on a `v*-rc*` tag and must be green for the exact tagged commit. The plan is docs/release-test-plan.md.

## Public text
`scripts/audit-public.sh` checks tracked files and commit identities against the private-names list (CI: the `PRIVATE_NAMES` secret). No host names, private addresses, local paths or personal details. A public comment from an agent ends with `🤖 AI agent (Claude Code) · dsd-measure maintenance`.

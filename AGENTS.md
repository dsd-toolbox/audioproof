# Agent notes: dsd-measure

Facts taken from this repository's own CONTRIBUTING.md; read it first.

## Build and test
Before every push run `make check`. CI also runs the full test suite including slow tests, the public-text audit, the candidate gate and the docs audit.
<!-- docs-run: skip="needs a development checkout with the Makefile and a Python environment" -->
```
make check                       # PYTHON=.venv/bin/python make check to pick the interpreter
```
`make check` runs ruff and the fast tests (not marked slow) under a memory cap when `systemd-run` exists; `scripts/ci.sh` just calls it. Update the README and `docs/` in the same pull request.

## Quality gates and where they run
Per change: `.forgejo/workflows/ci.yml` on the lab runners. Before a release: `.forgejo/workflows/candidate-gate.yml` on a `v*-rc*` tag (the tag job makes it); `candidate-gate / verdict` must be green for the exact tagged commit. The plan is docs/release-test-plan.md; what the lab cannot run is in docs/lab-ci.md.

## Public text
`scripts/audit-public.sh` checks tracked files and commit identities against the private-names list (CI: the `PRIVATE_NAMES` secret). No host names, private addresses, local paths or personal details. A public comment from an agent ends with `🤖 AI agent (Claude Code) · dsd-measure maintenance`.

## Where the truth lives (pipeline, 1 Dec 2026)
- Internal main of this repository is public main plus the merged, not yet released work. GitHub receives it by the mirror; nothing is merged on GitHub. Issues are worked on the internal twin here, never on GitHub.
- The old `-dev` and `-work` repositories of this product are reference only. Do not push to them.
- Never delete history (branch, tag, commit): decide, then move the branch under `archive/`.
- The first job of a Developer here is the issue "Reconcile the local repositories with the public one" (it carries `RECONCILE-SURVEY.md`).

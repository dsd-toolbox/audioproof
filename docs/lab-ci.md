[dsd-measure](../README.md) › [Documentation](README.md) › Lab CI

# Lab CI

The release test plan and the per-change checks also run on the maintainer's own Forgejo runners, from `.forgejo/workflows/`. GitHub stays the public CI; nothing here replaces its required checks.

| Workflow | When | What |
|---|---|---|
| `ci.yml` | every push and pull request | ruff and the whole test suite on Python 3.11 to 3.14, the Linux gate self-test, zizmor on `.github`, the offline docs checks |
| `candidate-gate.yml` | tags `v*-rc*`, or by hand with a ref | one job per row of the [release test plan](release-test-plan.md), then `candidate-gate / verdict` |

Jobs run in the image built from `.forgejo/gate.Containerfile` (Fedora 43, Python 3.11 to 3.14, gcc, ffmpeg-free, stock SoX, and SoX-DSD and sacd_extract built exactly as in `containers/`). A job container cannot start Podman, so `tools/reftool.sh` runs with `REFTOOL_ENGINE=reftool-engine`, a small stand-in that runs the same pinned binaries.

Not run in the lab: the macOS and WSL runs of the Quick start (row 5a) and the macOS leg of `gate-selftest`. The public-text audit needs the `PRIVATE_NAMES` secret, and the docs facts check and the online zizmor audits need a `GH_API_TOKEN` secret, because GitHub's API refuses unauthenticated requests from the lab's address.

## See also

- [Release test plan](release-test-plan.md)
- [Release](release.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

[dsd-measure](../README.md) › [Documentation](README.md) › Lab CI

# Lab CI

The release test plan and the per-change checks also run on the maintainer's own Forgejo runners, from `.forgejo/workflows/`. GitHub stays the public CI; nothing here replaces its required checks.

| Workflow | When | What |
|---|---|---|
| `ci.yml` | every push and pull request | ruff and the test suite on Python 3.11 to 3.14 (a pull request runs the tests marked `slow` on 3.14 only, a push to `main` on all four), the Linux gate self-test, zizmor on `.github`, the offline docs checks |
| `arm64.yml` | by hand (no pull request waits for it); no nightly start (owner, 18 Dec 2026) | the aarch64 legs of the [ARM test plan](arm-test-plan.md); skipped with a notice until a runner with the label `lab-arm64` exists and the repository variable `LAB_ARM64` is `yes` |
| `candidate-gate.yml` | tags `v*-rc*`, or by hand with a ref | one job per row of the [release test plan](release-test-plan.md), then `candidate-gate / verdict` |
| `soak-gate.yml` | weekly, or by hand with a ref | an extra run of the 90-minute soak (plan row 11i); the soak that counts is the job `soak` of `candidate-gate.yml`, a need of the verdict |
| `wheels.yml` | weekly, or by hand (no pull request, merge or release waits for it) | builds the prebuilt wheels for Linux x86-64 and aarch64 ([Install](install.md#prebuilt-wheels-linux)), installs each into a clean environment with no C compiler and checks that the core comes from the wheel and gives the same bits as the pure-Python reference; the aarch64 leg runs on the ARM runner, only when `LAB_ARM64` is `yes` |

Jobs run in the image built from `.forgejo/gate.Containerfile` (Fedora 43, Python 3.11 to 3.14, gcc, ffmpeg-free, stock SoX, and SoX-DSD and sacd_extract built exactly as in `containers/`). Every job takes its image from the repository variable `CI_IMAGE`, the signed lab-registry copy of that image; the sanitizers job needs the build with tag 2 or later (it carries libasan, libubsan and valgrind, and the valgrind check fails when valgrind is missing). When `CI_IMAGE` is unset the job has no image and fails at start. A job container cannot start Podman, so `tools/reftool.sh` runs with `REFTOOL_ENGINE=reftool-engine`, a small stand-in that runs the same pinned binaries.

Not run in the lab: the macOS and WSL runs of the Quick start (row 5a) and the macOS leg of `gate-selftest`. The public-text audit needs the `PRIVATE_NAMES` secret, and the docs facts check and the online zizmor audits need a `GH_API_TOKEN` secret, because GitHub's API refuses unauthenticated requests from the lab's address.

## Trust in the verdict and the secrets

Decisions of 4 Dec 2026, each easy to undo:

- **`VERDICT_TOKEN`.** Any workflow file on any branch of this repository can read the secret, by a hand dispatch from that branch or in a `pull_request` run. The `verdict` job therefore refuses to post unless the run is on `main` or on a `v*-rc*` tag, but a branch's own copy of the workflow can remove that check, so it is a guard against mistakes and not a barrier. Whoever trusts the status (the tag workflow, the release review) must treat `candidate-gate / verdict` as valid only when its `target_url` run used `candidate-gate.yml` from `main`; the real fix is that the verdict poster lives outside this repository, or that the secret is released only to runs of the default branch. The tag step (`.forgejo/pipeline/pipeline.py`, read from `main`) counts a `candidate-gate / verdict` status only when the account `gate-verdict` (config key `verdict_account`) posted it, so a status from a job token or any other account is ignored. This does not stop a branch run that uses `VERDICT_TOKEN`: that run posts as `gate-verdict` and passes the account check, and it stays open until the server-side fix. Checking the run behind `target_url` automatically, or releasing the secret only to default-branch runs, needs a change on the Forgejo server and is a separate item for the pipeline repository. Until then, only the maintainer's accounts and agents may write branches here.
- **`PRIVATE_NAMES`.** Same-repository pull requests may see the list: the audit runs from the pull request's own checkout. The list is a set of patterns, not a credential, and only accounts with write access can open such a pull request. Forgejo does not pass secrets to pull requests from forks. If an account without full trust gets write access, move the audit to a `pull_request_target`-style run of `main`'s script, or rotate the list.

## See also

- [Release test plan](release-test-plan.md)
- [Release](release.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

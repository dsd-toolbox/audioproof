[dsd-measure](../README.md) › [Documentation](README.md) › Continuous integration

# Continuous integration

A pull request runs the short checks. After the change is on the public main branch, GitHub Actions runs the full checks, and the same full checks run nightly. A release candidate, a soak and an installer run when a release is prepared, and this page says which check is which and where a new one goes.

The package requires Python 3.11 or newer. It does not claim Python 3.10 or PyPy, so those are not in the matrix. Miri does not apply: this is a Python package with one C file, checked with the sanitizers below.

## Pull request

The short set is meant to finish in about 10 minutes. A later push to the same pull request cancels the run that is still going.

| Check | What it is |
|---|---|
| Ruff | `ruff check src tests` |
| Public-text audit | tracked files and commit identities against the private-names list |
| Docs | page shape, internal links and the command-block list |
| Workflow audit | the GitHub workflows, offline when the audit cannot reach the network |
| Build | install the package and compile the C core |
| Fast tests | pytest, not the tests marked `slow`, on Python 3.11 and 3.14, two shards each |
| Reader fuzz | `scripts/fuzz_readers.py` for 60 seconds |
| Rust port | only when `rust/` changes: format, clippy, documentation, licences and advisories; the tests in a release build |
| Rust reader fuzz | only when a file reader of the port, its manifest or `rust/fuzz/` changes: the AIFF, PCM and DSD targets for 60 seconds each. It is not part of the required check |

The Rust tests compare with recorded results of the Python tool. A nightly job (`rust-oracle`) measures the quick profile again with the Python tool as it is that day, four runs per class (eight for a release), and holds the port against those. A figure that moved opens an issue that names it. The job also runs on a pull request that changes its own files.

Python 3.11 is the oldest version the package claims and 3.14 is the newest the pull-request image carries. The two run at the same time. The fast tests are about 11 of the full suite's 17 minutes on a quiet machine, so each shard is about half of that.

The Rust reader fuzz does not hold a merge. It searches at random, so it can find an old fault that the pull request did not cause. Read a red run before the merge: fix a fault the change caused, and open an issue for an older one.

Inside a shard, `scripts/pytest_shard.py` runs the tests in two passes. The first runs every test not marked `serial` or `slow` on pytest-xdist workers, as many as the job has CPUs (its cgroup limit and affinity mask, at most 4; one CPU or no pytest-xdist means one process; `DSD_TEST_WORKERS` overrides). The second runs the tests marked `serial` (the parallel-equals-serial and interrupt tests, which time and fork) and the `slow` ones alone in one process, as before, so nothing is loosened. The same tests are collected and run; `tests/test_ci_tier.py` checks the split. Files are packed into shards by the seconds in `tests/durations.json`; `python3 scripts/pytest_shard.py --record LOG` rewrites it from a `pytest --durations=0` log, and a file with no entry counts by its size.

A pull request that only changes files under `rust/` or `docs/` (not `docs/quality/` and not `docs/high-rates.md`, which tests read) skips the build, the tests and the fuzz. The workflow itself still runs, and the docs lint and the public-text audit still run. A skipped workflow would block the pull request, so the filter is inside the workflow (the same rule as `scripts/ci_paths.py`, which the tests check; it runs no pull-request code), not a path that stops the workflow from starting.

## After merge, and nightly

GitHub Actions runs these on the public main branch and on a nightly schedule. They do not run on a pull request. Actions are pinned to a commit, the workflow permission is `contents: read`, there is a cache, and each job's timeout is under 6 hours. A newer commit does not cancel a run that has started on main. GitHub keeps one waiting run per workflow, so a run that has not started can still be replaced by a newer one.

| Check | What it is | Jobs |
|---|---|---|
| Full tests | pytest, slow tests included, Python 3.11, 3.12, 3.13 and 3.14 | 2 shards × 4 versions |
| Sanitizers | ASan and UBSan on `csrc/dsm.c` (`tests/csan/run.py asan`) | 1 (the run is a short driver and two test modules) |
| Linux ARM | `ubuntu-24.04-arm`: fast tests, and a manylinux wheel that is installed and checked | 1 |
| macOS | arm64 and x86-64: fast tests, then the wheel | 2 |
| Windows | fast tests and the wheel, built with gcc | 1 |
| ClusterFuzzLite | Atheris over the DSF, DSDIFF and WAV readers (`fuzz/readers_fuzzer.py`) | 1, about 3 minutes on main |

The nightly run uses the full test suite on ARM, macOS and Windows, and ClusterFuzzLite runs for an hour. The corpus is kept in the action cache and uploaded as an artifact. A crash fails the job. The workflow does not upload a code-scanning report, so it does not request `security-events`.

Valgrind stays on the release candidate gate. So do the soak, the extra release checks and the installers that are built for a tag. The macOS installer is also built, installed and run on main when a file that makes it changes (`installer-macos`, a path filter). The macOS wheel artifacts for a release tag stay on the `wheels-macos` workflow. The `stimuli` workflow (same test signals on Linux and macOS) stays on a tag, nightly and by hand.

CodeQL (the `codeql` workflow) scans the code and the workflows on a GitHub pull request, on a release tag, nightly and by hand. It does not run on a push of main: a pull request is compared with the last result of main, and the nightly run keeps that at most about a day old.

## What the times were

The pull-request workflow used to start 7 jobs: four Python versions, a gate self-test, the workflow audit and the docs lint. Across 20 successful pull-request runs the wall time median was 21 minutes. In the last 50 runs the finished copies of that workflow took 18 to 22 minutes, each with those 7 jobs. (The last 50 runs also include short text and approval checks, and a release candidate that is a separate workflow.)

The short set should bring a code change to about 10 minutes: half of the 11 minute fast suite, plus the install, with the two Python versions at the same time. A docs-only change is the docs lint and the audit.

On GitHub the full suite is about 17 minutes of tests in one job. Two shards make about 9 minutes of tests each, plus the install, so the test matrix's wall time is about 13 to 15 minutes instead of about 21. The sanitizer job should stay under 15 minutes, which is why it is one job. The platform jobs run beside the matrix; a wheel build plus the fast tests is the likely long pole, roughly 15 to 25 minutes. Those platform and fuzzer times are estimates from the suite's own timings, not from a hosted run. The nightly fuzzer is an hour plus its build, so that night's wall time is about 80 minutes.

## Where a new check goes

1. It belongs on the pull request when it finishes in about 10 minutes, it does not need another operating system, and it does not need a secret other than the private-names list. It must look at the docs-only result and skip itself when the change is docs-only.
2. It belongs on GitHub, on main and nightly, when it needs every supported Python, another operating system, a sanitizer, or more than about 10 minutes. Split it into jobs of about 15 minutes when one job would be longer than that. Pin every action to a commit, keep `contents: read`, add a cache, and set a timeout under 6 hours. Do not run it on a pull request.
3. A release candidate gate, a soak, a long timing run and an installer that exists for a tag stay with the release. They do not move onto the pull request to make the report longer.

## See also

- [Use dsd-measure in your project's CI](ci-gate.md)
- [Release test plan](release-test-plan.md)
- [Release](release.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

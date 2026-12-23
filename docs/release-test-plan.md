[dsd-measure](../README.md) › [Documentation](README.md) › Release test plan

# Release test plan

The checks that run on the integrated release tree before dsd-measure is tagged. Every step is a literal command with a pass condition, so anyone can repeat it and get the same verdict. A release is ready when every row of the results table passes on the exact commit that will be tagged.

## Before you start

Use a clean checkout of the commit to be released, a machine with Python 3.11 or later, a C compiler, Podman and about 20 GB of free disk space. Run heavy steps at the lowest priority and under a memory cap, so they do not disturb other work.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
python3 -m venv .venv
.venv/bin/pip install -e '.[dev]'
. .venv/bin/activate
```

## The steps

| # | Step | Command | Passes when |
|---|---|---|---|
| 1 | Local CI | `make check` | ruff reports no findings and every test not marked slow passes |
| 2 | Full test suite, slow tests included | `systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=0 nice -n 19 python3 -m pytest -q tests` | no failures and no errors; skips are listed in the results |
| 3 | Accuracy validation | `sh tools/reftool.sh build` then `sh scripts/validate.sh all` | the last line reports 0 failures; every skipped section is named in the output |
| 4 | Public-text audit | `sh scripts/audit-public.sh` | prints "public-text audit passed" |
| 5 | Quick start in a fresh container | `sh scripts/container-check.sh quickstart` and `sh scripts/container-check.sh selftest`, see [Quick start in a fresh container](#quick-start-in-a-fresh-container) | both exit 0; the Quick start's last terminal line starts with `Result:` and `report/ffmpeg/index.md` opens with it; the self-test writes `report/comparison`; `dsd-measure --version` prints the release version |
| 5a | Quick start on macOS and in WSL | the macOS and Windows blocks of the [README Quick start](../README.md#quick-start), typed literally in a fresh macOS VM and, for WSL, a fresh Windows 11 VM | the macOS run ends with the `Result:` line and `report/ffmpeg/index.html` exists; the WSL run ends the same way, or the results file says "reviewed, not run" and names the reason (WSL needs nested virtualisation); the Ubuntu steps are run in a fresh Ubuntu container when WSL cannot be run |
| 6 | README two-decoder example | `sh scripts/container-check.sh compare`, see [The two-decoder example](#the-two-decoder-example) | `--plan` lists both devices, the run exits 0 and both device reports and the comparison exist |
| 7 | Plan mode | `dsd-measure run examples/suites/ref.toml --plan` | prints devices, signals, rates, profile and report paths, and measures nothing |
| 8 | Null test smoke run | see [Null test smoke run](#null-test-smoke-run) | the report folder holds `index.html` and `results.json`, and the reference decoder at two rates nulls to more than 140 dB below 18 kHz and more than 100 dB in the 18 to 20 kHz band |
| 9 | Workflow audit | `zizmor .github` | "No findings to report"; the workflows and the gate action under `.github/actions` are both read |
| 10 | Docs checks | see [Docs checks](#docs-checks) | the lint, the link check with external URLs, the facts check and the command-block listing each report 0 findings; every link on the allow list resolves by hand |
| 11 | Example reports | see [Example reports](#example-reports) | the committed reports carry the release version, the reference-chain conclusions, and the decoder and modulator columns agree |
| 11a | Class A at every output rate | see [Class A at every output rate](#class-a-at-every-output-rate) | the reference decoder at 88.2, 176.4 and 352.8 kHz reads the multitone range of 44.1 kHz (152.4 dB within 2.2 dB, three standard deviations of its [repeatability](accuracy.md#repeatability)) and a stopband of -120 dB or deeper, with the tones named |
| 11b | A 48 kHz-family device | see [Other device conditions](#other-device-conditions) | impulse (filter, group delay) is "not run" with a reason, as the multitone is |
| 11c | A delayed device | see [Other device conditions](#other-device-conditions) | filter type, ringing, step overshoot and overload recovery equal the aligned device's; polarity right for an inverted one |
| 11d | Cache, jobs and the gate | see [Cache, jobs and the gate](#cache-jobs-and-the-gate) | the first run, the cached run and the serial run without the cache write the same `results.json` (`cmp` prints nothing) and the gate prints `PASS` |
| 11e | Repeatability, when `encode.py`, `decode.py` or `csrc` changed | `sh scripts/repeatability/run.sh ensemble 12 4` | the last lines report no figure with p < 0.001 and about as many with p < 0.01 as chance gives (the count is printed beside it); see [Repeatability](accuracy.md#repeatability) |
| 11j | Reader fuzz (advisory) | `python3 scripts/fuzz_readers.py --seconds 1200 --seed 1` | no finding: truncated, corrupt or oversized-header DSF, DSDIFF and WAV files raise `ValueError` (the tool's own errors) and never hang or allocate without bound; each finding is filed as its own issue. The GitHub CI `fuzz` job runs it for 120 s on pull requests that change a reader and for 1200 s nightly, with `tests/csan/run.py asan` nightly. The job is not in the candidate verdict until it passes at seed 1 for the full 1200 s |
| 11k | DSD512 and DSD1024 on the kit reference modulator | `dsd-measure modcheck --reference --form gate --rates 64 128 256 512 1024` | exit 0: every limit of DSD512 and DSD1024 met (DSD64 to DSD256 are reference rows, not judged); about 2 minutes, 0.7 GiB; see [DSD512 and DSD1024](high-rates.md) |
| 11f | Gate action | `python3 -m pytest -q tests/test_ci_gate.py`, then the `gate-selftest` workflow on the release pull request | the tests pass; on the pull request both runners report the same-decoder case as pass and the noisier candidate as fail |
| 11g | Full profile at DSD256 in bounded memory | see [Full profile at DSD256](#full-profile-at-dsd256) | the run exits 0 under the 4 GiB limit |
| 11i | `csrc/dsm.c` under ASan, UBSan and valgrind | `python3 tests/csan/run.py asan` and `python3 tests/csan/run.py valgrind` | no sanitizer or memcheck report; the driver bits equal the normal build (the valgrind run is skipped with a note if the image has no valgrind) |
| 11h | Null test alignment | `python3 -m pytest -q tests/test_null.py` (slow tests included) | no failures: two DSD outputs, a level difference and two decoders of different bandwidth align in the null band |
| 11i | Soak | `sh scripts/soak.sh soak 90 4` | the last line reports 0 faults: no run hangs (each ends within an hour), no `dsd-measure` process is left after a run, and every `results.json` equals the first run's; see [Soak](#soak) |
| 11j | Growth across repeated runs (informational, not blocking until calibrated) | `python3 scripts/repeat-growth.py --runs 5` | five identical short runs in one process; resident memory and traced memory after run 1 stay under 48 MiB and 512 KiB, and do not climb on every later run; a breach does not fail the verdict until the bounds are calibrated; see [Memory gate](memory-gate.md) |
| 12 | Version and changelog | `dsd-measure --version` and `grep -n '^## 0' CHANGELOG.md` | the version equals `pyproject.toml` and the top changelog section |

## Class A at every output rate

These steps would have caught the 0.1.1 candidate's multitone and stopband faults above 44.1 kHz.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
python3 -m pytest -q -m slow tests/test_rereview_011.py -k "multitone_range or stopband_tones or not_measurable"
```

The tests run the reference decoder as a class A device at 44.1, 88.2, 176.4 and 352.8 kHz and check the multitone range, the stopband range and the "not measurable" rows of wide-band outputs.

## Cache, jobs and the gate

The speed paths must not change a number. The first run fills an empty cache, the second reads it, the third uses neither the cache nor worker processes.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
dsd-measure init speed.toml
DSD_MEASURE_CACHE_DIR=/tmp/dsdm-speed-cache dsd-measure run speed.toml --profile gate -o speed-cold
DSD_MEASURE_CACHE_DIR=/tmp/dsdm-speed-cache dsd-measure run speed.toml --profile gate -o speed-warm
dsd-measure run speed.toml --profile gate --jobs 1 --no-cache -o speed-serial
cmp speed-cold/reference-decoder/results.json speed-warm/reference-decoder/results.json
cmp speed-cold/reference-decoder/results.json speed-serial/reference-decoder/results.json
cmp speed-cold/reference-modulator/results.json speed-serial/reference-modulator/results.json
dsd-measure gate speed-cold/reference-decoder speed-warm/reference-decoder
rm -r /tmp/dsdm-speed-cache
```

The second run's last lines say "0 encoded". `tests/test_perf.py` holds the same promises for the other tests, for a command-line device and for an interrupted run.

## Other device conditions

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
python3 -m pytest -q tests/test_rereview_011.py -k "48k"
python3 -m pytest -q -m slow tests/test_rereview_011.py -k "late_device"
```

The first is a stub that writes 48 kHz PCM. The second runs the reference decoder 300, 1000 and 3000 samples late (and inverted) beside an aligned copy.

## Quick start in a fresh container

The README's Quick start, run from the release tree instead of from GitHub. The container starts from an empty Fedora image, so a missing package in the install line shows up here.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
sh scripts/container-check.sh quickstart
```

The `quickstart` mode installs the committed files of the tree with `pipx`, then runs `dsd-measure --version`, `dsd-measure quick ffmpeg --plan` and `dsd-measure quick ffmpeg`, and checks the last terminal line and the first line of `report/ffmpeg/index.md` for the `Result:` sentence. It takes about three minutes. The `selftest` mode is the older Quick start: `dsd-measure init`, `dsd-measure run suite.toml` and a listing of `report/comparison`, which holds `index.html`, `index.md` and `results.csv`; it takes about five minutes. After the release is public, repeat it once with the README's own line, `pipx install git+https://github.com/dsd-toolbox/dsd-measure`.

## The two-decoder example

The README's worked example measures ffmpeg and the built-in reference decoder with the same signals. FFmpeg comes from the Fedora `ffmpeg-free` package. The numbers it produces are not copied into any committed text.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
sh scripts/container-check.sh compare
```

The script cuts the example's suite out of the README itself, so the README is what is tested. It passes when `--plan` names both devices and the exact ffmpeg command line, the run exits 0, and `report` holds `ffmpeg`, `reference-decoder` and `comparison`.

## Null test smoke run

The null test needs a DSD file. The reference modulator makes one: the multitone signal of a run, as a DSF file.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
dsd-measure signals null-source --only multitone
dsd-measure null --source null-source/multitone.dsf --device reference@352800 --device reference@176400 -o null-report
```

The first device is the baseline. The two devices are the same decoder at two output rates, so the difference is only the extra filtering at 176.4 kHz: `null-report/index.html` shows a null depth of more than 140 dB below 18 kHz, about 104 dB in the 18 to 20 kHz band (the multitone holds only about -90 dBFS there, so the same small difference reads shallower; the resampler is not what limits it: the ceiling of the method for this pair of rates, measured on synthetic noise, is about 185 dB) and the depth band "d100" (100 dB or more).

## Docs checks

The shared DSD Toolbox docs tools, at the commit the `docs` workflow pins, run from a clone beside the release tree.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (needs the network and a clone of the docs tools)" -->
```sh
git clone https://github.com/dsd-toolbox/dsd-toolbox ../dsd-toolbox-tools
git -C ../dsd-toolbox-tools checkout 33e1b0308e4bb9890701d5e3bb857c9ce9fe110f
python3 -I ../dsd-toolbox-tools/tools/docs/docs_lint.py . --name dsd-measure
python3 -I ../dsd-toolbox-tools/tools/docs/docs_links.py . --name dsd-measure --external
python3 -I ../dsd-toolbox-tools/tools/docs/docs_facts.py check
python3 -I ../dsd-toolbox-tools/tools/docs/docs_run.py list --fail-unmarked
```

The link check fetches every external link with a few retries. The AES library, the AES standards page, ISO, the DOI resolver and some publishers refuse automated clients (HTTP 403), so the check does not fetch them: they are on the allow list in `.docs.toml` or in the shared list of the docs tools, each with its reason. Open each new or changed one in a browser, or search for its title and confirm that the page exists and is the cited work, then write "checked by hand" with the date in the results. The last command lists every command block of the README and the docs as run or skipped with a reason; the `docs` workflow runs the marked ones against the published release every week and after each release (see [Release](release.md)).

## Full profile at DSD256

The long records of the full profile are made, decoded and analysed in pieces. This step holds that at the highest rate: both halves of the reference chain at DSD256, full profile, one job, under a 4 GiB memory limit with no swap. Before 0.1.3 one stability hold alone needed tens of GB.

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (about an hour of CPU time)" -->
```sh
dsd-measure init dsd256.toml
sed -i 's/^adapter = "reference"/adapter = "reference"\ndsd_rate = 11289600/' dsd256.toml
systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0 nice -n 19 dsd-measure run dsd256.toml --profile full --jobs 1 --no-cache -o dsd256-report
```

## Soak

Repeats the full profile of the reference chain with four worker processes for 90 minutes (at least two runs; a run that has started is finished) and checks three things: a run that takes longer than `RUN_LIMIT` seconds (default 3600) is a hang, a `dsd-measure` process left after a run ended is a worker leak, and a `results.json` that differs from the first run's is drift. The candidate gate runs it as the job `soak`, a need of `candidate-gate / verdict` that starts right after `resolve`, beside the other jobs, because it is the longest job and its checks do not depend on a quiet runner; the workflow `soak-gate.yml` runs the same job weekly on main and by hand as an extra check. The script keeps only the first run's report; `soak-summary.txt` lists each run's exit status, time and process count.

<!-- docs-run: skip="release checklist for the maintainer, runs 90 minutes" -->
```sh
sh scripts/soak.sh soak 90 4
```

## Example reports

The committed reports in `examples/reference-chain` are regenerated for every release, with the full profile, on a machine that has nothing else running:

<!-- docs-run: skip="release checklist for the maintainer, run on the release tree (heavy, needs Podman and a lab host)" -->
```sh
nice -n 19 dsd-measure run examples/suites/ref.toml --profile full -o examples/reference-chain
```

Then check:

- `examples/reference-chain/reference-decoder/index.md` starts with the Conclusions block and "What was measured", and every report folder names the release version.
- The decoder and the modulator are two halves of one chain, so their columns agree: `tests/test_batch_011.py::test_example_columns_agree` compares SINAD, dynamic range, noise and multitone range and fails when they differ by more than their stated limits.
- `sh scripts/audit-public.sh` still passes, because the reports carry paths and names.

## Recording the results

Copy the table, add the commit, the machine (by CPU model), the date and the result of each step, and put it in the release pull request. A failing step is fixed on the branch and the whole plan runs again on the new head, not only the failing step.

## See also

- [Accuracy](accuracy.md): what `scripts/validate.sh` checks.
- [Reference tools](reference-tools.md): the pinned containers used by step 3.
- [Contributing](../CONTRIBUTING.md)
- [Changelog](../CHANGELOG.md)

The class B path (a command device that writes DSD256, read back from a DSF) has its own check, `sh scripts/mem-class-b.sh`: full profile at 44.1 kHz, one job, with the built-in modulator as the device; it fails when the peak resident memory is 20 GB or more (`LIMIT_KB` changes the limit). The candidate gate runs it in its own job `dsd256-class-b`, apart from `dsd256`, so that the two full runs do not share one 300-minute timeout.

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

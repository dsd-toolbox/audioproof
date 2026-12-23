[dsd-measure](../README.md) › [Documentation](README.md) › Memory gate (web UI and file analysis)

# Memory gate (web UI and file analysis)

The memory gate of the web UI and the file analysis, following the project's memory-testing standard (exact in-process referee, heap-flat after warm-up, a positive control that must fail, failure paths and hostile inputs, margins fixed from measured noise). Status: tests written; both margins are calibrated (three runs each on the test machine); no gate run has been made.

## Referee

`tracemalloc` in the process: exact, and it traces NumPy's buffers. RSS and `memory.peak` are never a condition. The server's request handlers run in the same process as the test (a thread per request); the analysis worker is a separate process in production, so the file analysis is measured as the library function it is.

## Conditions (`tests/heap_flat/test_heap_flat.py`)

| Condition | What is measured | Limit |
|---|---|---|
| Heap-flat, success paths | traced bytes after each conversion of `analyse_file` on a DSF, a DFF and a one-second file (DR not measured), after three warm-up conversions, at a quiescent point (`gc.collect()`); slope over the second half | at most `MAX_GROWTH` bytes per conversion and no single conversion keeps more than 64 KiB |
| Heap-flat, failure paths | the same for a file shorter than its header says, junk, a header with a prime rate ratio, a header that claims 2^62 samples; and an analysis stopped in the middle | the same, and a refused file allocates less than 4 MiB at its peak |
| Peak bound | peak traced bytes of one file analysis against the chunk: at most 24 bytes per sample of the longest chunk and channel plus 48 MiB; the chunk is capped (2^26 bits per channel) whatever the header says | the bound, and the peak must exceed 8 bytes per chunk sample (the bound is not vacuous) |
| Hostile headers | 1500 seeded mutations of real DSF and DFF headers (`HEAP_FLAT_FUZZ` raises the number): only `NotDsd`, `ValueError` or `OSError` may come out, and no parser allocates more than 2 MiB | exact |
| Server, success and error paths | eight requests per cycle (valid upload, junk, truncated and hostile uploads, broken JSON, missing CSRF, session, unknown run) against the same pattern on a bare stdlib `ThreadingHTTPServer` measured in the same process | our handlers keep at most 45 bytes per request more than the stdlib baseline (120 with fewer than 100 cycles) |

## Named causes of growth

- SciPy's array-API layer keeps a few bytes per call of `signal.firwin` and `signal.resample_poly` (3 to 6 bytes per call alone; 50 to 340 bytes per analysed file in the runs so far). Third-party.
- CPython's `ThreadingHTTPServer` keeps about 115 bytes per request (a stdlib-only server, no dsd-measure code, measured in the same process; the cause is inside CPython's per-request thread and `http.server` bookkeeping, not found further). That is why the server condition is a difference to the baseline and not an exact equality.

## Margins

**File analysis: calibrated.** Three runs of `HEAP_FLAT_N=100` on an idle test machine (head `a1add61`, Python 3.15.2, NumPy 2.5.5, SciPy 1.18.1, `tracemalloc`; 213, 214 and 216 s per run) gave these slopes in bytes per conversion (run 1 / 2 / 3): `good.dsf` 71.8 / 50.2 / 43.8; `good.dff` 36.3 / 4.2 / 6.2; the one-second file 4.2 / 0.0 / 5.4; an analysis stopped in the middle 6.2 / 9.4 / 53.0; the four refused files 0.0 in all runs (500 conversions each). The largest spread between runs is 53 bytes, so the margin is 3 x 53 = 159, fixed at **160 bytes per conversion** before any gate run. The planted leaks measured 4200 (4 KiB per conversion) and 3131 to 3150 bytes (inside `analyse_file`); the negative control 0.0. A 200000-case header mutation run passed in 8.6 s.

The tests use 160 only when `HEAP_FLAT_N` is at least 100; with fewer conversions (the default 12 of a development machine) the slope is noisier (51 to 339 bytes in four runs) and the quick check uses 1000. That is not the gate.

**Server handlers: calibrated.** Three runs of the server condition at `HEAP_FLAT_N=100` on the idle test machine (head `267938f`, Python 3.15.2; 92 s per run), bytes per request kept by our handlers beyond the bare stdlib server over 100 cycles of 8 requests: honest excess -0.4, 2.6 and 14.0 (spread 14.4), so the margin is 3 x 14.4 = 43.2, fixed at **45 bytes per request**. The planted handler leak (1 KiB per request) showed as 1140.2, 1154.3 and 1141.6 bytes of excess, far above it. With fewer cycles (the default 12 of a development machine) the limit stays at the provisional 120.

The smallest leak per conversion the gate can detect is the margin: 160 bytes per file analysis; for a handler the margin of 45 bytes per request over the stdlib baseline.

## Gate run (2026-11-27, test machine, head `122bd6d1`)

The gate is the run at **N = 100**: 17 tests passed (378 s). File analysis slopes: `good.dsf` 25.1, `good.dff` 21.4, the one-second file 44.7, a stopped analysis 0.0, the four refused files 0.0 over 500 conversions each, all under 160; server excess -4.0 bytes per request, under 45; positive control 4200.2, leak planted inside `analyse_file` 3131.5, planted handler leak 1142.2 of excess, the two near-threshold controls 525.0 bytes per conversion and 175.9 bytes per request of excess: all fail the gate as they must; negative control 0.0. The 200000-case header mutation run passed (11 s).

Runs at N = 10 (15 passed, 2 skipped) and N = 1 are smoke runs and not the gate: below 100 conversions the slope is dominated by cache filling (330.8 bytes for `good.dsf` at N = 10), so the provisional limits (1000 and 120) apply there, and the two near-threshold controls are skipped. The first N = 1 run failed 8 tests, because the slope of a single conversion is undefined (a division by zero in the test code) and the controls and the server condition cannot work on one conversion; it was reported as failed. Since then N = 1 checks only the one-shot bound (the conversion after warm-up keeps at most 4096 bytes; 600 to 1570 observed) and skips the controls and the server condition with that reason. Nothing changed for N of 3 or more.

**Second host** (head `77f8d68c`, an Intel i9-13900H with 20 CPUs, Python 3.14.10, idle): N = 100, 17 passed (278 s). Slopes: `good.dsf` 59.2, `good.dff` 9.4, the one-second file 4.2, a stopped analysis 2.0, the refused files 0.1 (limit 160); server excess 3.1 bytes per request (limit 45); planted leaks 4160.2, 3081.8 and 1108.1 of excess; near-threshold controls 446.7 bytes per conversion and 141.8 bytes per request of excess (both fail the gate); negative control 0.0; the 200000-case fuzz run passed. The widest honest values over both hosts are 59.2 (limit 160) and 3.1 (limit 45).

## Policy for the stdlib's per-request growth on a long-running server

CPython's per-request thread and `http.server` bookkeeping keep about 100 to 115 bytes per request (a bare stdlib server shows it at small N; about 2 to 5 bytes per request in the calibration runs at N=100, so most of it is cache filling). The UI is a local tool for one user; a page that stays open polls once per second only while a run is going. The worst case, 115 bytes per request with the page polling every second for 24 hours (86,400 requests), is about 10 MB; stopping and starting the UI clears it. It is not a leak of ours, nothing in the code works around it, and the gate does not count it (it measures the excess over the same stdlib server). If a deployment ever keeps the server up for weeks, the restart is the remedy.

## Positive controls (must fail)

Near each threshold too (run only at `HEAP_FLAT_N` of 100 or more, where the margins hold): a leak of about 400 bytes per analysis (2.5 times the 160) and one of about 120 bytes per request (2.7 times the 45) must each fail the gate.

`test_positive_control_*`: a leak of 4 KiB per conversion, the same leak planted inside the real `analyse_file` path (3000 bytes per file), and a handler that keeps 1 KiB per request; each must fail its check, and a flat function must pass. The controls run in every test run, so any change to the gate's helpers that blunts it fails at once.

## Not covered, and why

- The worker process and converter programs (separate processes): bounded by an address-space limit of 75 % of the physical memory and a 12-hour limit per run, not measured by this gate. A soak of many analyses in one worker would need a dedicated test machine.
- The soak of an hour or more with samples every N conversions, and the Valgrind and LeakSanitizer cross-checks of the C core: jobs for the test machine.
- Peak memory of the engine's measurement suite (the converter pages): not in this gate.

## Commands

As a CI job: `sh scripts/heap-flat.sh` (the gate: N=100, then the long fuzz run; exit status 0 only if all passed). By hand on the test machine: `HEAP_FLAT_N=1 pytest -q tests/heap_flat`, then 10, then 100 (`HEAP_FLAT_VERBOSE=1 pytest -q -s` prints each slope); calibration: three runs of N=100, record the slopes; fuzz: `HEAP_FLAT_FUZZ=200000 pytest -q tests/heap_flat -k mutated`.

## Growth across repeated runs (candidate gate row 11m)

`scripts/repeat-growth.py` runs one short suite (the reference decoder, quick profile) five times in one process (`--jobs 1`, no stimulus cache, so nothing runs in a worker) and reads resident memory (`/proc/self/statm`, current, not peak) and the `tracemalloc` total after `gc.collect()` after each run. Run 1 is the warm-up. The job fails if either figure after a later run is more than 48 MiB (resident) or 512 KiB (traced) above run 1, or if both rise on every run after the warm-up by more than 64 KiB in total. The bounds are stated first; they have not yet been calibrated over several runs. Until they are, row 11m is informational: the step has `continue-on-error`, so a breach does not fail the job or the candidate verdict, and the readings (`repeat-growth.json` in the artifact) are kept. Record the readings of several candidate runs, set the bounds from the margin, then remove `continue-on-error` so the row blocks. Run it by hand with `python3 scripts/repeat-growth.py --runs 5 --json growth.json`.

## See also

- [Web interface design](design/webui.md)
- [Command line options](options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

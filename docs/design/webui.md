[dsd-measure](../../README.md) › [Documentation](../README.md) › Web UI design

# Web UI design

Design of `dsd-measure ui`: a local browser front end to the same engine as the CLI. Open points are under [Later](#later).

## Users and flows

Users are audiophiles, reviewers and writers on macOS, Windows or Linux who should not edit TOML or use a terminal beyond starting the app. The CLI and TOML remain the CI and advanced path.

1. Start: `dsd-measure ui` prints a link and opens the browser.
2. Choose one of three pages (see [Pages](#pages-decided-2026-11-24)). On the converter page: pick a converter from the detected list, pick quick check or full analysis.
3. Run: progress with the test log; cancel at any time.
4. Report: the engine's own report page in the page, "Measured with dsd-measure x.y.z" line, save as zip.
5. Compare: tick two earlier measurements, see the figures side by side with the better figure marked. Later: overlay plots, and dynamic range comparison of two releases (the run record already keeps what it needs; see [Later](#later)).

## Architecture

```text
browser (plain JS/CSS, no build)  <--HTTP, 127.0.0.1-->  dsd_measure.webui.server (http.server)
                                                              |  validated ids and fixed choices only
                                                              v
                                          runs.py: one child process at a time
                                          python -m dsd_measure.webui.worker RUNDIR
                                                              |  run_suite(...)  (library API, same as `dsd-measure run`)
                                                              v
                                          RUNDIR/report/<device>/{index.html,results.json,...}
```

- One code path: the worker writes a suite file and calls `run.run_suite`, which the CLI also calls. The report is the engine's `index.html`, shown in a sandboxed iframe. The compare table uses `report.summary_rows`, the function behind the report's own summary table.
- The run is a child process so cancel is exact: the process group is ended. Only one run at a time (the measurement is CPU and memory heavy). A second start gets 409.
- State lives in the data directory (`~/.local/share/dsd-measure/ui`, the macOS and Windows equivalents, or `--data-dir`): `uploads/`, `runs/<id>/{spec.json,suite.toml,log.txt,status.json,report/}`. A run left "running" by a killed server shows as failed.
- Progress is polled once a second (`GET /api/runs/<id>`), not pushed: simpler, no WebSocket dependency. Progress is steps done out of at most 17 tests (class A and B skip different tests, so "up to").

## API

All paths need the session cookie. POST also needs the CSRF header. Errors are `{"error": text}`.

| Method and path | Purpose |
|---|---|
| `GET /?t=TOKEN` | exchange the launch token for the cookie, redirect to `/` |
| `GET /`, `/app.js`, `/style.css` | the page |
| `GET /api/session` | CSRF token, version, profiles, `only` (tests limit, advanced) |
| `GET /api/converters` | detected converters (`id`, `label`, `class`, `added`) |
| `GET /api/custom/kinds`, `POST /api/custom/choose`, `POST /api/custom`, `POST /api/custom/<id>` | user-added converters through the native file chooser (fixed templates, SHA-256 checked before every run; see [Web interface](../web-ui.md#add-a-converter-that-is-not-in-the-list)) |
| `POST /api/uploads?name=` | raw body; header-checked; the name is display only (directory part and control characters removed); returns `{id, name, format, rate, channels, seconds}` |
| `POST /api/analyses` | `{uploads: [id]}` (one or two) starts a file analysis, 202 `{id}` |
| `GET /api/runs/<id>/analysis`, `/spectrum.svg` | rows per file, DR, and the spectrum overlay of a finished file analysis |
| `POST /api/runs` | `{converter, profile, upload?}` returns 202 `{id}` |
| `GET /api/runs`, `GET /api/runs/<id>` | list; status, steps, log tail |
| `POST /api/runs/<id>/cancel` | end the run |
| `GET /api/runs/<id>/export` | zip of the report folder |
| `GET /api/compare?a=<id>&b=<id>` | summary rows of two finished runs |
| `GET /report/<id>/<device>/...` | report files (html, svg, csv, json, md only) |

## Security model

The UI is a local network server, so it is treated as an attack surface. Before merge it goes to the Security Auditor.

| Threat | Control | Test |
|---|---|---|
| Reachable from the network | binds a loopback IP only; `--host 0.0.0.0`, `::`, names and LAN addresses are refused with exit code 2 | `test_non_local_bind_refused*`, e2e |
| Other local users or pages | random 256-bit launch token in the URL, exchanged for an HttpOnly `SameSite=Strict` cookie (a value derived from the token by HMAC, so the token itself is not stored); the token is removed from the address bar | `test_no_cookie_*`, `test_wrong_*`, e2e |
| DNS rebinding | `Host` must equal `127.0.0.1:<port>` exactly | `test_wrong_host_*` |
| CSRF | POST needs `X-DSD-CSRF` (HMAC of the token, readable only through the cookie-authenticated API), a same-origin `Origin` if sent, and `Sec-Fetch-Site: same-origin` if sent; no CORS headers are ever sent | `test_post_*`, e2e cross-site page |
| Path traversal | the browser never sends a path: ids are 32 hex characters, validated before any path is built; report files are resolved and must stay inside the run's report folder, with an extension allow-list | `test_run_id_traversal`, `test_static_traversal`, e2e |
| Arbitrary file access | only uploads (stored under server-made names) and run folders are readable | |
| Command injection | converters come from a fixed table in `converters.py`, found on `PATH`; commands are argument vectors run without a shell (`Cli` adapter accepts a list); the suite file is written with escaped values | `test_cli_adapter_runs_argument_vector_without_shell`, `test_suite_text_*` |
| Hostile uploads | magic and header checked before the file is kept; size cap (8 GiB default); `Content-Length` required; the file is never executed or decoded in the server process | `test_upload_*`, `test_truncated_headers_*` |
| XSS from report content | app CSP `default-src 'none'; script-src 'self'`; the page builds the DOM with `textContent`; the report iframe is sandboxed (no scripts) with its own CSP | CSP header test |
| Caching and sniffing | `Cache-Control: no-store`, `nosniff`, `Referrer-Policy: no-referrer`, `frame-ancestors 'none'` for the app | |

Hardening after two independent reviews (a read-only code review on 2026-11-26 and the Security Auditor's verdict on #380; every point traced in the code first, each with a test in `tests/test_webui.py`, `tests/test_fileanalysis.py` or `tests/test_core_cache.py`):
- **Compiled core.** The reference modulator's C core is built into a per-user cache directory (0700, owned by the user, not a link; the library must be a regular file owned by the user without group or other write, else it is refused), by an atomic rename, and never loaded from the shared temporary folder (`tests/test_core_cache.py`).
- **Launch link.** It works once (the token is burnt at the first exchange; start the UI again for a new link); the login lasts 8 hours (cookie `Max-Age` and a server-side limit); the browser is started with a private local page that redirects to the link, so the token is not on a command line; on a shared computer the printed link is a password (the terminal text says so).
- **Hostile DSD headers.** Only DSD64 to DSD1024 rates are accepted (a prime ratio would make the decoder design a huge filter), the header must agree with the size of the file (checked at upload), and no decode or spectrum chunk exceeds 2^26 (decode) or 2^25 (spectrum) bits per channel, whatever the declared rate.
- **Memory of a run.** The file analysis keeps statistics, not the decoded signal (level and DR statistics are gathered chunk by chunk and equal the whole-signal ones, tested); the worker has an address-space limit of 75 % of the physical memory; a run is stopped after 12 hours; a run needs 1 GiB of free disk; only the last 50 finished runs are kept.
- **Disk and time of uploads.** At most 16 uploads and twice the per-file cap in total are kept (the oldest is deleted, after a new upload succeeded, never for a refused one), an upload needs its size plus 1 GiB of free disk (507 otherwise), uploads are deleted when their server stops (and those of dead servers when another starts), a client that sends nothing for 30 s is dropped and its partial file removed, a converter program's temporary files live in the run folder and are deleted when the run ends.
- **Cancel and exit.** Cancel sends SIGTERM to the worker's process group and, after a grace period, always SIGKILL to the group (a converter that ignores SIGTERM cannot outlive it); a worker whose server is gone ends its own group (parent watchdog); a plain kill or a closed terminal ends the server cleanly; a failing output reader marks the run failed. On Windows the group kill uses `taskkill /T`; `test_kill_tree_ends_the_grandchild` checks on each system that a worker's child process dies with it. The parent watchdog asks the system whether the server's process still exists (on Windows `os.getppid` keeps the old id after the parent ends, so the id alone shows nothing); `test_parent_watchdog_ends_the_worker_when_its_server_is_gone` kills the server and checks that the worker stops, on each system.
- **Errors and reports.** The run log never holds a traceback. The engine's own user messages (a tool that is missing or cannot read the test files, a bad name) and the file parser's refusals are shown in the run log and on the page; they can contain the one-line error output of an installed tool and names the user chose, and so possibly a path of that tool. Any other error shows only its type. A converter is recorded by its program name, not its path.
- **The data folder.** `--data-dir` is made absolute; a folder that already holds other files is refused (it is never chmod-ed or emptied); a folder made here is private (0700, umask 077); each server has its own upload folder. `--port` must be 0 to 65535.
- **Requests.** Non-ASCII credentials are refused (403) instead of raising; odd JSON is a 400; every handler is guarded; the body of every route is read before the answer, so nothing is left to be taken for the next request on a kept-alive connection.
- **Cookie.** It is named by port (`dsdm_<port>`), so another local server on another port cannot overwrite it. Browsers send cookies to every port of 127.0.0.1, so another local program that a user runs could still receive it; it cannot read the CSRF token from the page, but it can call the API with it while the login lasts. The Security Auditor does not require a header credential; the single-use link and the 8-hour life are the proportionate step.

Known limits: the token is shown in the terminal (not on a command line any more) and works once; between the start and the first use another local user who can read the terminal could use it. Any local user can reach the port, but needs the token or the cookie. There is no TLS on loopback. Uploads are checked by header and size only, not scanned.

## Dependencies

- Server and client: Python standard library, plain JS and CSS, no build step, no JS libraries. No new runtime dependency over the engine (numpy, scipy, matplotlib, pyyaml).
- Tests: `pytest` and `playwright` (extra `e2e`). Playwright is test-only.
- Engine change: `Cli` adapter accepts `command` as a list and then runs without a shell. No numeric result changes; strings keep the old behaviour. This also fixes Windows quoting for the UI path.

## Cross-platform

Paths use `pathlib`; the data directory follows each system's convention; cancel uses a process group on POSIX and `taskkill /T` on Windows; the engine presets use `.exe` through `shutil.which`. The end-to-end suite (`tests/e2e`) runs in the `E2E` workflow on GitHub's hosted runners: Linux (Chromium, Firefox, WebKit), macOS (WebKit, Chromium) and Windows (Chromium, Edge); the lab's own runners run the Linux part of the unit tests. It checks, on each system, the data folder convention and a folder name with spaces and a non-ASCII letter, the process-tree kill behind Cancel, finding a program as the system finds it (`.exe` on Windows), axe-core on every page and state (serious and critical findings fail), a 200 percent zoom view and forced colours. The engine itself lists Windows as WSL-only today.

## Accessibility

Skip link; everything reachable by keyboard (the drop zone opens the file chooser with Enter or Space); every control labelled; progress is a `<progress>` with a live status region; visible focus; light and dark palettes by `prefers-color-scheme`; the layout reflows to phone width with tables scrolling inside their own container. Text and focus-ring contrast of both palettes is checked by `tests/test_webui_contrast.py` (WCAG ratio at least 4.5 for text pairs, 3 for the focus ring).

## Test plan

- Unit (`tests/test_webui.py`, 38 tests, fast): bind refusal, token, cookie, host, CSRF, origin, methods, ids and traversal, upload checks, DSD header parser with truncated input, converter table, suite-text round trip, argument vector without a shell, a real run through the API with report, export and compare.
- File analysis (`tests/test_fileanalysis.py`, 16 known-answer tests): DR of a constant sine is 0 dB; a built signal reads 12.04 dB; second-highest peak; short tail dropped; rounding; DSF and DFF random access equals the written bits; truncated file refused; chunked decode equals whole decode (below 1e-9); a -20 dBFS sine reads -20.0 dBFS peak and -23.01 dBFS RMS; DSF and DFF give the same numbers; a 0 dB SACD sine reads 0 dB in the 20 Hz to 20 kHz band with noise rising through the ultrasonic bands; band-level arithmetic.
- End to end (`tests/e2e`, Playwright, `scripts/e2e.sh` and `.github/workflows/e2e.yml`): runs on Linux (Chromium, Firefox, WebKit), macOS (WebKit, Chromium) and Windows (Chromium, Edge). Tests include the three pages and arrow-key tab navigation; comparing two files (figures equal the library's, levels -20 and -26 dBFS, DR 0, the plot, the wording); one file; a file too short for DR; real drag and drop of a DSF; quick run; the UI run's `results.json` metrics equal those from `dsd-measure run` on the same suite; the figures in the report are the engine's; compare two runs; cancel a running measurement; bad input; keyboard order and labels; no horizontal scroll at 390 px; no access without token; a page on another origin can neither read nor start anything; forged POST; traversal over HTTP; non-local bind refused; and (`tests/e2e/test_platform_a11y.py`) data folder conventions, process-tree kill, axe-core checks, 200 % zoom and forced colours.
- The e2e suite limits each run to `tone_15k` and `polarity` (a few seconds) through `dsd-measure ui --only`; the cancel test limits to `levels`. The numbers are the real engine's, only fewer tests.
- WebKit: `DSD_E2E_BROWSERS=chromium,webkit` is supported, but the Playwright WebKit build does not launch on this RHEL 10 host, so only Chromium runs here.
- CI: `scripts/e2e.sh` (needs `PLAYWRIGHT_BROWSERS_PATH` pointing at installed browsers; about 40 s).

## Pages (decided 2026-11-24)

The UI has three clearly separated pages, chosen up front with plain-language names:

1. **Compare converters / encoders**: the flow above. Synthetic test signals, detected converters, quick or full, compare runs. Figures are properties of the converter.
2. **Compare files**: drop two DSD files (DSF/DFF; later two SACD images or tracks). dsd-measure analyses each file itself and shows them side by side. Figures are labelled as properties of the files, never of a converter. Base for comparing two releases of one album.
3. **Analyse one file or SACD image**: the dynamic range of one file, or of a whole SACD image per track and per album, with the same file-analysis engine.

The drop zone therefore moves from page 1 (where it had no role) to pages 2 and 3. Page 1 no longer takes a file.

### File analysis (new engine work: `dsd_measure.fileanalysis`)

What is measured, per file and per channel:
- **Level**: peak and RMS of the file decoded to 44.1 kHz PCM by the reference decoder (same decoder as the converter tests), in dBFS and dB SACD (0 dB SACD is -6.02 dBFS, as in `levels.py`).
- **Dynamic range**: see below.
- **Spectrum and ultrasonic noise shaping**: averaged power spectrum of the DSD bitstream itself (Welch, 2^16 points), from up to 30 s of the file taken in evenly spaced windows; band levels for 20 Hz to 20 kHz, 20 to 50 kHz, 50 to 100 kHz and above 100 kHz, in dB relative to the power of a 0 dB SACD sine.
- Provenance: file SHA-256, format, rate, channels, length, engine and reference chain versions.

Long files are read and decoded in chunks with overlap so memory stays bounded; a known-answer test shows the chunked decode equals the whole-file decode.

**Dynamic range definition.** The DR figure is the "DR" method of the Pleasurize Music Foundation (the "DR meter" of Janne Hotakainen and Pleasurize Music, 2008, as used by the Dynamic Range Database), because it is the figure reviewers and audiophile forums quote for albums, so a number from dsd-measure can be read next to theirs. Steps as implemented here: per channel, 3 s blocks (a final shorter block is dropped); RMS per block with the +3.01 dB convention (`sqrt(2 * mean(x^2))`), peak per block; the RMS of the loudest 20 % of blocks (square root of the mean of their squared block RMS values, at least one block); the second-highest block peak; DR of a channel is 20 log10(second peak / loudest-20 % RMS); the file DR is the mean over channels, shown to 0.1 dB and rounded to an integer in the DR column; an album's DR is the mean of the rounded track values, rounded. dsd-measure's implementation is written from the published description and is not checked against the original meter, so it can differ by one DR step on real music; the report says so. The statement used in reports is "measures DR N (Pleasurize Music Foundation method, dsd-measure implementation) on the file decoded to 44.1 kHz PCM". It is a property of the file, not of a converter, and it says nothing about quality.
Not used, and why: EBU R128 loudness range (LRA) and PLR measure different things (loudness distribution; peak to integrated loudness) and need K-weighting; they can be added next to DR later.
Known-answer tests: a constant sine reads 0 dB; a built signal with known block RMS and peaks reads 12.04 dB; a modulated sine reads its level; chunked equals whole decode.

### SACD images

Read through the toolbox's own library, [pysacd](https://github.com/dsd-toolbox/pysacd), not new parsing code. Status: not started. The file-analysis engine takes a stream of DSD samples per track, so adding SACD images means a reader that yields tracks, nothing else.

## Later

- Overlay plots in compare (needs the engine to persist plot arrays, for example as `.npz`, not pickles).
- Dynamic range comparison of files (depends on the open question).
- Converters come from the engine's own presets (FFmpeg, dsd2pcm, SoX), so the UI and `dsd-measure quick` agree; sacd_extract is not a converter and is never offered. A tool that cannot read the test files (for example a SoX without DSF support) stops the run with its message.
- Packaging and installers (issue #2): the UI starts with one command and needs no extra files beyond the package data.
- The report footer says "Made with dsd-measure"; the UI adds the "Measured with dsd-measure x.y.z" line itself. Moving it into the report is a small engine change.

## See also

- [Design](../design.md)
- [Command line options](../options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

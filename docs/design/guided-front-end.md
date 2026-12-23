[dsd-measure](../../README.md) › [Documentation](../README.md) › Guided front end: plan

# Guided front end: plan

How dsd-measure becomes usable by a macOS or Windows user who is not a programmer: no terminal, no TOML, no file editing. Tracks issue 4 (installers and a guided front end) and the packaging item 126. The engine, the CLI and the suite file stay the advanced and CI path.

## Where we start

Most of the front end exists. `dsd-measure ui` (see [Web UI design](webui.md)) serves a page on 127.0.0.1 and opens the browser. It lists detected converters, offers Quick check or Full analysis, shows progress with cancel, shows the engine's own report, exports a zip, compares two runs, and analyses one or two DSD files. The browser never names a path or a command; the server runs presets without a shell. The security model, the accessibility basics and Linux end-to-end tests are in place.

What stops a non-programmer today:

1. The UI starts from a terminal command, after a Python install and, on a Mac, Homebrew and a compiler. (Packaging, item 126.)
2. Converter detection looks only on `PATH` and only for three presets (FFmpeg, dsd2pcm, SoX). A Mac app started from the Dock does not see Homebrew's folder, and Windows users keep tools in folders that are not on `PATH`. (Adding a converter that is not a preset without `--command` is now implemented in G2.)
3. Nothing explains a missing tool, a stopped server or a failed run in plain words.
4. Previous results are a flat list of the last 50 runs; they have no names and cannot be deleted or found on disk.
5. Cross-platform end-to-end tests now exist in `.github/workflows/e2e.yml` and `tests/e2e/test_platform_a11y.py` (G4); Safari itself and manual screen-reader passes are not automated.

## Shape: a local web page, not a native window

Recommendation: keep the local web UI and add a thin launcher; do not build a native window.

| | Local web UI (keep) | Native window (webview or toolkit) |
|---|---|---|
| New code | launcher only | a second front end or a wrapper around the first |
| Dependencies | none beyond the engine | a webview package or a GUI toolkit per platform (WebView2 on Windows, WebKit on macOS), more to ship and patch |
| Works offline | yes, standard library server, no JS libraries, no build | yes |
| Accessibility | the user's own browser, zoom, high contrast and screen reader | depends on the wrapper; often worse |
| Tests | Playwright on Chromium, WebKit and Firefox, already running on Linux | a driver per platform, hard in CI |
| Security work done | token, CSRF, host, CSP, loopback, audited | would need redoing for any embedded page |

Reasons: the page and its audited security model exist and work; a browser gives the best accessibility for free; an extra window adds dependencies and a test matrix for no new capability. The cost is that the user sees a browser tab and a small background process, so the launcher must make that feel like an app: double-click to open, a Quit button on the page, a clear page when the process has stopped.

A native window can be revisited later as a wrapper over the same server if testing with users shows the browser tab confuses people. Nothing in this plan blocks it.

## User flow

1. Open "dsd-measure" from the Start menu, Launchpad or Applications folder. The browser opens on the home page. A second launch reuses the running one.
2. Home: three plain choices (measure a converter, compare two files, analyse one file). First run shows a short "what this does and does not tell you" text.
3. Converter: the page lists what it found, each with its version, plus the built-in reference. Missing common tools show "Not found", with a short install help page for the platform. "Add a converter..." opens a native file chooser on the user's computer (see below), then asks for a name. Then Quick check (minutes) or Full analysis (much longer), with the time stated in words.
4. Run: progress, the current step in words, Cancel. Closing the tab does not stop the run; reopening shows it.
5. Report: the engine's report page, Save report (zip), Open the folder holding it.
6. Previous results: named, dated, searchable by converter, with Compare two, Run again with the same settings, Delete.
7. Quit: a button that ends the server; the page then says it has stopped and how to start again.

## Mapping choices onto the suite model

The UI writes the suite file itself, as `webui.runs` does now; the user never sees it.

| Choice | Suite model |
|---|---|
| Converter from the list | a `[[device]]` table naming the engine preset (`adapter = "ffmpeg"` and so on) or the reference chain |
| Added converter | a `[[device]]` with `adapter = "cli"` and a command held as an argument vector (never one string), from a fixed template per kind of tool (see below) |
| Quick check, Full analysis | the existing `quick` and `full` profiles |
| (hidden) number of workers, memory cap, tests limit | engine defaults; `--only` stays an advanced command-line option |

Advanced settings are not added to the UI in this plan. "Everything the suite file does" is out of scope on purpose: the people this is for need the two profiles. A "Show the suite file" read-only view in the report lets an advanced user reproduce the run on the command line.

### Choosing a converter that is not a preset

The browser cannot give a path (a web page sees only a file's name and bytes) and the design rule is that the browser never names a path or a command. So the server asks the operating system for it: a native file chooser opened by the local server (tkinter's dialog where Python ships it, the platform's own chooser otherwise), started only by a CSRF-checked request from the page. The chosen program is stored in the user's settings file under a server-made id, with its name, size and hash. The page then refers to the id only. The kind of tool is picked from a short fixed list ("converts DSD files to WAV: input then output", "ffmpeg-like", "sox-like"), each a template of arguments; there is no free-text command in the UI. The first run of an added program shows a plain warning that it will be executed on the user's files.

## Detection

- One detection function per platform, in `webui/converters.py`: `PATH`, then the usual places: Homebrew (`/opt/homebrew/bin`, `/usr/local/bin`) and MacPorts on macOS; Program Files, the winget and Scoop shims, Chocolatey's bin and the folder next to the app on Windows. A GUI-started app has a shorter `PATH` than a terminal, so the macOS list is explicit.
- The version is read with `-version` or `--version` and shown, with a short timeout and without a shell.
- A tool found but unable to read DSF (for example a SoX built without it) is marked before a run: a one-second probe on a tiny generated file.
- Tests: pure functions that take a `which`-style callable and a directory listing, run on all three platforms, plus a test per platform on the real runner.

## Security

The existing model applies unchanged: loopback bind only, single-use launch token, `HttpOnly` `SameSite=Strict` cookie, exact `Host`, CSRF header, same-origin `Origin` and `Sec-Fetch-Site`, strict CSP, ids instead of paths, no shell. New surface and its controls:

| New surface | Control |
|---|---|
| Native file chooser | only started by an authenticated, CSRF-checked POST; one at a time; the result never goes to the page except as an id and a display name; cancel returns nothing |
| Stored converter programs | user settings folder, owner-only permissions; the stored hash is checked before every run and a changed program asks again; a program is never run by anything except a run that names its id |
| Settings and results folder | the existing rule: a new or empty folder, private permissions, never a folder that already holds the user's files |
| Open the report folder | the server opens a folder it made, chosen by run id; never a path from the page |
| Launcher | it does not widen the bind; when a server is already running it only opens the browser on a fresh single-use link, handed over through the running server's own local control file in the settings folder (owner-only), not on a command line |
| Delete | by id; only inside the results folder |

Each milestone that touches these goes to the Security Auditor before merge.

## Accessibility

Keep the present base (skip link, keyboard-only use, labelled controls, a live status region, visible focus, light and dark palettes, contrast tests, reflow at phone width). Add:

- an automated axe-core run in the end-to-end tests on every page and state, failing on serious or critical findings;
- a written screen-reader pass (VoiceOver on macOS, NVDA on Windows) for the main flow, repeated for each release, recorded in the release test plan;
- text at 200 percent zoom and in forced-colors mode checked in the end-to-end tests;
- plain-language copy at a reading level for non-specialists, with the technical terms explained once on the page and linked to the user guide.

## Packaging

Item 126 builds the prebuilt C core, the platform wheels and the macOS and Windows x64 installers. This plan adds what the installers must carry for the UI:

- the web UI files are package data already (`webui/static/*`), so the wheel carries them;
- a launcher entry point declared as a GUI script (no console window on Windows), which starts the server, opens the browser and exits the launcher process;
- the Start menu entry and the macOS app bundle run that launcher; the app icon is the project icon;
- Windows: per-user installer, no administrator rights, unsigned, with a published SHA-256 checksum next to it until the code-signing token arrives; the install page shows how to check the checksum;
- macOS: the app bundle is signed and notarised with the existing Apple Developer ID;
- no network access at run time: the installers carry Python and every dependency; ffmpeg and the other converters are not bundled (licences, size), so the detection and help pages above are the way to get them;
- an uninstall removes the program and leaves the user's results folder, and says so.

## Testing

| Level | What | Where |
|---|---|---|
| Unit | detection, templates, settings store, chooser handler with a fake chooser, launcher single-instance logic | the normal CI job and the Windows and macOS runners |
| End to end | the existing Playwright suite, run on Linux (Chromium, WebKit, Firefox), macOS (WebKit and Chromium) and Windows (Chromium and Edge), including axe-core | the CI runners and the public repository's hosted macOS and Windows runners |
| Quick start | the packaged app on each platform: install, launch, run Quick on the reference chain, open the report (item 127) | release workflow and manual dispatch |
| Manual | VoiceOver and NVDA pass; a person who is not a developer follows the install page | each release, recorded in the release test plan |

The Quick run in end-to-end tests uses `--only` as today, so a leg takes about a minute; the Quick start of item 127 runs the real Quick profile.

## One app for the toolbox

Decided: the combined application ships as **dsd-toolbox**, built from this web UI. "dsd-measure" stays the name of the measurement engine, its CLI and the Measure pages. A person who installs an app to convert or copy discs should not have to install something called a measurement kit.

### What the app contains

| Page | Does | Program it runs |
|---|---|---|
| Measure, Compare files, Analyse one file | as today | dsd-measure engine (in the app process) |
| Convert (G7) | DSD to PCM | dsd2pcm |
| Upsample (G8) | PCM or DSD to DSD128 or DSD256, or to higher-rate PCM | the upsampler |
| Copy a disc (G9) | SACD image or a PS3 or player running SACD Ripper to DSF, DFF, FLAC or an ISO | pysacd |

Each tool's page follows the same pattern, shared code in the UI: add input files (drag and drop, or the G2 server-side chooser); pick a preset from a short list in words; pick an output folder (server-side chooser, G2); add to the queue. The queue runs one heavy job at a time (the engine's present rule, kept for all tools); each item has its own progress, Cancel and Retry; a finished item offers "Measure this result" (a Quick check of the output on the Measure pages) and "Open the folder".

### Presets and fixed templates

A preset is a name, a plain description and a fixed set of options (for a command line, a fixed argument vector) with typed holes (input path, output path, a rate from a closed list). The browser sends a preset id and ids of inputs; the server fills the holes with server-made paths. No free-form flags, no shell, no path from the page. The upsampler and dsd2pcm tools have the options (`--rate`, `--order`, `--cutoff`, `--gain`, `--format`, `--out-dir`, `--jobs`) that the presets set. Progress comes from the upsampler's `--json` events (percent every 5 %, a done event per file with limited and clipped counts), which the page shows in words, and a warning when samples were limited. For pysacd, `pysacd toc --json` gives disc info and `pysacd convert` the output (`-f dsf|flac|wav`, `-a stereo|multichannel|both`, `-o` folder); G9 confirms the exact templates against the pysacd release it bundles.

### Licence

The app, dsd-toolbox, is licensed GPL-3.0-or-later. The components keep their own licences, unchanged, and are compatible with it:

| Component | Licence | Relation to the app |
|---|---|---|
| dsd-toolbox app (UI, queue, launcher) | GPL-3.0-or-later | the combined work |
| pysacd | GPL-2.0-or-later | imported or run; "or later" lets it be used under GPL-3.0 inside the app |
| sacdfs | GPL-3.0-or-later | not part of the app now (see below); would be compatible |
| dsd-measure | MIT OR Apache-2.0 | a library dependency; its Apache option is compatible with GPL-3.0 |
| dsd2pcm, the upsampler | MIT OR Apache-2.0 | library or program, as the app needs |

Because we hold the code, nothing has to be relicensed: the permissive libraries stay as they are and anyone can use them in a permissive project, and only the app that combines them with GPL code is GPL. The one thing to do is to keep the web UI code in dsd-measure under its present licence for `dsd-measure ui`; the copy that moves into the app repository is the app's GPL code. Consequences and rules:

- The app may import and link the libraries directly. Prefer the library API where one exists (pysacd's Python API for ISO and PS3 reading gives real progress and disc information; dsd2pcm and the upsampler have C or Rust APIs, and their command lines remain the fallback with `--json` progress). Command lines are used where an API is missing or where a separate process is wanted for isolation or exact cancel (a child's process group can be killed; a library call in the app cannot), not for licence reasons.
- Presets stay fixed: the browser still sends a preset id and ids, never flags or paths, whichever way the tool is called.
- Installers carry the GPL-3.0 text, the notice of each bundled component under its own licence, and an offer of the corresponding source, which is the public repositories at the tagged versions (the install page links them).
- Checked in CI: a licence test lists every component in the installer and every Python and native dependency of the app and fails on a licence outside the allow-list (GPL-3.0-or-later compatible: MIT, Apache-2.0, BSD, ISC, PSF, LGPL, GPL-2.0-or-later, GPL-3.0-or-later; GPL-2.0-only or a licence with an advertising or patent clause is refused); a test fails if a bundled program has no licence file and notice entry; a test fails if the source offer link is missing from the install page. The dependencies of pysacd and the other components (for example the FLAC and tagging libraries) are included in that list at G9.
- dsd-measure itself must not import the app or any GPL component; a test in dsd-measure checks its imports, so the permissive engine stays usable on its own.

### Memory, time and disk (measured 19 Dec 2026)

The upsampler streams, so its memory is small and does not grow with the album. Release build of the 0.1.1 sources, stereo 44.1 kHz 24-bit WAV to DSD256, 32-thread machine:

| Input | Mode | Peak memory | Wall time | Output |
|---|---|---|---|---|
| 5 min | all threads | 66 MB | 26 s | 0.85 GB |
| 5 min | `--single-thread` | 16 MB | 65 s | 0.85 GB |
| 20 min | all threads | 67 MB | 105 s | 3.4 GB |
| 2 min, six channels, 96 kHz | all threads | 174 MB | 12 s | not recorded |

So a 45 minute stereo album at DSD256 is about 7.6 GB on disk and a few minutes of work on a many-core machine (about 3 CPU-seconds per second of audio, so on 4 cores roughly 0.75 of real time). The earlier figure of tens of gigabytes belongs to dsd-measure measuring a DSD256 output in the full profile (item 196), not to the conversion. Limits and warnings that follow:

- Convert and Upsample: check free disk before each item (output size is known from length, rate and channels) and refuse with a plain message when it does not fit; show the estimated size and a time estimate in words before the item starts; warn above 20 GB of output; six-channel input scales the output by three.
- Job concurrency: one heavy job at a time, threads capped to leave the machine usable (`--jobs 1` and a thread cap for the page's own preset).
- "Measure this result": a Quick check of a DSD256 output is offered from G7 on; a Full analysis of a DSD256 file is not offered on small machines until item 196 (memory bounded by block) has merged, and the page says why. G7 and G8 depend on item 196 only for that button; the rest ships without it.
- Recheck: G8 repeats the measurement with six channels and a full album on the release build before the limits are fixed.

### SACD copy (G9)

pysacd reads an ISO, or a PS3 or other player running SACD Ripper over the network (see its [network protocol](https://github.com/dsd-toolbox/pysacd/blob/master/docs/ps3-protocol.md)). The page: enter the player's address (host and port, default 2002), Check connection (reads the table of contents only), show disc info (title, artist, tracks, stereo and multichannel areas), choose stereo, multichannel or both, choose the output (DSF, DFF, FLAC, or an ISO of the whole disc), queue, progress, Cancel. A cancelled copy removes its partial output.

Network safety: the app connects only to the address the user typed, only on that page, with connect and read timeouts, through pysacd; the app adds no listening port (the player listens, the app is the client); an address is accepted as host or IP and port only, refusing URLs and anything with a path; a note says the protocol has no authentication or encryption, so use it on a trusted network. The page says the copy is for personal use. pysacd already treats everything the server sends as hostile and bounds it; the app adds the address check and its own timeout and cancel.

### Later candidates, and why not now

- **sacdfs mounting.** It needs a FUSE driver (macFUSE) or WinFSP installed with administrator rights, a long-running daemon outside the app's lifetime, mount-point management and a separate daemon and installer. That is a different product shape from a page of jobs. It stays a later candidate once the three job pages ship and users ask for it.
- **SACD image extraction beyond G9** (disc image tracks as pages 2 and 3 of the web UI design): the file-analysis engine reads tracks through pysacd, which would be an import. It becomes possible once pysacd is a direct dependency of the app (G9); later.

### Where the code lives

Recommendation: a new repository, `dsd-toolbox-app`, created at G6 by moving the `webui` package with its history (git subtree), with dsd-measure as a dependency used as a library for the Measure pages.

- For: the app has its own name, release cadence and installers; the app is GPL-3.0-or-later and holds the GPL components, so a repository of its own keeps that licence, the notices and the licence checks apart from the permissive engine, whose releases are gated by measurement validation; dsd-measure stays a small Apache-2.0 engine that people also use in CI.
- Against: a move costs a few days (CI, runners, docs, history). It is cheaper before G6 than after, because installers, signing and the Windows and macOS legs are built in G6.
- Until G6: G1 to G5, G7 and G8 stay in dsd-measure. Code for the tool pages is written in a separate subpackage with one narrow interface to the engine (`run_suite`, `summary_rows`), so the move is mechanical. Nothing waits for the move; if the move is delayed, the installers can be built from dsd-measure with the same layout.

Installers of item 126 ship the dsd2pcm, upsampler and pysacd programs (G6) next to the launcher; Windows unsigned with checksums until the token arrives, macOS signed with the existing identity.

## Milestones

Each ships something a user can use and ends in a pull request that passes the gates.

| | Milestone | Done when |
|---|---|---|
| G1 | Find the user's converters | detection covers the usual macOS and Windows places and shows versions; "not found" help pages; a tool that cannot read DSF is flagged before the run; unit tests pass on Linux, macOS and Windows; user guide updated |
| G2 | Add any converter without a terminal | **Implemented** (`src/dsd_measure/webui/custom.py`, documented in [Web interface](../web-ui.md#add-a-converter-that-is-not-in-the-list)): native chooser, fixed templates, stored settings with hash check, warning on first run, security tests |
| G3 | Start it like an app | GUI-script launcher, single instance, Quit button and stopped page, log file for support, port-in-use handling; works from a Dock or Start menu shortcut made by hand; tests for the launcher logic on all three systems |
| G4 | The UI tested on all three systems | **Workflow and tests added** (`.github/workflows/e2e.yml`, `tests/e2e/test_platform_a11y.py`, `docs/design/webui.md`): Playwright on Linux, macOS and Windows with axe-core, 200 % zoom and forced colours |
| G5 | Results you can keep | named runs, delete, run again with the same settings, Open folder, a "suite file used" view; plain-language progress and errors; first-run help; copy reviewed |
| G6 | Ships in the installers | the installers of item 126 install the launcher, the Start menu entry or app bundle and the icon, and the dsd2pcm, upsampler and pysacd programs with their licences and notices; the app is named dsd-toolbox and its code is moved to its own repository (see Where the code lives); install, launch and Quick run are tested per platform (item 127); install page rewritten for non-programmers; checksum instructions |
| G7 | Convert page | the Convert page works as described in One app for the toolbox: presets, queue, per-item progress, cancel, retry, output folder, measure-this-result; disk and time checks; tests on all three systems; depends on G1, G2 and (for the Full-profile button only) item 196 |
| G8 | Upsample page | the same for the upsampler, with the memory and disk limits rechecked on a full six-channel album; depends on G7's shared queue |
| G9 | Copy a disc | ISO and PS3 or player copy through pysacd as described; connection check, disc info, formats, queue; address and timeout rules tested against a simulated player; Security Auditor verdict; the licence checks in CI |

G1 to G5 need no installer and can start now on branches; the 0.1.4 freeze holds merges only. G6 needs the wheels and installers of item 126. G7 to G9 need G1 and G2 (detection and the file chooser) and are started when those have merged. A native window and sacdfs mounting are not part of this plan.

## See also

- [Web UI design](webui.md)
- [Install](../install.md)
- [Design](../design.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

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

## Milestones

Each ships something a user can use and ends in a pull request that passes the gates.

| | Milestone | Done when |
|---|---|---|
| G1 | Find the user's converters | detection covers the usual macOS and Windows places and shows versions; "not found" help pages; a tool that cannot read DSF is flagged before the run; unit tests pass on Linux, macOS and Windows; user guide updated |
| G2 | Add any converter without a terminal | **Implemented** (`src/dsd_measure/webui/custom.py`, documented in [Web interface](../web-ui.md#add-a-converter-that-is-not-in-the-list)): native chooser, fixed templates, stored settings with hash check, warning on first run, security tests |
| G3 | Start it like an app | GUI-script launcher, single instance, Quit button and stopped page, log file for support, port-in-use handling; works from a Dock or Start menu shortcut made by hand; tests for the launcher logic on all three systems |
| G4 | The UI tested on all three systems | **Workflow and tests added** (`.github/workflows/e2e.yml`, `tests/e2e/test_platform_a11y.py`, `docs/design/webui.md`): Playwright on Linux, macOS and Windows with axe-core, 200 % zoom and forced colours |
| G5 | Results you can keep | named runs, delete, run again with the same settings, Open folder, a "suite file used" view; plain-language progress and errors; first-run help; copy reviewed |
| G6 | Ships in the installers | the installers of item 126 install the launcher, the Start menu entry or app bundle and the icon; install, launch and Quick run are tested per platform (item 127); install page rewritten for non-programmers; checksum instructions |

G1 to G5 need no installer and can start now on branches; the 0.1.4 freeze holds merges only. G6 needs the wheels and installers of item 126. SACD images (pages 2 and 3 of the web UI design) and a native window are not part of this plan.

## See also

- [Web UI design](webui.md)
- [Install](../install.md)
- [Design](../design.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

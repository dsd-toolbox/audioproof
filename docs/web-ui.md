[dsd-measure](../README.md) › [Documentation](README.md) › Web interface

# Web interface

Measure and compare in your browser, without editing any file. The interface runs on your own computer and is the same engine as the command line, so the numbers are the same.

## Start

<!-- docs-run: skip="starts a server and opens a browser; it runs until stopped" -->
```sh
dsd-measure ui
```

Your browser opens on a page at `http://127.0.0.1:<port>/`. If it does not, open the link printed in the terminal; it contains a token, works once and only on this computer, and the login lasts 8 hours. On a computer shared with other people, treat the printed link as a password. Keep the terminal open while you use the page and press Ctrl+C to stop. Uploaded files and reports are kept in a folder in your user data directory (`--data-dir` changes it; it must be a new or empty folder, never one that already holds your files).

`dsd-measure ui` listens on the loopback address only and refuses any other `--host`. Other computers on your network cannot reach it.

## The first time

The first time you open the page it explains in a few lines what dsd-measure does and does not tell you: the figures describe the converter, not how it sounds, and everything stays on your computer. Press **Got it** and it is not shown again; **Show the introduction again** at the bottom of the page brings it back.

## Three pages

Choose one with the tabs at the top (arrow keys work too).

### Compare converters / encoders

Measures a converter or encoder with dsd-measure's own test signals. dsd-measure looks for FFmpeg, dsd2pcm and SoX on `PATH` first, then in the usual places: Homebrew (`/opt/homebrew`, `/usr/local`) and MacPorts (`/opt/local`) on macOS, which an app started from the Dock does not see on `PATH`; Program Files, winget, Scoop and Chocolatey on Windows. Next to each tool found the page shows its version and whether it read a one-second test DSF file (a build that did not is marked with a warning; the run is still allowed). A tool that is not found is listed under **Not found** with a short install hint for your system. Pick one from the list (the built-in reference decoder and modulator, plus FFmpeg, dsd2pcm and SoX when they are installed; they run with the same settings as `dsd-measure quick ffmpeg` and the like. A tool that cannot read the test files stops the run with the tool's own message), pick **Quick check** (minutes) or **Full analysis** (much longer) and press **Run measurement**. Under the choice the page says in words how long each takes (a quick check a few minutes, a full analysis often an hour or more). While it runs, the page says what is being measured in plain words, which test it is on and about how long is left; **Details** shows the program's own log. **Cancel** stops the run. If it does not finish, the page says why in a sentence and what to try. The report appears in the page, with **Save report (zip)** and **Open the report folder**, which shows the folder in your file manager. Tick two earlier measurements and press **Compare the two selected** to see their figures side by side; the better figure in a row is marked, and a figure within 6 dB of the reference floor may be limited by the measurement. These figures are properties of the converter.

### Earlier measurements

Every finished measurement is saved in **Earlier measurements**, newest first, until you delete it. For each one:

- **Name** it (type a name, press **Save name**), for example "before the firmware update". A named result is never deleted to make room for a new one.
- **View** shows its report again; **Open report folder** opens the folder on your computer.
- **Run again** starts a new measurement with the same converter and profile (and the same tests, if the page was started with `--only`). The old result stays.
- **Suite file used** shows, read only, the suite file the measurement ran with, the same text you could give to `dsd-measure run`. The page writes it for you; you never have to edit one.
- **Delete** removes the result and its report from your computer, after asking.

The page keeps up to 50 results by default. **Keep up to** lets you choose 10, 25, 50, 100 or 200. When that many are saved and you start another measurement, the page tells you which results would be deleted (the oldest ones you have not named) and asks first: delete them and start, keep more results and start, or do not start. Nothing is deleted before you agree. A measurement that did not finish, or was cancelled, is listed too, so you can delete it or run it again.

### Compare two files

Drop two DSD files (DSF or DFF) into the two boxes, or press Enter in a box to choose a file, then press **Compare the two files**. dsd-measure analyses each file itself and shows peak and RMS level, dynamic range and the level of the bitstream spectrum in four bands, with a spectrum plot of both. These figures are properties of the files, not of a converter. Use it to compare two releases of one album.

### Analyse one file

The same analysis for one file. SACD images, per track and per album, are not available yet.

### Add a converter that is not in the list

Press **Add a converter ...** under the list. Your computer's own file chooser opens; pick the program (not a DSD file). The page never sees where the program is: it shows only the program's name. Then give the converter a name and say how the program is used:

- *The program takes the DSD file, then the WAV file to write*: `program input output`;
- *Works like FFmpeg*: `program -v error -y -i input -c:a pcm_f32le output`;
- *Works like SoX*: `program input -b 32 -e floating-point output rate -v 352800`.

These are the only forms; there is no box to type a command into. For any other form of command use `--command` on the command line (see [options](options.md)).

The first run of an added program shows a warning: the program will run on your computer with your permissions, on test files that dsd-measure makes. Confirm to go on. The program's size and SHA-256 are kept in `converters.json` in the data folder (readable by you only). Before every run the program is hashed again; if it changed (for example after an update), the page says so and asks again, and nothing runs until you confirm. If the program is gone, remove it from the list and add it again. **Remove** next to an added converter takes it off the list; the program itself is not touched.

If this computer has no file chooser dsd-measure can open (Python without Tk; on macOS, `osascript`; on Linux, `zenity` or `kdialog`), the page says so; use `--command` instead.

The check is made just before the run starts. A program replaced in the moment between the check and the start is not caught: keep programs in folders only you can write to.

## What the file figures mean

- **Peak and RMS** are of the file decoded to 44.1 kHz PCM by the reference decoder, in dBFS and in dB SACD (0 dB SACD is -6.02 dBFS).
- **DR** is the Pleasurize Music Foundation dynamic range method (3 s blocks, the loudest 20 % of them, the second-highest peak). dsd-measure's implementation is written from the published description and has not been checked against the original meter, so it can differ by one step on real music. A file shorter than one 3 s block gets no DR.
- **Spectrum bands** are the power of the DSD bitstream in 20 Hz to 20 kHz, 20 to 50 kHz, 50 to 100 kHz and above 100 kHz, in dB relative to the power of a 0 dB SACD sine. Noise shaping moves quantisation noise up in frequency, so the upper bands are higher.

The definitions are in the [design](design/webui.md).

## Troubleshooting

| What you see | What to do |
|---|---|
| "wrong or used link" or "open the link printed by dsd-measure ui" | Use the link in the terminal, not a saved bookmark: the link works once and changes at every start. Start `dsd-measure ui` again for a new one. |
| "Another measurement is still running" | One measurement runs at a time. Wait, or press Cancel. |
| "Your saved results are full" | Choose what to do in the question that follows, or raise **Keep up to** under Earlier measurements. Nothing is deleted until you agree. |
| "This computer has no file manager that dsd-measure can open" | Use **Save report (zip)** and open the zip yourself. |
| "Not accepted: not a DSF or DFF file" | Only uncompressed DSF and DFF files work; DST-compressed DFF is not supported. |
| "that program is gone or cannot be read" | The added program was moved or deleted. Remove it from the list and add it again. |
| "no file chooser" when adding a converter | Use the command line with `--command`, or install Tk for Python (Linux: `zenity` also works). |
| DR "not measured" | The file is shorter than 3 seconds. |

## See also

- [User guide](user-guide.md)
- [Web interface design](design/webui.md)
- [Command line options](options.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

[dsd-measure](../README.md) › [Documentation](README.md) › Command line options

# Command line options

Every command of `dsd-measure` and every key of the suite file.

## Commands

| Command | What it does |
|---|---|
| `dsd-measure check TARGET [--profile quick\|full] [-o DIR] [--command TEMPLATE] [--args ARGS] [--class A\|B] [-j N] [--no-cache] [--plan] [-v]` | Guided: check one thing. A converter name (`reference`, a preset, or any name with `--command`) is measured as `quick` measures it; a WAV, DSF or DFF file gets the figures `dr` prints (use `dr` for AIFF and FLAC). See [Guided commands](#guided-commands) |
| `dsd-measure compare ITEM ITEM [ITEM ...] [--profile quick\|full] [-o DIR] [-j N] [--no-cache] [--plan] [-v]` | Guided: compare. Converters only: all are measured with the same signals, side by side. A DSF or DFF file and decoders: the null test on that file. WAV, DSF or DFF files only: their figures side by side (use `dr` for AIFF and FLAC). See [Guided commands](#guided-commands) |
| `dsd-measure schema [--no-detect]` | Print every setting of `check` and `compare` as JSON, with the converters known by name and whether each is installed, for a front end that builds its forms from it |
| `dsd-measure run SUITE [-o DIR] [--profile gate\|quick\|full] [--only TEST ...] [-j N] [--no-cache] [--plan] [-v]` | Run a suite file and write the report folder. `--plan` prints what would run and exits; `-v` shows device details; `-j N` sets the number of worker processes and `--no-cache` switches the cache of encoded test signals off (see [Speed](user-guide.md#speed)) |
| `dsd-measure quick CONVERTER [--command TEMPLATE] [--args ARGS] [--class A\|B\|C] [-o DIR] [--profile gate\|quick\|full] [-j N] [--no-cache] [--plan] [-v]` | One device, no suite file. `CONVERTER` is a preset (`ffmpeg`, `dsd2pcm`, `sox-dsd`), `reference` (both halves of the reference chain, or the rate converter with `--class C`) or any name with `--command`. `--plan` prints what would run and exits |
| `dsd-measure null FILE [DEVICE ...] [OPTIONS]` | The real-music null test on your own DSF or DFF file, for example `dsd-measure null track.dsf ffmpeg`; see [Null test](#null-test) |
| `dsd-measure gate OLD NEW [--scale X] [--json FILE]` | Release gate: compare two device report folders (or `results.json` files) and exit 1 when a figure of `NEW` is worse than `OLD` beyond its repeatability; see [Release gate](#release-gate) |
| `dsd-measure modcheck (--command TEMPLATE \| --reference \| --compare A.json B.json) [--rates RATE ...] [--form gate\|full] [--source pcm\|dsd64] [-o DIR]` | Judge a PCM-to-DSD or DSD-to-DSD modulator at DSD512 and DSD1024 against fixed limits, with a JSON result and an exit status for a CI gate; every option and limit is in [DSD512 and DSD1024](high-rates.md) |
| `dsd-measure cache [--clear] [--key]` | Show the cache of encoded test signals (folder, entries, size); `--clear` empties it; `--key` prints the name to save and restore the folder under in a CI system |
| `dsd-measure` | With no command, prints three lines saying what to type |
| `dsd-measure ui [--port N] [--no-browser] [--data-dir DIR] [--only TEST ...]` | Open the [web interface](web-ui.md) (loopback only; `--host` accepts loopback addresses only) |
| `dsd-measure init [PATH]` | Write an example `suite.toml` |
| `dsd-measure signals DIR [--class A\|B\|C] [--profile quick\|full] [--only TEST ...] [--rate HZ] [--rates HZ ...]` | Write every test signal a run feeds a device (a DSF per test for class A and C, a WAV per test for class B) and `signals.json`, for devices you run by hand |
| `dsd-measure signals --list` | Print the catalogue of test signals, one plain sentence each |
| `dsd-measure versions` | Print tool versions |
| `dsd-measure dr FILE\|FOLDER [--against FOLDER [--null]] [--json FILE] [--plot DIR]` | Measure the music in a WAV, AIFF, FLAC, DSF or DFF file (FLAC read by dsd-measure itself, up to 24 bit), not a converter; a folder gives one line per track and the album DR (mean of the rounded track values): DR value, integrated loudness and peak; `--against FOLDER` (with a folder) compares it track by track with another release (`--null` also nulls each pair after fitting offset and level); `--json` also writes the figures to a file; `--plot` writes plots of loudness and, with `--against`, of both spectra. See the [user guide](user-guide.md) |
| `dsd-measure stimuli (--write FILE \| --check FILE) [--strict-dsd]` | `--write` records the SHA-256 of every test signal of the quick profile with the versions that made it; `--check` makes them again and compares. PCM signals must be identical; a difference in a DSD signal is reported and fails only with `--strict-dsd`. See [Reproduce a number](reproduce.md) |

Exit status: 0 everything ran, 1 the report was written but some tests raised an error (for `gate`: a figure is worse; for `modcheck`: a limit is missed; for `null`, and for a suite's `[null]` table: an alignment could not be trusted), 2 a fatal error (no report; for `gate`: the two results cannot be compared), 130 Ctrl-C. See the [user guide](user-guide.md#exit-status).

Tests for `--only`: `reference_floor`, `levels`, `thdn_freq`, `frequency_response`, `impulse`, `noise`, `imd`, `multitone`, `tone_15k`, `jtest`, `polarity`, `stability`, `crosstalk`, `imd_sweep`, `alias_tones`, `image_rejection`, `overload`, `rate_table`. The `gate` profile runs `reference_floor`, `levels`, `noise` and `alias_tones` unless `--only` names others.

| Environment variable | Meaning |
|---|---|
| `DSD_MEASURE_JOBS` | Number of worker processes when `-j` is not given |
| `DSD_MEASURE_NO_CACHE` | `1` switches the cache of encoded test signals off, as `--no-cache` does |
| `DSD_MEASURE_CACHE_DIR` | Folder for the cache (an absolute path) instead of `$XDG_CACHE_HOME/dsd-measure` or `~/.cache/dsd-measure` |
| `DSD_MEASURE_RECORD_PATHS` | `1` records the absolute path of every program and of an imported folder in the report (also `record_paths = true` in `[suite]`). Off by default: a path through the user's home folder in a shared report names the person; the name, the version and the SHA-256 of the executable are recorded either way |
| `DSD_MEASURE_CACHE_MAX_MB` | Size limit of the cached test signals in MiB (default 4096) |
| `DSD_MEASURE_UI_DEBUG` | Any non-empty value makes the web interface worker print the full traceback of a failed job to its error output; it shows install paths. For developers; off by default |

## Guided commands

`check` and `compare` take what you name and choose the engine for it. They add no measurement of their own: the figures are those of `quick`, `run`, `null` and `dr`, and the report is the same.

| You type | What runs |
|---|---|
| `dsd-measure check ffmpeg` | The converter is measured with the synthetic test signals, as by `quick ffmpeg`. `reference` measures both halves of the reference chain; `--command`, `--args` and `--class` are those of `quick` |
| `dsd-measure check track.wav` | The content analysis of one WAV, DSF or DFF file, as by `dr`. With `-o DIR` the figures are also written to `DIR/content.json` |
| `dsd-measure compare ffmpeg reference` | One run of every converter named, each as a DSD to PCM decoder (class A), with a `comparison` report. An item is `reference` or `reference@RATE` (the built-in decoder, 352800 Hz unless a rate is given), a preset, `PRESET:ARGS` (for example `dsd2pcm:--filter pysacd`) or `NAME=COMMAND` with `{input}` and `{output}` |
| `dsd-measure compare track.dsf ffmpeg` | The [null test](#null-test) on your DSF or DFF file with its default settings. One decoder is compared with the built-in reference decoder; with two or more, the first is the baseline. The report folder is `null-report` unless `-o` names one |
| `dsd-measure compare a.wav b.wav` | The content analysis of each file and one table with the difference of every figure from the first file. These are figures of the files, not of a converter |

A name that ends in `.wav`, `.dsf` or `.dff` is read as a file. `--profile` is `quick` or `full` and applies when converters are measured; the `gate` profile, `--only`, the options of the null test and modulators in a comparison stay with `run`, `null` and the suite file. `--plan` prints what would be done and exits.

`dsd-measure schema` prints the settings as JSON: `schema` (the version of this format, 1), `dsd_measure`, and under `verbs` each command with its `summary` and `options`. An option has `name`, `type` (`string`, `integer`, `boolean`, `choice` or `list`), `required`, `positional`, `advanced`, `flags`, `default`, `help` and, for a choice, `choices` with a `value` and a `label` each. `converters` lists `reference` and the presets with `program` and `installed` (whether the program is on `PATH` here); `--no-detect` leaves it out, and the rest is the same on every machine. The command line of `check` and `compare` is built from the same table, and a program can call them with a dict of these names: `dsd_measure.verbs.run("check", {"target": "ffmpeg", "profile": "full"})`. A removed or renamed option raises `schema`; a new option does not.

## Output of a run and of --plan

`--plan` prints, per device, the class, adapter, example command line, what it is fed and returns, then the signals, DSD rates, profile, estimated time and report paths. A run first checks each device with a short pre-flight conversion, then prints `[n/total] -> device: test (signal, level) ... done in Xs, about M:SS left` or `... skipped: reason` for each test, then the report path, one summary line per device (SINAD, dynamic range, reference-floor flag) and a last line, `Result: ...`, with the one-sentence result that opens the report. See the [user guide](user-guide.md#what-a-run-does).

## Suite file

TOML. `[suite]` sets `name`, `profile` (`gate`, `quick` or `full`), `in_rate` (PCM rate fed to the device, default 88200), `out` (report folder), `jobs` (worker processes, as `-j`) and `record_paths` (boolean, default `false`; same as `DSD_MEASURE_RECORD_PATHS=1`). Each `[[device]]` has `name`, `class` (`A`, `B` or `C`), `adapter` and the adapter's keys, plus `version` (a version string to record beside the one the program prints), `gain_db` (applied to the output, default 0), `dsd_rate` (the DSD rate fed to a class A or C device or requested from a class B modulator, default 2822400), `target_rate` (class C output DSD rate, default 11289600) and `rates` (extra DSD rates for the rate table, for example `[5644800, 11289600]`).

| Adapter | Keys | Notes |
|---|---|---|
| `reference` | `out_rate` (class A, default 352800) | The built-in decoder (class A), modulator (class B) or rate converter (class C) |
| `cli` | `command`, `shell` (default `false`), `input_ext` (`dsf` or `dff`), `output_ext`, `workdir`, `timeout` (seconds, default 3600), `version_command` (a command that prints the tool's version, for a command that starts a wrapper script) | `{input}` and `{output}` in the command (other braces are left alone; `{{input}}` is the literal text); run without a shell unless `shell = true`, as your user, so only use commands you trust; a timed-out command is killed with its children; class A reads WAV or FLAC, class B reads DSF, class C reads and writes DSF. `tools/reftool-file.sh` runs a pinned container tool in the same way |
| `ffmpeg`, `dsd2pcm`, `sox-dsd` | `command` (optional) | Presets for `cli`; the tool must be on `PATH` |
| `sox-dsd` with `reftool` | `reftool`, `out_rate`, `modulator` (`sdm-8` by default, `clans-8`, `auto`) | The pinned container wrapper. Every report records the level mapping it used. SoX-DSD maps PCM full scale to 50 % modulation, so a -6 dBFS test tone reaches its modulator at 25 %: `input_gain_db` (class B, default 0; use 6.0206 for the footprint's 0 dB SACD) raises the PCM first, and `gain_db` restores unity gain (default `6.0206 - input_gain_db`). `trellis` is `"default"` (default, SoX's own settings) or `"32x32"` (`-t 32 -n 32`, the default before 0.1.3). Neither is better for every modulator or figure: with `sdm-8` SoX's own settings read 2.2 dB higher SINAD and 9.0 dB lower A-weighted noise than 32x32 (140.8 against 138.6 dB, -156.5 against -147.5 dBFS), with `clans-8` they read 1.9 dB higher SINAD and 4.8 dB higher A-weighted noise (DSD64, +6.0206 dB input, built-in stimulus, 2026-11-24). The `clans-8` device of `examples/suites/sox.toml` therefore runs at the default and is one of two settings; measure both before quoting it. Set `REFTOOL_RELABEL=1` where a confined user cannot run containers unconfined |
| `import` | `directory` | Reads `<test>.wav` or `<test>.dsf` made elsewhere |

## Null test

`dsd-measure null` decodes one source file with two or more devices and measures the difference. The first device is the baseline; when one decoder is named, the built-in reference decoder is the baseline. The method is in the [user guide](user-guide.md#compare-decoders-on-your-own-music) and the [footprint](footprint.md#real-music-null-test).

| Option | Default | Meaning |
|---|---|---|
| `FILE` or `--source FILE` | | DSF or DFF file (not DST-compressed); read only. Given first on the command line, or with `--source` |
| `DEVICE ...` or `--device TEXT` | | The decoders, positional or repeated with `--device`: a preset name (`ffmpeg`, `dsd2pcm`, `sox-dsd`), `reference` or `reference@RATE` (the built-in decoder, default 352800 Hz; the rate must divide the DSD rate), `NAME=COMMAND` (a template with `{input}` and `{output}`; start the command with `dff:` to give the tool a DFF file), or the name of a `[[device]]` in `--suite` |
| `--suite FILE` | | Suite file with `[[device]]` tables and an optional `[null]` table; the options below override the table |
| `-o`, `--out DIR` (also `--out-dir`) | `null-report` | Report folder |
| `--trim-start`, `--trim-end` SECONDS | 0.5 | Cut at each end |
| `--start`, `--duration` SECONDS | whole file | Analyse part of the track |
| `--rate HZ` | the lower of the two device rates | Common rate; not above either device's rate |
| `--max-delay SECONDS` | 0.5 | Longest delay searched either way |
| `--polarity auto\|keep` | `auto` | Detect and undo an inverted device, or leave it |
| `--gain match\|none` | `match` | Least-squares level match, or none |
| `--channels N ...` | all | Channels to compare |
| `--diff-wav` | off | Also write `difference-<device>.wav` (32-bit float, common rate) |
| `--diff-gain-db DB` | 0 | Gain on the difference WAV only |
| `--keep-work` | off | Keep the decoders' output files in `.work/` |

The delay, polarity, gain and the null depth use 20 Hz to 20 kHz, or the band both devices pass when that is narrower. `results.json` has, per pair, `trust` (`untrustworthy`, `reason`, `not_like_for_like`, `bandwidth_hz` for A and B, `min_correlation`) and `null_band_hz`; per channel, `null_depth_db` (in band) and `null_depth_fullband_db`. Up to 0.1.2 `null_depth_db` was the full-band figure. A pair whose in-band correlation after alignment is below 0.5 is marked untrustworthy and the command exits with status 1; see the [user guide](user-guide.md#compare-decoders-on-your-own-music).

In a suite file the same keys go in a `[null]` table, with `source`, `devices` (a list of device names or `--device` texts) and `out` as well:

```toml
[null]
source = "track.dsf"
devices = ["reference@352800", "reference@176400"]
out = "null-report"
trim_start = 0.5
diff_wav = true
```

`dsd-measure run suite.toml --only null` runs only the null test of a suite that has a `[null]` table; a plain `run` measures the devices and then runs it too.

The report folder holds `index.html`, `index.md`, `results.json`, `bands.csv` (third-octave levels), `seconds.csv` (levels per second), `provenance.json`, `plots/*.svg` and the optional WAV files.

## Measured limits

`dsd-measure limits RESULTS --thresholds FILE` judges one device report folder (or `results.json`) against absolute limits, for codecs, resamplers and DSD/PCM converters that cannot be proven bit-exact. Exit status 0: every limit holds; 1: a figure is outside its limit or was not measured (absent, NaN or infinite); 2: the thresholds file or the results cannot be read. `--json FILE` writes the verdict.

The thresholds file is TOML. Each `[limits."KEY"]` table names a figure by its dotted path in `metrics` (the keys in the gate table above are valid) and gives `min`, `max` or `abs_max` (the absolute value must not exceed it):

```toml
preset = "resampler"            # optional starting limits: lossy, resampler, dsd-pcm

[limits."tone_0dbsacd.sinad_db"]
min = 105.0

[limits."alias_tones.worst_image_db"]
max = -95.0
```

A limit in the file replaces the preset's limit for the same figure. The presets are conservative starting points, not claims about any product: set the limits from a measurement of a known-good build, then use [the gate](#release-gate) to catch drift between builds.

## Release gate

`dsd-measure gate OLD NEW` reads the `results.json` of two device report folders made with the same suite and profile and compares these figures. A change inside the repeatability is "same"; outside it the figure is "better" or "worse". Any "worse", or a figure that was measured in `OLD` and is not in `NEW`, fails the gate (exit status 1). The bytes of the converter's output are not compared.

| Figure | Better when | Repeatability (dB) |
|---|---|---:|
| SINAD, 1 kHz at 0 dB SACD | higher | 0.6 |
| THD, 1 kHz at 0 dB SACD | lower | 1.5 |
| THD+N A-weighted, 1 kHz at 0 dB SACD | lower | 0.6 |
| SINAD at the peak level | higher | 0.6 |
| Dynamic range, A-weighted | higher | 0.5 |
| Noise 20 Hz to 20 kHz, A-weighted | lower | 0.2 |
| Noise 20 Hz to 20 kHz | lower | 0.2 |
| Gain error at 1 kHz | closer to zero | 0.001 |
| Lowest level within 0.5 dB | lower | 6.1 |
| Worst alias image | lower | 6.0 |

The repeatability is three standard deviations of the difference between two runs whose noise differs, measured on the reference chain (see [Accuracy](accuracy.md#repeatability)); the lowest level moves in steps of the level ladder, so one step is allowed. `--scale X` multiplies every repeatability and `--json FILE` writes the table as JSON. A NaN or infinite figure counts as not measured: in `NEW` where `OLD` had a number it fails like a figure that is no longer measured, and in `OLD` it is "not measured" there. The gate refuses to compare, with exit status 2 and no `--json` file, when

- nothing was compared (no figure was measured in both results, so there is nothing to pass);
- the two results differ in analysis version, device class or DSD rate, or one of them does not record them;
- both arguments are report folders with a `provenance.json` and they differ in input rate, in the output rate of the device (`output_format.rate` in `results.json`, recorded for class A devices only) or in profile. The `gate` and `quick` profiles are comparable, because the gate profile uses the quick profile's signals; `full` is comparable with neither.

When you give a `results.json` file, or a folder without `provenance.json`, only the analysis version, device class and DSD rate are checked: the input rate, the output rate and the profile are not, so make sure both were measured the same way. To run the gate on every pull request, see [Use dsd-measure in your project's CI](ci-gate.md).

## Report folder

```text
report/<device>/index.html, index.md, results.csv, results.json, plot-data.json, provenance.json, plots/*.svg      (each opens with "What was measured")
report/comparison/index.html, index.md, results.csv, plots/*.svg      (two or more devices)
```

Every report page (HTML and Markdown) ends with the line "Measured with dsd-measure X.Y.Z" and the project address, and every plot carries it in small grey text under the figure. The version is the one that did the measuring. The reports are yours: see [Licence and credits](../README.md#licence-and-credits).

## See also

- [User guide](user-guide.md)
- [Measurement footprint](footprint.md)
- [Roadmap](roadmap.md)

Part of the [DSD Toolbox](https://github.com/dsd-toolbox/dsd-toolbox).

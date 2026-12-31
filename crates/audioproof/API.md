# audioproof library API (for the app's Measure page)

Crate `audioproof` (library) links `dsd-signal` (generic DSP). All entry points are blocking
functions meant to run on a worker thread. They take a `&dyn Control` for progress and
cancellation, read and write files in pieces, and never hold a whole file in memory (peak RSS is
about 190 MB for any length of DSD256 audio; see `tests/memory.rs`).

## Progress and cancel

```rust
pub trait Control: Sync {
    fn progress(&self, fraction: f64, text: &str) {}   // 0.0 to 1.0 for the whole run
    fn cancelled(&self) -> bool { false }              // polled every few MB of input
}
pub struct NoControl;                                  // no progress, never cancelled
pub struct Flag { pub cancel: AtomicBool, pub on_progress: Option<Box<dyn Fn(f64,&str)+Send+Sync>> }
```

A cancelled run returns `Err(Error::Cancelled)`. The app keeps an `Arc<Flag>` per run, sets
`flag.cancel()` from its UI thread and shows `on_progress`.

## Measure a file (available now)

```rust
audioproof::fileanalysis::analyse_file(
    path: &Path, ctl: &dyn Control, with_spectrum: bool, name: Option<&str>,
) -> Result<serde_json::Value>
```

Reads a DSF or DFF (DSD64 to DSD1024, 1 to 8 channels; compressed DST is refused with a message)
and returns the same JSON object as the Python `analyse_file` (what the web UI stored in
`results.json` for a file): `file` (format, rate, channels, seconds), `sha256`, `levels` per
channel and `level_overall` (peak, RMS, crest in dBFS and dB SACD), `dr` (Pleasurize Music
Foundation DR: `dr`, `dr_db`, per channel values; `null` with a reason in `not_run.dr` when the
file is shorter than one 3 s block), `bands` (bitstream power in four bands, dB re a 0 dB SACD
sine) and `spectrum` (about 270 log-spaced points, dB re the same reference, per channel).
Reported numbers agree with Python to the printed 0.01 dB (`tests/fileanalysis.rs`). Unreadable
or unsupported files return `Err(Error::Format(message))`; the message is fit to show.

In every result the level of exact silence is the text `"-inf"`, not a number. `levels::db_of(&value)` reads both as an `f64`.

Peak RSS 93 MB and 6 s for a 60 s DSD256 mono file (Python: 652 MB, 5 s).

## Produce a stimulus file (available now)

```rust
audioproof::encodefile::encode_to_file(
    source: &dyn Fn() -> Box<dyn Iterator<Item = Vec<f64>>>, n: usize, fs: u32, dsd_rate: u32,
    kind: dsd::Kind, path: &Path, ctl: &dyn Control,
) -> Result<modulator::EncodeInfo>
```

The reference modulator with its stability ladder, streaming PCM chunks to a DSF/DFF file.
`source` must be replayable (a failed ladder step restarts). `EncodeInfo` says which design was
used and how many samples overloaded.

## Building blocks

* `dsd::DsdFile::open(path)`, `.bits(channel, start, stop) -> Vec<i8>` (+1/-1), `.validate()`;
  `dsd::DsdWriter`, `dsd::write_file`, `dsd::convert` (DSF <-> DFF, bit exact).
* `decode::decode_stream` / `decode::decode`: DSD to PCM, streaming, the same, bit for bit to
  `resample_poly` with the same taps. `decode_stream_with` takes a `StopBand` (`Db160`, the default, or `Db220`); a `Converter` gets it with `with_stop_band`,
  and the floors with `floor::reference_floor_with`, which takes a `floor::Reference`: the stop band and the modulator.
* `pcm::PcmStream`: streaming WAV (header and sample formats from `dsd2pcm` 0.2.1, `default-features = false`) and AIFF (`aiff::AiffReader`, marked for a later merge). A float WAV with a NaN or infinite sample is an error that names the first one. `wav::write_wav` writes a WAV file.
* `signals::*`: the test-signal generators of the Python tool.
* `modulator::{design_ntf, dsm_run, encode, encode_stream}`. `encode_stream_by` takes a `Modulator`: `Usual`, or `LookAhead` for DSD64 with less noise in the audio band; a
  `Converter` of class A gets it with `with_modulator`.

## Command line

`audioproof file PATH [--no-spectrum] [--out FILE]`, `audioproof stimulus --out FILE ...`,
`audioproof versions`; add `--stats` to print wall time and peak RSS.

## Measure a converter (class A, B, and C)

```rust
audioproof::measure::measure_device(
    dev: &dyn device::Device, profile: &str /* "quick" | "full" | "gate" | "tiny" */, in_rate: u32,
    only: Option<&[String]>, ctl: &dyn Control,
) -> Result<serde_json::Value>
```

`measure_device_jobs` takes `jobs`, the number of tests at a time, before `ctl`; `measure_device` runs one. The profile `tiny` is for tests of the program.

Runs the tests of the profile (or the named ones) and returns `{metrics, plots, not_run, errors, notes, timing_s, reference_chain_ntf}` like
the Python `measure_device`, including `plots` data arrays (`levels`, `thdn_freq`, `fr`, `spectrum_1k`, `impulse`, `filter`, `group_delay`,
`step`, `noise`, `noise_wide`, `imd_smpte`, `imd_ccif`, `multitone`, `tone_15k`, `jtest`, `density`, `imd_sweep`, `alias`, `image_rejection`, `overload`).
Progress is reported per test through `ctl`; cancellation is polled between pieces of work (every 4 Mbit of DSD read, and
while a device command runs) and returns `Err(Error::Cancelled)`.

* `device::Device` supports class A (`dsd_to_pcm`), class B (`pcm_to_dsd`, and `pcm_to_dsd_at` for the extra rates of the rate table), and class C (`dsd_to_dsd`, `reference_convert`).
  `ReferenceDevice` provides `new(rate)` (B), `new_class_a(dsd_rate, out_rate)`, and `new_class_c(dsd_rate, target_rate)`, plus `.with_rates(...)`
  for the extra-rate table. CLI adapters: `CliDevice` (B), `CliDeviceA` (A, records `output_format`), and `CliDeviceC` (C).
* `measure::finish_result(res, dev)` attaches `metrics.output_format` on class A and moves `impulse`, `filter_summary`, `group_delay_us`, and `step`
  to `metrics.reference_decoder_only` (and drops them from `plots`) on class B.
* The device's DSD stays in a temporary DSF (removed when the `DsdOut` is dropped) and is decoded a piece at a time
  (`DsdOut::decode_range`); the stability hold is scanned straight from the file (`StabilityScan`, 28-bit window, per-second rows) and
  only its first and last stretch are decoded. No DSD bit is ever unpacked into an f64 array; memory is bounded by the decoded PCM of
  the one test that is running (about 300 MB for the 108 s level staircase of the full profile), not by the DSD rate or the hold.
* `floor::reference_floor(dsd_rate, ctl)` and `floor::design_floor(dsd_rate, order, hinf, in_rate, ctl)`: the floor of the reference chain (cached per rate).
  `design_floor` runs 8 input-scaled realisations (`1 + k * 1e-12`) and reports the median and min-max range in JSON (`runs`, `ranges`, `text`, plus median `thdn_db`, `thd_db`, `sinad_db`, `lobe_noise_db`), because a single design-floor figure carries about ±1 dB of modulator variation from last-bit NTF coefficient sensitivity. Use `design_floor_n` to pick another run count (e.g. 4 for a quick CI check) and `format_design_floor` to render the summary line.
* `floors::add(&mut result, &converter, in_rate, ctl)` adds `metrics.floors`: per figure its value, the figure of the reference chain, that of the test file, and `at_floor`. `repeat::table` prints them. `floors::test_signal(in_rate, format)` is what a PCM test file reads by itself.

## Step 2 modules

All return `serde_json::Value` (or plain values) and take a `&dyn Control` where they run long.

* `content::analyse(path, ctl) -> Result<Value>`: the `dr` command for one WAV, AIFF, DSF or DFF file (levels, loudness, true peak, clipping,
  Pleasurize Music Foundation DR in `dr`; DSD is decoded to 44.1 kHz first). Album DR of a folder is the rounded mean of `dr` over the tracks
  (see `cmd_dr` in `src/main.rs`); the library has no folder function, the caller loops.
* `outformat`: what a converter's output word length can hide. `audio_format(path) -> Result<AudioFormat>` (`wav_format`, `flac_format` for a
  known container; `AudioFormat { container, kind, bits, rate, channels }`, `.name()`, `.limits_result()`, `.to_json()`),
  `quantisation_sinad_db(bits, rate, band_hz, tone_shift_db, dithered)`, `summary(&fmt, tone_shift_db)`, `bound_text(&fmt)` and
  `warning(&fmt, command) -> Option<String>`. Floating-point output is never limited.
* `rate_table`: not a module but the measure test `"rate_table"` (SINAD, THD and noise at the extra DSD rates of the device, such as DSD256 and DSD512).
  It runs inside `measure_device` when `ReferenceDevice::with_rates(...)` or the device's `extra_rates()` is non-empty, else it lands in `not_run`.
* `modcheck`: fixed-limit check of a modulator at DSD512 and DSD1024 (lower rates are listed as reference rows).
  `modcheck::run(&ModcheckOptions { command, source_dsd, rates, form, in_rate, out_dir, stimuli, gain_db, at_loop, input_format, floor, noise_modulation, stop_band }, ctl) -> Result<Value>` (`command: None` is the built-in modulator),
  `modcheck::parse_rate("dsd512")`, `modcheck::table(&result) -> String`, `modcheck::compare(&a, &b) -> Result<Comparison>` (the output bits of two results), plus `LIMITS` and `judge`.
* `nulltest`: real-music null test. `ArrayTrack::from_wav(path) -> Result<(ArrayTrack, AudioFormat)>`, then
  `nulltest::compare(&a, &b, &NullOptions::default(), diff_wav: Option<&Path>) -> Result<Value>`: aligns delay (fractional, to the sample),
  matches gain and polarity, subtracts block-wise and returns per-channel depth, third-octave residual and the `verdict` tier. `apply_format_limit` caps the
  verdict when the output word length is the limit. With `NullOptions::limits = Some(NullLimits::default())` the result has a part `limits` with `pass` and the
  list `exceeded`; without it the result is described, not judged. A gain, a delay or an inverted polarity does not lower the depth, so a check between two
  builds needs the limits.
* `repeat`: repeatability. `repeat::measure_repeated(dev, profile, in_rate, only, runs, jobs, ctl) -> Result<Value>` is `measure_device` over `runs` realisations
  of the test signals (1, or at least `MIN_RUNS` = 8) and adds `metrics.repeatability`: `runs`, `varied`, `interval`, `profile`, `in_rate` and `figures`, per figure
  `mid_db`, `half_db`, `values`, `floor_db` and `at_floor` (null: floor not known). Only `REPEATED_STEPS` run more than once. `table(&metrics) -> Option<String>` prints it.
  `check_comparable(&old, &new) -> Vec<String>` takes two whole results (empty means comparable), `compare(&old, &new) -> Vec<Value>` their `metrics`.
  `verdict(&rows) -> Option<bool>` gives the pass: `Some(false)` a figure is worse, `None` one could not be compared. `format_comparison(&rows, old_name, new_name)` prints it.
* `stereo`: `stereo::measure(dev, profile, in_rate, only, runs, jobs, channels, ctl) -> Result<Value>` is `repeat::measure_repeated` for `channels` 1. For 2 the device always gets
  stereo and both channels are measured: the figures of `gate` and `repeat` are those of the less good channel, `metrics.channel_comparison` has both, `right` the result of the
  right channel. `stereo::table(&metrics) -> Option<String>` prints the comparison. A device that converts two channels but not one gives `Err(Error::StereoOnly(message))` from every measurement of one channel.
* `stress`: the measure test `"stress"` (class B and C). `metrics.stress` has `rows`, `fail`, `not_back`, `not_measured`, `limits` and `method`. When `fail` is not empty, the whole result has it as `FAIL` too: faults of
  the device in plain words, not failed tests, so they are not in `errors`. `stress::SIGNALS`, `Signal::period(fs)` and `record(signal, gain, fs)` make the signals. A device that must not get them
  returns false from `Device::takes_full_scale`; one that reads files overrides `Device::pcm_to_dsd_float`, which gets samples up to +-2.
* `identical::compare(reference, test, max_shift_s, ctl) -> Result<Value>`: do two WAV, AIFF or FLAC files hold the same samples? `result` is `identical`,
  `shifted` or `different`, with the shift, the first difference, and what is missing or added at the ends. A reference without sound is an error.
* `verify::run(&VerifyOptions, ctl) -> Result<Value>`: is a FLAC decoder bit-exact? `verify_encoder::run(&EncoderOptions, ctl) -> Result<Value>`: is a FLAC encoder
  lossless? Both write `report.json`, and `result` is `pass` or `fail`. `verify_encoder::table(&result) -> String`; `verify_encoder::inputs()` are its WAV files.
* `flac::read(bytes) -> Result<Flac>`: the strict FLAC reader, 4 to 32 bits. `flac::inspect(bytes) -> Result<Stream>` also lists what a file says wrongly about itself (`faults`)
  and which rules of the streamable subset it does not keep (`outside_subset`).
* `resampler`: what a PCM to PCM rate converter does (class D). `resampler::run(command, &[(from, to)], ctl) -> Result<Value>` takes a command with `{input}`, `{output}`
  and `{rate}`, or `None` for the built-in converter; `measure_pair(&converter, from, to, ctl)` takes a function; `table(&result) -> String`. Every level has a `floor_db`,
  and `at_floor` marks a level that is only an upper limit. `channels` and `full_scale` of a pair say what two channels and signals at full scale showed. A pair that could not be measured is in `errors`, and so is a fault found in a measured one (`"measured": true`).
* `pcm_stage`: what a PCM to PCM stage that keeps the rate does (class E). `pcm_stage::run(command, &[rate], target, ctl) -> Result<Value>` takes a command with `{input}` and `{output}`, or `None` for the built-in stage that changes nothing; `run_channels(command, &[rate], target, channels, ctl)` measures one or two channels; `measure_rate(&stage, rate, target, ctl)` takes a function; `Target::parse(text)` and `Target::load(path)` read a response target of lines `HZ,DB`; `table(&result) -> String`. Level, linearity, harmonics, noise and response have a `floor_db`, and `at_floor` marks a figure that is only an upper limit. A rate that could not be measured is in `errors`; nothing is judged.
* `filtered`: THD+N, dynamic range and idle noise of a PCM converter through these filters. `thdn(x, fs, hz) -> Result<Thdn>` has `total_dbfs`, `rest_dbfs` and `ratio_db()`;
  `noise(x, fs, tone) -> Result<Noise>` has `unweighted_dbfs` and `ccir_rms_dbfs`, and takes the tone out when one is given. `resampler` and `pcm_stage` put the figures of a converter in `filtered`.
* `aes17`: tools that AES17-2020 asks for, used by `filtered`. `low_pass(x, fs)` (5.2.5, band edge 20 kHz), `notch(x, fs, hz)` (5.2.8, Q of 2) and `ccir_weighted(x, fs)` (5.2.7) return the
  samples that the ends of the record do not touch, so take the RMS of all of them; a record that is too short is an error. `ccir_weight_db(f)` is the curve. `sine_997(level_dbfs, bits, fs, n, seed)` and
  `dithered(x, bits, seed)` (3.12.1, 5.1.3) make samples of whole steps with triangular dither.
* `gate`: release gate over two whole results (`results.json`, or the return value of `measure_device`). `gate::load_result(path) -> Result<Value>`,
  `check_same_conditions(&old, &new) -> Vec<String>` (empty means comparable), `compare(&old, &new, scale, &accept) -> Result<Vec<Value>>` (one row per figure in
  `GATE_METRICS`; `accept` names figures that may be missing, or silent for noise), `passed(&rows) -> bool`, `format_table(&rows, old_name, new_name)`. Nothing measured is never a pass.
* `stimuli`: the published hashes of the test signals. `stimuli::collect(class, jobs, ctl) -> Result<Table>` makes and hashes the files of a class,
  `parse(PUBLISHED)` reads the list, `judge(&want, &got, strict_dsd) -> (bool, Vec<String>)` compares.
* `onebit`: the impulse response of a DSD decoder without the noise of a DSD stream. `Plan::new(dsd_rate, out_rate)`, `Plan::write(&plain_dsf, &turned_dsf, ctl) -> Result<Vec<i8>>` writes the two streams to decode, `response(&plan, &bits, &plain, &turned, delay_s) -> Result<Response>` gives the response on the grid of the DSD rate, with its error.
* `matrix`: `matrix::run(&devices, &Tools::default(), ctl) -> Result<Value>` measures class A devices with signals from three modulators and class B
  devices through three decoders (`rows`, `not_measured`, `left_out`, `input`, `errors`, `complete`); `matrix::table(&result) -> String`.
  `matrix::run_with(&devices, &tools, Input { rate, channels }, ctl)` feeds class B another PCM rate, or every device stereo.
* `compare_devices`: `compare_devices::run(&entries, &settings, ctl) -> Result<Value>` measures many converters and the floor beside them (`rows`,
  `complete`); `compare_devices::markdown(&result)` and `compare_devices::csv(&result)` print it. An entry holds a `converter::Converter`: a device with
  its PCM format and its container.
* Command line (binary only, behind the default `cli` feature using `clap` 4.6): `file`, `stimulus`, `measure`, `quick`, `run`, `compare-devices`, `null`, `signals`, `stimuli`, `matrix`, `modcheck`, `resampler`, `pcm-stage`, `gate`, `compare`, `audio-verify`, `flac-decode`, `identical`, `dr`, `modulate`, `versions`.
  Library consumers can pass `--no-default-features` to avoid pulling in `clap` or `toml`.

## Example for an app shell

`examples/analyse_file.rs` opens a file on a worker thread with a progress callback and a cancel token (an `Arc<Flag>`) and prints the JSON:

```text
cargo run --example analyse_file -- tests/data/file.dsf
```

Progress lines go to stderr and the JSON to stdout. A cancelled run exits with 130, an unreadable file with 1 and the message of `Error::Format`.

## Plots (`plots` feature)

SVG plot rendering lives in `audioproof::plots`, behind the Cargo feature `plots` (off when a
library consumer passes `--no-default-features`, on for the CLI via `cli`). It uses `plotters`
0.3.7 with `default-features = false` and `svg_backend` only (no system font libraries).

* `plots::render_plot(key, &result) -> Result<Option<String>>`: renders one plot kind (`fr`,
  `noise`, `noise_wide`, `levels`, `linearity`, `thdn_freq`, `spectrum_1k`, `multitone`,
  `imd_smpte`, `imd_ccif`, `tone_15k`, `jtest`, `impulse`, `step`, `filter`, `group_delay`,
  `density`, `imd_sweep`, `alias`, `image_rejection`, `overload`, `rate_table`).
* `plots::render_all(&result, dir) -> Result<Vec<PathBuf>>`: writes `<dir>/<key>.svg` for every
  plot present in `result`.

The CLI writes `plots/*.svg` automatically for `quick` and `run`, and accepts `--plots DIR` on
`measure`.

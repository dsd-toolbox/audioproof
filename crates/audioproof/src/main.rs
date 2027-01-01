//! `audioproof` command line (built with `clap` 4.6, binary only via the `cli` feature).

use audioproof::content;
use audioproof::control::{CancelOnly, Control, Flag, NoControl};
use audioproof::converter::{Container, Converter, Engine, Program};
use audioproof::decode::StopBand;
use audioproof::decoders::{self, Decoder};
use audioproof::device::{
    preset_command, CliDevice, CliDeviceA, CliDeviceC, Device, DeviceClass, ReferenceDevice,
    PEAK_LIMIT,
};
use audioproof::dsd::Kind;
use audioproof::error::{Error, Result};
use audioproof::modulator::{Modulator, DSD_BASE};
use audioproof::wav::Subtype;
use audioproof::{
    compare_devices, fileanalysis, floors, gate, identical, listener, matrix, measure, modcheck,
    nulltest, pcm, pcm_stage, plots, repeat, resampler, stereo, stimuli, verify, verify_encoder,
    voice,
};
use clap::{Arg, ArgAction, Command};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

/// Argument ids that name an input file or folder: must be non-empty and exist (a usage error otherwise).
const PATH_ARGS: &[&str] = &[
    "path",
    "input",
    "suite",
    "track_a",
    "track_b",
    "old",
    "new",
    "compare",
    "check",
    "target",
    "bed",
    "own-voice",
    "own-bed",
];
/// Other free-text arguments: must not be empty.
const TEXT_ARGS: &[&str] = &[
    "out",
    "output",
    "device",
    "converter",
    "flac",
    "command",
    "only",
    "rates",
    "stimuli",
    "diff-wav",
    "json",
    "write",
    "decoder",
    "modulator",
    "sox",
    "ffmpeg",
    "seabass",
];

fn existing_path(s: &str) -> std::result::Result<String, String> {
    if s.is_empty() {
        return Err("the path is empty".into());
    }
    if !Path::new(s).exists() {
        return Err("no such file or folder".into());
    }
    Ok(s.to_string())
}

fn non_empty(s: &str) -> std::result::Result<String, String> {
    if s.trim().is_empty() {
        return Err("the value is empty".into());
    }
    Ok(s.to_string())
}

/// Give every plain text argument of every command its check, so a bad value is a usage error (status 2), never a panic.
fn with_checks(mut c: Command) -> Command {
    let names: Vec<String> = c
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .collect();
    for n in names {
        c = c.mut_subcommand(n, |sub| {
            sub.mut_args(|a| {
                let id = a.get_id().as_str().to_string();
                if PATH_ARGS.contains(&id.as_str()) {
                    a.value_parser(existing_path)
                } else if TEXT_ARGS.contains(&id.as_str()) {
                    a.value_parser(non_empty)
                } else {
                    a
                }
            })
        });
    }
    c
}

fn cli() -> Command {
    let mut c = cli_base();
    for name in [
        "file",
        "stimulus",
        "modulate",
        "measure",
        "quick",
        "run",
        "null",
        "modcheck",
        "dr",
        "stimuli",
        "matrix",
        "compare-devices",
    ] {
        c = c.mut_subcommand(name, |s| s.arg(progress_json_arg()));
    }
    for name in [
        "measure",
        "quick",
        "run",
        "null",
        "matrix",
        "modcheck",
        "resampler",
        "pcm-stage",
        "compare-devices",
    ] {
        c = c.mut_subcommand(name, |s| {
            s.arg(
                Arg::new("command-timeout")
                    .long("timeout")
                    .value_name("SECONDS")
                    .value_parser(clap::value_parser!(u64).range(1..))
                    .help("Longest time a converter may take for one file [default: 3600]"),
            )
        });
    }
    with_checks(c)
}

fn cli_base() -> Command {
    Command::new("audioproof")
        .about("Deterministic measurements for DSD and PCM converters")
        .version(env!("CARGO_PKG_VERSION"))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(Arg::new("stats").long("stats").global(true).action(ArgAction::SetTrue).help("Print wall time and peak RSS"))
        .subcommand(Command::new("versions").about("Print tool versions"))
        .subcommand(
            Command::new("file")
                .about("Level, dynamic range and spectrum of a DSF or DFF file")
                .arg(Arg::new("path").required(true))
                .arg(Arg::new("no-spectrum").long("no-spectrum").action(ArgAction::SetTrue))
                .arg(Arg::new("out").short('o').long("out")),
        )
        .subcommand(
            Command::new("stimulus")
                .about("Write a sine through the reference modulator")
                .arg(Arg::new("out").short('o').long("out").required(true))
                .arg(Arg::new("rate").long("rate").value_parser(clap::value_parser!(u32)).default_value("2822400"))
                .arg(Arg::new("seconds").long("seconds").value_parser(clap::value_parser!(f64)).default_value("10"))
                .arg(Arg::new("freq").long("freq").value_parser(clap::value_parser!(f64)).default_value("1000"))
                .arg(Arg::new("level").long("level").value_parser(clap::value_parser!(f64))),
        )
        .subcommand(
            Command::new("modulate")
                .about("Modulate a WAV/AIFF file to DSF with the built-in reference modulator")
                .arg(Arg::new("input").required(true))
                .arg(Arg::new("output").required(true))
                .arg(Arg::new("rate").value_parser(clap::value_parser!(u32)).default_value("11289600")),
        )
        .subcommand(
            Command::new("measure")
                .about("Measure a class A, B, or C device")
                .arg(Arg::new("device").long("device").required(true))
                .arg(Arg::new("class").long("class").value_parser(["A", "B", "C"]).default_value("B"))
                .arg(Arg::new("rate").long("rate").value_parser(clap::value_parser!(u32)).default_value("2822400"))
                .arg(Arg::new("out-rate").long("out-rate").value_parser(clap::value_parser!(u32)).default_value("352800"))
                .arg(Arg::new("source").long("source").value_parser(["pcm", "dsd64", "dsd128", "dsd256"]).help("Class B: a DSD rate gives the converter DSD made by the reference modulator instead of PCM"))
                .arg(Arg::new("target-rate").long("target-rate").value_parser(clap::value_parser!(u32)).default_value("11289600"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]).default_value("quick"))
                .arg(Arg::new("in-rate").long("in-rate").value_parser(clap::value_parser!(u32)).default_value("88200"))
                .arg(only_arg())
                .arg(channels_arg())
                .arg(input_format_arg())
                .arg(stop_band_arg())
                .arg(modulator_arg())
                .arg(Arg::new("rates").long("rates").help("Comma-separated extra DSD rates for the rate table"))
                .arg(Arg::new("plots").long("plots").help("Directory to write SVG plots into"))
                .arg(jobs_arg())
                .arg(repeat_arg())
                .arg(Arg::new("out").short('o').long("out")),
        )
        .subcommand(
            Command::new("quick")
                .about("Measure one converter (reference, preset, or --command)")
                .arg(Arg::new("converter").required(true))
                .arg(Arg::new("command").long("command"))
                .arg(Arg::new("class").long("class").value_parser(["A", "B", "C"]).default_value("A"))
                .arg(Arg::new("rate").long("rate").value_parser(clap::value_parser!(u32)).default_value("2822400"))
                .arg(Arg::new("out-rate").long("out-rate").value_parser(clap::value_parser!(u32)).default_value("352800"))
                .arg(Arg::new("source").long("source").value_parser(["pcm", "dsd64", "dsd128", "dsd256"]).help("Class B: a DSD rate gives the converter DSD made by the reference modulator instead of PCM"))
                .arg(Arg::new("target-rate").long("target-rate").value_parser(clap::value_parser!(u32)).default_value("11289600"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]).default_value("quick"))
                .arg(Arg::new("in-rate").long("in-rate").value_parser(clap::value_parser!(u32)).default_value("88200"))
                .arg(channels_arg())
                .arg(input_format_arg())
                .arg(stop_band_arg())
                .arg(modulator_arg())
                .arg(jobs_arg())
                .arg(repeat_arg())
                .arg(Arg::new("out").short('o').long("out").default_value("report")),
        )
        .subcommand(
            Command::new("run")
                .about("Run a TOML suite file and write results.json per device")
                .arg(Arg::new("suite").required(true))
                .arg(jobs_arg())
                .arg(repeat_arg())
                .arg(Arg::new("out").short('o').long("out"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]))
                .arg(only_arg()),
        )
        .subcommand(
            Command::new("compare-devices")
                .about("Measure every converter of a suite file with the same signals and make one table of them")
                .long_about("Every [[device]] of the suite file is a row, and one more for each of its `rates`. The built-in converter of the class, measured with the same files, is the floor of the method and stands below them. The level of each converter, its speed and its memory have their own columns.\nStatus 0: every row has its figures. 1: one does not.")
                .arg(Arg::new("suite").required(true))
                .arg(Arg::new("sort").long("sort").value_parser(compare_devices::SORT_KEYS).default_value("sinad").help("The column to sort by, best first"))
                .arg(Arg::new("format").long("format").value_parser(["markdown", "csv", "json"]).default_value("markdown").help("What is printed"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]))
                .arg(jobs_arg())
                .arg(repeat_arg())
                .arg(Arg::new("out").short('o').long("out").value_name("FOLDER").help("Write comparison.md, comparison.csv and comparison.json into this folder as well")),
        )
        .subcommand(
            Command::new("null")
                .about("Null test: two WAV/AIFF files, or one DSF/DFF file through two or more decoders")
                .long_about("Two WAV or AIFF files: `null A.wav B.wav`.\nOne DSD file through decoders, each compared with the first: `null TRACK.dsf reference@176400 new=\"mydecoder {input} {output}\" -o FOLDER`.\nA decoder is reference, reference@RATE, ffmpeg, dsd2pcm, sox-dsd, NAME=COMMAND, or the name of a [[device]] in --suite. Before a command, `dsd:` says that it writes DSD, `pcm44100:` gives it PCM decoded from the file, and `dff:` gives it DSDIFF.")
                .arg(Arg::new("items").num_args(0..).value_name("FILE|DECODER"))
                .arg(Arg::new("source").long("source").help("The DSF or DFF file (the same as the first argument)"))
                .arg(Arg::new("device").long("device").action(ArgAction::Append).help("A decoder; may be given more than once"))
                .arg(Arg::new("suite").long("suite").help("Suite file whose [[device]] names can be used as decoders"))
                .arg(Arg::new("trim-start").long("trim-start").value_parser(clap::value_parser!(f64)).default_value("0.5"))
                .arg(Arg::new("trim-end").long("trim-end").value_parser(clap::value_parser!(f64)).default_value("0.5"))
                .arg(Arg::new("start").long("start").value_parser(clap::value_parser!(f64)).default_value("0"))
                .arg(Arg::new("duration").long("duration").value_parser(clap::value_parser!(f64)))
                .arg(Arg::new("max-delay").long("max-delay").value_parser(clap::value_parser!(f64)).default_value("0.5"))
                .arg(Arg::new("polarity").long("polarity").value_parser(["auto", "keep"]).default_value("auto"))
                .arg(Arg::new("gain").long("gain").value_parser(["match", "none"]).default_value("match"))
                .arg(Arg::new("gate").long("gate").action(ArgAction::SetTrue).help("Judge the result: status 1 when gain, delay, polarity or depth is beyond its limit. The limits are for two builds that should do the same"))
                .arg(Arg::new("max-gain-db").long("max-gain-db").requires("gate").value_parser(clap::value_parser!(f64)).help("With --gate: largest gain between the two [default: 0.000001]"))
                .arg(Arg::new("max-offset-us").long("max-offset-us").requires("gate").value_parser(clap::value_parser!(f64)).help("With --gate: largest delay between the two in microseconds [default: 0.001]"))
                .arg(Arg::new("min-depth-db").long("min-depth-db").requires("gate").value_parser(clap::value_parser!(f64)).help("With --gate: smallest null depth in the audio band [default: 100]"))
                .arg(Arg::new("max-length-ms").long("max-length-ms").requires("gate").value_parser(clap::value_parser!(f64)).help("With --gate: largest difference in length in milliseconds [default: 0]"))
                .arg(Arg::new("allow-inverted").long("allow-inverted").requires("gate").action(ArgAction::SetTrue).help("With --gate: inverted polarity passes"))
                .arg(Arg::new("diff-wav").long("diff-wav"))
                .arg(Arg::new("diff-gain-db").long("diff-gain-db").value_parser(clap::value_parser!(f64)).default_value("0"))
                .arg(Arg::new("out").short('o').long("out")),
        )
        .subcommand(
            Command::new("signals")
                .about("Write the test signals a run feeds a converter")
                .arg(Arg::new("folder").required(true))
                .arg(Arg::new("class").long("class").value_parser(["A", "B", "C"]).default_value("A"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]).default_value("quick"))
                .arg(Arg::new("rate").long("rate").value_parser(clap::value_parser!(u32)).default_value("88200").help("PCM rate of the signals"))
                .arg(only_arg()),
        )
        .subcommand(
            Command::new("stimuli")
                .about("Make the test signals of the quick profile and compare their hashes with the published list")
                .long_about("Makes every file the quick profile feeds a class A and a class B device and compares the SHA-256 of each with the published list.\nThe PCM files have to be the same. The DSD files are the bits of a chaotic modulator, which another processor or system may write differently: a difference there is reported.\nStatus 0: pass. 1: a difference.")
                .arg(Arg::new("check").long("check").value_name("FILE").help("Compare with this list instead of the published one"))
                .arg(Arg::new("write").long("write").value_name("FILE").conflicts_with_all(["check", "strict-dsd"]).help("Write the list of this machine instead of comparing"))
                .arg(Arg::new("strict-dsd").long("strict-dsd").action(ArgAction::SetTrue).help("Fail when a DSD file differs"))
                .arg(jobs_arg()),
        )
        .subcommand(
            Command::new("matrix")
                .about("Measure with other modulators and decoders than the built-in ones beside the device")
                .long_about("Class A devices get test signals from the built-in modulator, a plain 5th-order loop and SoX-DSD. The DSD of class B devices is read back by the built-in decoder, SoX-DSD and ffmpeg.\nThe built-in decoder and modulator are always measured.\nStatus 0: every row has its figures. 1: a row failed, or a tool is not installed. Leave the rows of a tool out with --without.")
                .arg(Arg::new("decoder").long("decoder").action(ArgAction::Append).help("A class A device: ffmpeg, dsd2pcm, sox-dsd or NAME=COMMAND with {input} and {output}; may be given more than once"))
                .arg(Arg::new("modulator").long("modulator").action(ArgAction::Append).help("A class B device: NAME=COMMAND with {input} and {output}; may be given more than once"))
                .arg(Arg::new("rate").long("rate").value_parser(clap::value_parser!(u32)).default_value("2822400").help("DSD rate"))
                .arg(Arg::new("in-rate").long("in-rate").value_name("HZ").value_parser(["44100", "88200", "176400", "352800"]).default_value("88200").help("PCM rate the class B devices are fed with"))
                .arg(Arg::new("channels").long("channels").value_name("N").value_parser(clap::value_parser!(u32).range(1..=2)).default_value("1").help("2: feed every device stereo, with the same signal in both channels, and measure the left one"))
                .arg(Arg::new("sox").long("sox").default_value("sox").help("The SoX-DSD program"))
                .arg(Arg::new("ffmpeg").long("ffmpeg").default_value("ffmpeg").help("The ffmpeg program"))
                .arg(Arg::new("without").long("without").action(ArgAction::Append).value_delimiter(',').value_parser(["sox", "ffmpeg"]).help("Leave the rows of this tool out; may be given more than once"))
                .arg(Arg::new("out").short('o').long("out").help("Write the figures as JSON into this file")),
        )
        .subcommand(
            Command::new("modcheck")
                .about("Judge a PCM-to-DSD modulator at DSD512 and DSD1024 against fixed limits")
                .arg(Arg::new("command").long("command").conflicts_with("reference"))
                .arg(Arg::new("reference").long("reference").action(ArgAction::SetTrue))
                .arg(Arg::new("source").long("source").value_parser(["pcm", "dsd64", "dsd128", "dsd256"]).default_value("pcm").help("What {input} is: a WAV file, or a DSD file made by the reference modulator"))
                .arg(Arg::new("rates").long("rates").num_args(1..).default_values(["512", "1024"]))
                .arg(Arg::new("gain-db").long("gain-db").value_parser(clap::value_parser!(f64)).allow_hyphen_values(true).default_value("0").help("Level the converter takes away on purpose, to be added again: 6.0206 for one that writes half the level"))
                .arg(Arg::new("at-loop").long("at-loop").action(ArgAction::SetTrue).conflicts_with("reference").help("Raise the test signals by --gain-db instead of the output, so that 0 dB SACD is the level at the modulator's loop; the input files are 64-bit float then"))
                .arg(Arg::new("input-format").long("input-format").value_name("FORMAT").value_parser(["pcm32", "float64"]).conflicts_with("reference").help("The samples of the WAV files the command reads [default: pcm32, with --at-loop float64]. A 32-bit file ends at 192 dB, float64 beyond 250 dB"))
                .arg(stop_band_arg())
                .arg(Arg::new("form").long("form").value_parser(["gate", "full"]).default_value("gate"))
                .arg(Arg::new("in-rate").long("in-rate").value_parser(clap::value_parser!(u32)).default_value("88200"))
                .arg(Arg::new("stimuli").long("stimuli").value_name("DIR").conflicts_with("reference").help("Keep the input files in this folder, and use the ones already there"))
                .arg(Arg::new("no-floor").long("no-floor").action(ArgAction::SetTrue).conflicts_with("reference").help("Leave out the floors beside the figures, which take one more run of the built-in modulator for each rate"))
                .arg(Arg::new("noise-modulation").long("noise-modulation").action(ArgAction::SetTrue).help("Read the noise beside a 1 kHz tone too, at silence and from -100 to 0 dB SACD, in eight runs each. Takes about four times as long again"))
                .arg(Arg::new("compare").long("compare").num_args(2).value_names(["A.json", "B.json"]).conflicts_with_all(["command", "reference", "no-floor", "noise-modulation", "at-loop", "input-format", "stop-band", "stimuli", "source", "rates", "form", "in-rate", "out"]).help("Compare the output bits recorded in two results. Status 0: all the same. 1: one differs. 2: not all could be compared"))
                .arg(Arg::new("out").short('o').long("out").default_value("modcheck")),
        )
        .subcommand(
            Command::new("resampler")
                .about("Measure a PCM to PCM rate converter (class D)")
                .long_about("Pass band, stop band, images, aliases, impulse response and group delay for each pair of rates, each with its measurement floor. Also two channels and signals at full scale. The levels are not judged.\nStatus 0: every pair was measured, without a fault. 1: a pair was not measured, two channels came out wrong, or the output wrapped round.")
                .arg(Arg::new("command").long("command").required_unless_present("reference").conflicts_with("reference").help("The converter, with {input}, {output} and {rate}; run without a shell"))
                .arg(Arg::new("reference").long("reference").action(ArgAction::SetTrue).help("Measure the built-in converter"))
                .arg(Arg::new("pairs").long("pairs").num_args(1..).value_delimiter(',').value_name("FROM:TO").value_parser(resampler::parse_pair).help("Pairs of rates in Hz [default: 44100:48000 48000:44100 44100:96000 96000:44100]"))
                .arg(Arg::new("out").short('o').long("out").help("Write every figure and curve to this JSON file")),
        )
        .subcommand(
            Command::new("pcm-stage")
                .about("Measure a PCM to PCM stage that keeps the sample rate: bit depth, volume, equaliser, limiter (class E)")
                .long_about("Level and linearity, harmonics, noise and frequency response at each rate, each with its measurement floor. Nothing is judged: there is no pass or fail.\nStatus 0: every rate was measured. 1: at least one was not, or the target file is broken.")
                .arg(Arg::new("command").long("command").required_unless_present("reference").conflicts_with("reference").help("The stage, with {input} and {output}; run without a shell"))
                .arg(Arg::new("reference").long("reference").action(ArgAction::SetTrue).help("Measure the built-in stage that changes nothing"))
                .arg(Arg::new("rate-list").long("rates").num_args(1..).value_delimiter(',').value_name("HZ").value_parser(pcm_stage::parse_rate).help("Sample rates in Hz, from 32000 to 768000 [default: 44100 96000]"))
                .arg(channels_arg())
                .arg(Arg::new("target").long("target").value_name("FILE").help("Lines HZ,DB (# starts a comment): report the largest deviation of the response from this curve"))
                .arg(Arg::new("out").short('o').long("out").help("Write every figure and curve to this JSON file")),
        )
        .subcommand(
            Command::new("audio-verify")
                .about("Check that a FLAC decoder is bit-exact or an encoder lossless, and that damaged files do not crash it")
                .long_about("Runs the decoder on a built-in set of FLAC files, on damaged copies and on random damage, and compares its WAV output with the built-in reference reader. With --encoder the command is an encoder: it gets WAV files, and what it writes is read by the built-in reader and by the official FLAC program where that is installed.\nStatus 0: pass. 1: a mismatch or a crash. 2: the check could not run.")
                .arg(Arg::new("command").long("command").required(true).help("The decoder or encoder, with {input} and {output}; run without a shell"))
                .arg(Arg::new("encoder").long("encoder").action(ArgAction::SetTrue).help("The command is an encoder: {input} is a WAV file, {output} the FLAC file"))
                .arg(Arg::new("flac").long("flac").value_name("COMMAND").requires("encoder").help("The official FLAC program, 1.4.0 or newer, the second reader [default: flac, if it is there]"))
                .arg(Arg::new("level").long("level").requires("encoder").value_parser(clap::value_parser!(u32).range(0..=8)).default_value("5").help("Setting of the official program for size and time, compared on the files of --corpus"))
                .arg(Arg::new("codec").long("codec").value_parser(["flac"]).default_value("flac"))
                .arg(Arg::new("corpus").long("corpus").help("Folder with more .flac files (.wav with --encoder), all of them valid"))
                .arg(Arg::new("fuzz").long("fuzz").value_parser(clap::value_parser!(usize)).default_value("200").help("Number of files with random damage"))
                .arg(Arg::new("seed").long("seed").value_parser(clap::value_parser!(u64)).default_value("1"))
                .arg(Arg::new("corrupt-per-file").long("corrupt-per-file").value_parser(clap::value_parser!(usize)).default_value("24").help("Flipped bits for each file"))
                .arg(Arg::new("timeout").long("timeout").value_parser(positive_seconds).default_value("30").help("Longest time for one file, in seconds"))
                .arg(Arg::new("out").short('o').long("out").default_value("audio-verify").help("Report folder")),
        )
        .subcommand(
            Command::new("flac-decode")
                .about("Decode a FLAC file with the strict reference reader into a WAV file")
                .arg(Arg::new("input").required(true).value_parser(existing_path))
                .arg(Arg::new("output").required(true)),
        )
        .subcommand(
            Command::new("identical")
                .about("Check that two PCM files (WAV, AIFF, FLAC) hold the same samples")
                .long_about("Compares every sample. When the files are not the same from the start, a shift is searched and the first difference is named.\nStatus 0: the same. 1: not the same. 2: nothing could be compared.")
                .arg(Arg::new("reference").required(true).value_parser(existing_path))
                .arg(Arg::new("test").required(true).value_parser(existing_path))
                .arg(Arg::new("allow-silence").long("allow-silence").action(ArgAction::SetTrue).help("Pass as well when only silence at the start or the end is added or missing"))
                .arg(Arg::new("max-shift").long("max-shift").value_parser(clap::value_parser!(f64)).default_value("10").help("Largest shift to search, in seconds"))
                .arg(Arg::new("json").long("json").help("Write the result to this file")),
        )
        .subcommand(
            Command::new("gate")
                .about("Release gate: fail when a new result is worse than an old one beyond repeatability")
                .arg(Arg::new("old").required(true))
                .arg(Arg::new("new").required(true))
                .arg(Arg::new("scale").long("scale").value_parser(clap::value_parser!(f64)).default_value("1").help("Widen (above 1) or narrow the repeatability of every figure"))
                .arg(Arg::new("accept").long("accept").action(ArgAction::Append).value_name("FIGURE").help("A figure that may be missing, or a noise figure that may be silent, for example alias_tones.worst_image_db; may be given more than once"))
                .arg(Arg::new("json").long("json")),
        )
        .subcommand(
            Command::new("compare")
                .about("Compare two results measured with --repeat: a difference is marked only outside their intervals")
                .long_about("Compares two results measured with --repeat. A difference is marked only when the intervals do not overlap.\nStatus 0: no figure is worse. 1: a figure is worse. 2: a figure could not be compared.")
                .arg(Arg::new("old").required(true))
                .arg(Arg::new("new").required(true))
                .arg(Arg::new("json").long("json").help("Write the rows as JSON to this file")),
        )
        .subcommand(
            Command::new("listener")
                .about("How good a changed sound seems to a listener who knows the original, beside what is measured")
                .long_about(format!("Scores one or more changed files (WAV, AIFF, FLAC) against their original: ViSQOL in audio mode, if this program was built with it, and the 2f model for separated voices with --seabass. More than one file gives a table, the best first.\n{}\nStatus 0: at least one score, and no limit missed. 1: a limit is missed. 2: no score.", listener::NOTE))
                .arg(Arg::new("reference").required(true).value_parser(existing_path))
                .arg(Arg::new("changed").required(true).num_args(1..).value_parser(existing_path))
                .arg(Arg::new("min-visqol").long("min-visqol").value_name("SCORE").value_parser(clap::value_parser!(f64)).help("Status 1 when a file gets less from ViSQOL, at most 4.73"))
                .arg(Arg::new("min-2f").long("min-2f").value_name("SCORE").requires("seabass").value_parser(clap::value_parser!(f64)).help("Status 1 when a file gets less from the 2f model, 0 to 100"))
                .arg(Arg::new("seabass").long("seabass").value_name("COMMAND").help("Command that starts Seabass, for the score of the 2f model"))
                .arg(Arg::new("command-timeout").long("timeout").value_name("SECONDS").value_parser(clap::value_parser!(u64).range(1..)).help("Longest time Seabass may take for one file [default: 3600]"))
                .arg(jobs_arg().help("Files Seabass scores at a time (default: one for each processor core, at most 4), or fewer when memory is short; the scores do not depend on it"))
                .arg(Arg::new("json").long("json").value_name("FILE").help("Write the result to this file")),
        )
        .subcommand(
            Command::new("voice")
                .about("What is wrong with a separated or borrowed voice, and where: cuts, sharp sounds, level")
                .long_about(format!("Looks at a voice (WAV, AIFF, FLAC) without its original: is it cut at the start or the end, is there a left-over after the last word, are there sharp sounds, is it too quiet or does it go under. Each finding has its time in the file. With --bed it also names the places where the music stops and the voice goes on.\n{}\nStatus 0: nothing found. 1: something found. 2: a file cannot be used.", voice::NOTE))
                .arg(Arg::new("voice").required(true).value_parser(existing_path))
                .arg(Arg::new("bed").long("bed").value_name("FILE").help("What plays below the voice, from the same moment on"))
                .arg(Arg::new("own-voice").long("own-voice").value_name("FILE").help("The same voice in its own song, to compare sharpness and level with"))
                .arg(Arg::new("own-bed").long("own-bed").value_name("FILE").requires("own-voice").help("What plays below the voice in its own song"))
                .arg(Arg::new("json").long("json").value_name("FILE").help("Write the result to this file")),
        )
        .subcommand(
            Command::new("dr")
                .about("Dynamic range, loudness, peaks and clipping of a track or folder (WAV, AIFF, DSF, DFF)")
                .arg(Arg::new("path").required(true))
                .arg(Arg::new("out").short('o').long("out")),
        )
}

/// Set by `--json`: progress goes to stderr as one JSON object per line.
static JSON_PROGRESS: AtomicBool = AtomicBool::new(false);

/// `--only levels noise` and `--only levels,noise` mean the same.
fn only_arg() -> Arg {
    Arg::new("only")
        .long("only")
        .num_args(1..)
        .value_name("TEST")
        .help("Run only these tests (names with spaces or commas between them)")
}

/// A time limit. Zero would stop every command at once.
fn positive_seconds(s: &str) -> std::result::Result<std::time::Duration, String> {
    let secs: f64 = s.parse().map_err(|_| "not a number".to_string())?;
    match std::time::Duration::try_from_secs_f64(secs) {
        Ok(d) if !d.is_zero() => Ok(d),
        _ => Err("has to be a time above 0 seconds".into()),
    }
}

/// 1 is a single run; an interval needs at least [`repeat::MIN_RUNS`].
fn repeat_count(s: &str) -> std::result::Result<usize, String> {
    match s.parse::<usize>() {
        Ok(n) if n == 1 || n >= repeat::MIN_RUNS => Ok(n),
        _ => Err(format!("use 1, or at least {}", repeat::MIN_RUNS)),
    }
}

/// `--repeat N`: the table figures as intervals over several draws of the test signals.
fn repeat_arg() -> Arg {
    Arg::new("repeat")
        .long("repeat")
        .value_name("N")
        .value_parser(repeat_count)
        .help("Measure over N realisations of the test signals (8 or more) and report every table figure as x +- y dB")
}

fn repeats(m: &clap::ArgMatches) -> Option<usize> {
    m.get_one::<usize>("repeat").copied()
}

/// `--channels 2`: feed the converter stereo and measure both channels.
fn channels_arg() -> Arg {
    Arg::new("channels")
        .long("channels")
        .value_name("N")
        .value_parser(clap::value_parser!(u32).range(1..=2))
        .default_value("1")
        .help("2: feed the converter stereo, with another signal in each channel, measure both and report the less good one")
}

/// `--input-format FORMAT` of `measure` and `quick`: the PCM file a class B converter reads.
fn input_format_arg() -> Arg {
    Arg::new("input-format")
        .long("input-format")
        .value_name("FORMAT")
        .value_parser(["pcm16", "pcm24", "pcm32", "float32", "float64"])
        .help("Class B: the samples of the WAV files the converter reads [default: pcm32]. A 32-bit file ends at 192 dB SINAD, float64 beyond 250 dB; 16 and 24 bits are dithered")
}

fn input_format(m: &clap::ArgMatches, klass: DeviceClass) -> Result<Subtype> {
    let Some(name) = m.get_one::<String>("input-format") else {
        return Ok(Subtype::Pcm32);
    };
    let dsd = m.get_one::<String>("source").is_some_and(|s| s != "pcm");
    if klass != DeviceClass::B || dsd {
        return Err(Error::Invalid(
            "--input-format is for a class B converter that reads PCM".into(),
        ));
    }
    Subtype::parse(name)
}

/// `--stop-band DB` of `measure`, `quick` and `modcheck`: the decoder that reads what a class B or C converter writes.
fn stop_band_arg() -> Arg {
    Arg::new("stop-band")
        .long("stop-band")
        .value_name("DB")
        .value_parser(["160", "220"])
        .default_value("160")
        .help("Stop band of the reference decoder that reads the DSD a converter writes. From DSD256 on 160 dB are the floor of the figures; 220 dB take longer. Compare only figures with the same one")
}

fn stop_band(m: &clap::ArgMatches) -> Result<StopBand> {
    StopBand::parse(m.get_one::<String>("stop-band").unwrap())
}

/// `--reference-modulator NAME` of `measure` and `quick`: what writes the DSD that a class A converter reads.
fn modulator_arg() -> Arg {
    Arg::new("reference-modulator")
        .long("reference-modulator")
        .value_name("NAME")
        .value_parser(["usual", "look-ahead"])
        .default_value("usual")
        .help("What writes the DSD64 a class A converter reads. look-ahead has about 25 dB less noise and distortion, so it shows more of a very good converter, and takes longer. Compare only figures with the same one")
}

fn modulator(m: &clap::ArgMatches) -> Result<Modulator> {
    Modulator::parse(m.get_one::<String>("reference-modulator").unwrap())
}

/// Record the format of the PCM input where it is not the usual one, the decoder that read the DSD of a converter, and the modulator
/// that wrote the DSD for one: `gate` and `compare` refuse results that differ in them.
fn record_conditions(res: &mut Value, dev: &Converter) {
    if dev.format() != Subtype::Pcm32 {
        res["run"]["input_format"] = json!(dev.format().name());
    }
    if dev.klass() != DeviceClass::A {
        res["run"]["decoder_stop_band_db"] = json!(dev.stop_band().db());
    } else {
        res["run"]["reference_modulator"] = json!(dev.modulator().name());
    }
}

fn channels(m: &clap::ArgMatches) -> u32 {
    *m.get_one::<u32>("channels").unwrap()
}

/// `--jobs N`: tests that run side by side.
fn jobs_arg() -> Arg {
    Arg::new("jobs")
        .long("jobs")
        .short('j')
        .value_parser(clap::value_parser!(u16).range(1..))
        .help("Tests at a time (default: one for each processor core, at most 4), or fewer when memory is short; the figures do not depend on it")
}

fn jobs(m: &clap::ArgMatches) -> usize {
    match m.get_one::<u16>("jobs") {
        Some(n) => *n as usize,
        None => std::thread::available_parallelism().map_or(1, |n| n.get().min(4)),
    }
}

fn only_list(m: &clap::ArgMatches) -> Option<Vec<String>> {
    m.get_many::<String>("only").map(|v| {
        v.flat_map(|x| x.split([',', ' ']))
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    })
}

fn progress_flag() -> Flag {
    let mut f = Flag::new();
    f.on_progress = Some(Box::new(|frac, text| {
        if JSON_PROGRESS.load(Ordering::Relaxed) {
            eprintln!("{}", json!({"progress": frac, "stage": text}));
        } else {
            eprint!("\r{:5.1} %  {:<28}", frac * 100.0, text);
        }
    }));
    f
}

/// End the human progress line; prints nothing in `--json` mode.
fn end_progress() {
    if !JSON_PROGRESS.load(Ordering::Relaxed) {
        eprintln!();
    }
}

fn progress_json_arg() -> Arg {
    Arg::new("progress-json")
        .long("json")
        .action(ArgAction::SetTrue)
        .help("Print progress on stderr as one JSON object per line")
}

fn peak_mb() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = s
        .lines()
        .find(|l| l.starts_with("VmHWM"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some(kb / 1024)
}

fn write_json(v: &Value, out: Option<&String>) -> Result<()> {
    let text = serde_json::to_string_pretty(v).unwrap() + "\n";
    match out {
        Some(p) => {
            if let Some(parent) = Path::new(p).parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(p, text)?;
        }
        None => print!("{text}"),
    }
    Ok(())
}

fn parse_u32_list(s: &str) -> Result<Vec<u32>> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            x.parse::<u32>()
                .map_err(|_| Error::Invalid(format!("invalid rate {x:?}")))
        })
        .collect()
}

/// What a class B converter is fed: PCM, or DSD from the reference modulator.
fn source_dsd(name: Option<&str>, klass: DeviceClass) -> Result<Option<u32>> {
    let Some(name) = name.filter(|n| *n != "pcm") else {
        return Ok(None);
    };
    let Some((_, rate)) = modcheck::SOURCE_RATES.iter().find(|(n, _)| *n == name) else {
        return Err(Error::Invalid(format!(
            "unknown source {name:?}: use pcm, dsd64, dsd128 or dsd256"
        )));
    };
    if klass != DeviceClass::B {
        return Err(Error::Invalid(format!(
            "source = {name:?} is for class B: class A and C devices are fed DSD anyway"
        )));
    }
    Ok(Some(*rate))
}

/// Was this option on the command line (and not only its default)?
fn given(m: &clap::ArgMatches, id: &str) -> bool {
    m.value_source(id) == Some(clap::parser::ValueSource::CommandLine)
}

/// The faults of the converter in plain words, before anything else that is printed.
fn print_faults(name: &str, v: &Value) {
    for f in v["FAIL"].as_array().into_iter().flatten() {
        eprintln!("FAIL {name}: {}", f.as_str().unwrap_or(""));
    }
}

/// The exit status of a run: 1 when the converter has a fault ([`print_faults`]); when a test failed, for example because the converter did not start; when tests were asked for by name
/// and one of them could not be measured; and when nothing was measured at all.
fn run_status(name: &str, v: &Value, asked: bool) -> ExitCode {
    let list = |k: &str| -> Vec<&str> {
        v[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    };
    let (errors, not_for, tests) = (list("errors"), list("not_applicable"), list_of_tests(v));
    let level = &v["metrics"]["level"];
    if let (Some(m), Some(d)) = (level["measured_db"].as_f64(), level["declared_db"].as_f64()) {
        if m.abs() > 0.01 {
            let as_said = if (m - d).abs() <= 0.01 {
                "as declared"
            } else {
                "not declared with gain_db"
            };
            eprintln!("{name}: the converter changes the level by {m:+.3} dB ({as_said}); every figure is referred to the level of the input");
        }
    }
    for r in v["metrics"]["channels"]["remarks"]
        .as_array()
        .into_iter()
        .flatten()
    {
        eprintln!("{name}: {}", r.as_str().unwrap_or(""));
    }
    for (v, side) in [(v, ""), (&v["right"], " (right channel)")] {
        let list = &v["metrics"]["stress"]["not_back"];
        for t in list.as_array().into_iter().flatten() {
            eprintln!("{name}: {}{side}", t.as_str().unwrap_or(""));
        }
    }
    if let (Some(asked), Some(n)) = (v["jobs"]["asked"].as_u64(), v["jobs"]["at_once"].as_u64()) {
        eprintln!("{name}: not enough memory for {asked} tests at a time, so at most {n} converted side by side");
    }
    let mut bad = v["FAIL"].as_array().is_some_and(|f| !f.is_empty());
    for (test, why) in v["not_run"].as_object().into_iter().flatten() {
        let failed = errors.contains(&test.as_str());
        let missed = asked && !not_for.contains(&test.as_str());
        bad |= failed || missed;
        if failed || asked {
            eprintln!("{name}: {test}: {}", why.as_str().unwrap_or("not run"));
        }
    }
    bad |= !errors.is_empty();
    if tests.iter().all(|t| v["not_run"].get(t).is_some()) {
        eprintln!("{name}: nothing was measured");
        bad = true;
    }
    ExitCode::from(bad as u8)
}

fn list_of_tests(v: &Value) -> Vec<&str> {
    v["run"]["tests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Options of `measure` and `quick` that would have no effect on this device are refused.
fn check_device_options(m: &clap::ArgMatches, built_in: bool, klass: DeviceClass) -> Result<()> {
    let wrong = |id: &str, why: &str| Err(Error::Invalid(format!("--{id} {why}")));
    if given(m, "out-rate") && !(built_in && klass == DeviceClass::A) {
        return wrong("out-rate", "is for the built-in class A decoder");
    }
    if given(m, "target-rate") && klass != DeviceClass::C {
        return wrong("target-rate", "is for class C");
    }
    if given(m, "stop-band") && klass == DeviceClass::A {
        return wrong(
            "stop-band",
            "is for a converter that writes DSD (class B and C)",
        );
    }
    if modulator(m)? != Modulator::Usual {
        if klass != DeviceClass::A {
            return wrong("reference-modulator", "is for class A");
        }
        let other = m.get_one::<u32>("rate").is_some_and(|r| *r != DSD_BASE);
        if other || m.try_contains_id("rates").unwrap_or(false) {
            return wrong("reference-modulator look-ahead", "is for DSD64 alone");
        }
    }
    if m.try_contains_id("rates").unwrap_or(false) && klass == DeviceClass::C {
        return wrong("rates", "is for class A and B");
    }
    Ok(())
}

/// A table of a suite file. Every key is read through it, so that no key is left aside without a word: `finish` refuses the
/// keys nobody asked for, and a value of the wrong kind is an error.
struct Keys<'a> {
    what: String,
    table: &'a toml::Table,
    asked: BTreeSet<&'static str>,
}

impl<'a> Keys<'a> {
    fn new(what: impl Into<String>, table: &'a toml::Table) -> Self {
        Keys {
            what: what.into(),
            table,
            asked: BTreeSet::new(),
        }
    }
    fn get<T>(
        &mut self,
        key: &'static str,
        kind: &str,
        read: impl Fn(&'a toml::Value) -> Option<T>,
    ) -> Result<Option<T>> {
        self.asked.insert(key);
        self.table
            .get(key)
            .map(|v| {
                read(v).ok_or_else(|| {
                    Error::Invalid(format!("{}: {key} has to be {kind}, not {v:?}", self.what))
                })
            })
            .transpose()
    }
    fn text(&mut self, key: &'static str) -> Result<Option<&'a str>> {
        self.get(key, "a text", |v| v.as_str())
    }
    fn number(&mut self, key: &'static str) -> Result<Option<f64>> {
        self.get(key, "a number", |v| {
            v.as_float().or(v.as_integer().map(|i| i as f64))
        })
    }
    fn rate(&mut self, key: &'static str) -> Result<Option<u32>> {
        self.get(key, "a rate in Hz", as_rate)
    }
    /// The key is in the file, but has no effect for the reason given.
    fn refuse(&self, key: &str, why: &str) -> Result<()> {
        match self.table.contains_key(key) {
            true => Err(Error::Invalid(format!("{}: {key} {why}", self.what))),
            false => Ok(()),
        }
    }
    fn finish(self) -> Result<()> {
        match self.table.keys().find(|k| !self.asked.contains(k.as_str())) {
            Some(k) => Err(Error::Invalid(format!(
                "{}: there is no key {k:?}; the keys are {}",
                self.what,
                self.asked.iter().copied().collect::<Vec<_>>().join(", ")
            ))),
            None => Ok(()),
        }
    }
}

fn as_rate(v: &toml::Value) -> Option<u32> {
    v.as_integer()
        .and_then(|i| u32::try_from(i).ok())
        .filter(|r| *r > 0)
}

/// A `[[device]]` of a suite file.
struct SuiteDevice<'a> {
    name: &'a str,
    klass: DeviceClass,
    command: Option<&'a str>,
    version: Option<&'a str>,
    input: Kind,
    dsd_rate: u32,
    out_rate: u32,
    target_rate: u32,
    gain_db: f64,
    rates: Vec<u32>,
    source: Option<u32>,
    channels: u32,
    /// Class B: the PCM rate and format the converter reads.
    in_rate: Option<u32>,
    format: Subtype,
    /// The image its command runs in.
    container: Option<&'a str>,
}

fn suite_device(t: &toml::Table) -> Result<SuiteDevice<'_>> {
    let mut k = Keys::new("[[device]]", t);
    let name = k
        .text("name")?
        .ok_or_else(|| Error::Format("[[device]] missing name".into()))?;
    k.what = format!("device {name:?}");
    let adapter = k.text("adapter")?;
    let own = k.text("command")?;
    let command = match (adapter, own) {
        (Some("reference"), Some(_)) => {
            return Err(Error::Invalid(format!(
                "device {name:?}: adapter = \"reference\" is the built-in one and takes no command"
            )))
        }
        (None | Some("reference"), None) => None,
        (_, Some(c)) => Some(c),
        (Some("cli"), None) => Some(preset_command(name).ok_or_else(|| {
            Error::Invalid(format!(
                "device {name:?}: adapter = \"cli\" needs a command"
            ))
        })?),
        (Some(other), None) => Some(preset_command(other).ok_or_else(|| {
            Error::Invalid(format!(
                "device {name:?}: unknown adapter {other:?}: use reference, cli or a known tool"
            ))
        })?),
    };
    let klass = match k.text("class")?.unwrap_or("A") {
        "A" => DeviceClass::A,
        "B" => DeviceClass::B,
        "C" => DeviceClass::C,
        other => return Err(Error::Invalid(format!("unknown device class {other:?}"))),
    };
    let input = match k.text("input_ext")? {
        None | Some("dsf") => Kind::Dsf,
        Some("dff") => Kind::Dff,
        Some(other) => {
            return Err(Error::Invalid(format!(
                "device {name:?}: input_ext is dsf or dff, not {other:?}"
            )))
        }
    };
    let d = SuiteDevice {
        name,
        klass,
        command,
        version: k.text("version")?,
        input,
        dsd_rate: k.rate("dsd_rate")?.unwrap_or(2_822_400),
        out_rate: k.rate("out_rate")?.unwrap_or(352_800),
        target_rate: k.rate("target_rate")?.unwrap_or(11_289_600),
        gain_db: k.number("gain_db")?.unwrap_or(0.0),
        rates: k
            .get("rates", "a list of rates in Hz", |v| {
                v.as_array()?.iter().map(as_rate).collect()
            })?
            .unwrap_or_default(),
        source: source_dsd(k.text("source")?, klass)?,
        channels: k
            .get("channels", "1 or 2", |v| {
                as_rate(v).filter(|n| (1..=2).contains(n))
            })?
            .unwrap_or(1),
        in_rate: k.rate("in_rate")?,
        format: k
            .get(
                "input_format",
                "pcm16, pcm24, pcm32, float32 or float64",
                |v| Subtype::parse(v.as_str()?).ok(),
            )?
            .unwrap_or(Subtype::Pcm32),
        container: k.text("container")?,
    };
    if command.is_some() {
        k.refuse("out_rate", "is for the built-in class A decoder")?;
    } else {
        k.refuse("gain_db", "is for a converter with a command")?;
        k.refuse("version", "is for a converter with a command")?;
        k.refuse("source", "is for a converter with a command")?;
        k.refuse("container", "is for a converter with a command")?;
    }
    if klass != DeviceClass::B || d.source.is_some() {
        k.refuse("in_rate", "is for a class B converter that reads PCM")?;
        k.refuse("input_format", "is for a class B converter that reads PCM")?;
    }
    if d.container.is_some() {
        k.refuse(
            "version",
            "is for a command without a container: the result names the image",
        )?;
    }
    if klass != DeviceClass::A {
        k.refuse("out_rate", "is for the built-in class A decoder")?;
    }
    if klass != DeviceClass::A || command.is_none() {
        k.refuse("input_ext", "is for a class A converter with a command")?;
    }
    if klass == DeviceClass::C {
        k.refuse("rates", "is for class A and B")?;
    } else {
        k.refuse("target_rate", "is for class C")?;
    }
    k.finish()?;
    // After the check of the keys, which names a misspelt one. It was measured as the built-in converter, and a forgotten command
    // gave that one's good figures under this name.
    if adapter.is_none() && own.is_none() {
        return Err(Error::Invalid(format!(
            "device {name:?}: a command is needed, or adapter = \"reference\" for the built-in one"
        )));
    }
    Ok(d)
}

/// A suite file: its settings and its devices, every key checked before anything is measured.
struct Suite<'a> {
    name: Option<&'a str>,
    profile: Option<&'a str>,
    out: Option<&'a str>,
    in_rate: u32,
    repeat: usize,
    engine: Engine,
    devices: Vec<SuiteDevice<'a>>,
}

fn read_suite(doc: &toml::Table) -> Result<Suite<'_>> {
    let mut top = Keys::new("suite file", doc);
    let settings = top.get("suite", "a [suite] table", |v| v.as_table())?;
    let tables: Vec<&toml::Table> = top
        .get("device", "a list of [[device]] tables", |v| {
            v.as_array()?.iter().map(|d| d.as_table()).collect()
        })?
        .ok_or_else(|| Error::Format("suite has no [[device]] tables".into()))?;
    top.finish()?;
    let (mut name, mut profile, mut out, mut in_rate) = (None, None, None, None);
    let (mut repeat, mut engine) = (None, Engine::Podman);
    if let Some(t) = settings {
        let mut k = Keys::new("[suite]", t);
        (name, profile) = (k.text("name")?, k.text("profile")?);
        (out, in_rate) = (k.text("out")?, k.rate("in_rate")?);
        repeat = k.get("repeat", "1, or a whole number of at least 8", |v| {
            repeat_count(&v.as_integer()?.to_string()).ok()
        })?;
        if let Some(e) = k.text("engine")? {
            engine = Engine::parse(e)?;
        }
        k.finish()?;
    }
    Ok(Suite {
        name,
        profile,
        out,
        in_rate: in_rate.unwrap_or(88_200),
        repeat: repeat.unwrap_or(1),
        engine,
        devices: tables
            .into_iter()
            .map(suite_device)
            .collect::<Result<_>>()?,
    })
}

/// A suite file as TOML.
fn read_toml(path: &Path) -> Result<toml::Table> {
    toml::from_str(&std::fs::read_to_string(path)?)
        .map_err(|e| Error::Format(format!("{}: {e}", path.display())))
}

/// A device of a suite file at one DSD rate, ready to be measured. Its container image is looked up here.
fn suite_converter(d: &SuiteDevice, dsd_rate: u32, engine: Engine) -> Result<Converter> {
    let container = d
        .container
        .map(|image| Container::new(engine, image))
        .transpose()
        .map_err(|e| Error::Invalid(format!("device {:?}: {e}", d.name)))?;
    let program = build_program(
        if d.command.is_some() {
            d.name
        } else {
            "reference"
        },
        d.klass,
        dsd_rate,
        d.out_rate,
        d.target_rate,
        d.gain_db,
        d.rates.clone(),
        d.command,
        d.source,
        d.input,
    );
    let c = Converter::new(program)
        .with_format(d.format)
        .in_container(container);
    measure::check_dsd_rates(&c)?;
    Ok(c)
}

/// A device of a suite file as a decoder for the null test.
fn suite_decoder(d: &SuiteDevice) -> Result<Decoder> {
    if d.container.is_some() {
        return Err(Error::Invalid(format!(
            "device {:?}: the null test runs no containers",
            d.name
        )));
    }
    match d.command {
        None => Ok(Decoder::reference(Some(d.name), d.out_rate, d.gain_db)),
        Some(cmd) => Decoder::command(d.name, cmd, d.input, d.gain_db),
    }
}

/// `audioproof null` on one DSD file.
fn cmd_null_dsd(
    s: &clap::ArgMatches,
    source: &Path,
    names: &[&String],
    opts: &nulltest::NullOptions,
) -> Result<ExitCode> {
    let doc: toml::Table = match s.get_one::<String>("suite") {
        Some(p) => read_toml(Path::new(p))?,
        None => toml::Table::new(),
    };
    let suite = match doc.is_empty() {
        true => None,
        false => Some(read_suite(&doc)?),
    };
    let mut decoders = vec![];
    for n in names {
        let named = suite
            .iter()
            .flat_map(|s| &s.devices)
            .find(|d| d.name == n.as_str());
        decoders.push(match named {
            Some(t) => suite_decoder(t)?,
            None => Decoder::parse(n)?,
        });
    }
    if decoders.len() == 1 {
        decoders.insert(0, Decoder::reference(None, 352_800, 0.0));
    }
    let ctl = progress_flag();
    let res = decoders::null_file(source, &decoders, opts, &ctl)?;
    end_progress();
    let out = PathBuf::from(
        s.get_one::<String>("out")
            .map_or("null-report", String::as_str),
    );
    std::fs::create_dir_all(&out)?;
    std::fs::write(
        out.join("results.json"),
        serde_json::to_string_pretty(&res).unwrap() + "\n",
    )?;
    for p in res["pairs"].as_array().unwrap() {
        println!(
            "Result: {} against {}: {}",
            p["b"].as_str().unwrap_or(""),
            p["a"].as_str().unwrap_or(""),
            p["verdict"]["headline"].as_str().unwrap_or("")
        );
    }
    let pairs = res["pairs"].as_array().unwrap();
    Ok(null_status(
        pairs
            .iter()
            .map(|p| (p["b"].as_str().unwrap_or(""), &p["result"])),
    ))
}

/// With `--gate`: name every limit that is exceeded, and end with status 1 when there is one.
fn null_status<'a>(results: impl Iterator<Item = (&'a str, &'a Value)>) -> ExitCode {
    let mut bad = false;
    for (name, r) in results {
        for e in r["limits"]["exceeded"].as_array().into_iter().flatten() {
            eprintln!("FAIL {name}: {}", e.as_str().unwrap_or(""));
            bad = true;
        }
    }
    ExitCode::from(bad as u8)
}

#[allow(clippy::too_many_arguments)] // one argument per CLI option
fn build_program(
    spec: &str,
    klass: DeviceClass,
    rate: u32,
    out_rate: u32,
    target_rate: u32,
    gain_db: f64,
    extra_rates: Vec<u32>,
    cmd_override: Option<&str>,
    source_dsd: Option<u32>,
    input: Kind,
) -> Program {
    if spec == "reference" && cmd_override.is_none() {
        let dev = match klass {
            DeviceClass::A => ReferenceDevice::new_class_a(rate, out_rate),
            DeviceClass::B => ReferenceDevice::new(rate),
            DeviceClass::C => ReferenceDevice::new_class_c(rate, target_rate),
        };
        return Program::BuiltIn(dev.with_rates(extra_rates));
    }
    let command = cmd_override
        .or_else(|| preset_command(spec))
        .unwrap_or(spec)
        .to_string();
    match klass {
        DeviceClass::A => {
            let mut dev = CliDeviceA::new(spec, command, rate, gain_db);
            dev.rates = extra_rates;
            dev.input_kind = input;
            Program::A(dev)
        }
        DeviceClass::B => Program::B(CliDevice {
            name: spec.into(),
            command,
            dsd_rate: rate,
            gain_db,
            source_dsd,
            rates: extra_rates,
        }),
        DeviceClass::C => Program::C(CliDeviceC::new(spec, command, rate, target_rate, gain_db)),
    }
}

/// A device of the matrix as `null` writes decoders: a known tool or `NAME=COMMAND`.
fn matrix_device(text: &str, klass: DeviceClass, rate: u32) -> Result<Box<dyn Device>> {
    let wrong = |why: &str| Err(Error::Invalid(format!("{text:?}: {why}")));
    if klass == DeviceClass::B && !(text.contains('=') && text.contains("{input}")) {
        return wrong("a modulator is NAME=COMMAND with {input} and {output}");
    }
    match Decoder::parse(text)? {
        Decoder::Reference { .. } => wrong("the built-in decoder is always measured"),
        Decoder::Command {
            pcm_in, dsd_out, ..
        } if pcm_in.is_some() || dsd_out => wrong("pcm: and dsd: are for the null test"),
        Decoder::Command {
            input: Kind::Dff, ..
        } if klass == DeviceClass::B => wrong("dff: is for a decoder"),
        Decoder::Command {
            name,
            command,
            input,
            ..
        } => Ok(Box::new(Converter::new(build_program(
            &name,
            klass,
            rate,
            352_800,
            rate,
            0.0,
            vec![],
            Some(&command),
            None,
            input,
        )))),
    }
}

fn cmd_listener(s: &clap::ArgMatches) -> Result<ExitCode> {
    let changed: Vec<&Path> = s
        .get_many::<String>("changed")
        .unwrap()
        .map(Path::new)
        .collect();
    let limits = listener::Limits {
        visqol: s.get_one("min-visqol").copied(),
        two_f: s.get_one("min-2f").copied(),
    };
    let seabass = s.get_one::<String>("seabass").map(String::as_str);
    let original = Path::new(s.get_one::<String>("reference").unwrap());
    let r = match listener::rank(original, &changed, seabass, &limits, jobs(s), &NoControl) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: nothing was scored: {e}");
            return Ok(ExitCode::from(2));
        }
    };
    println!("{}", listener::table(&r));
    if let (Some(asked), Some(n)) = (r["jobs"]["asked"].as_u64(), r["jobs"]["at_once"].as_u64()) {
        eprintln!(
            "not enough memory to score {asked} files at a time, so at most {n} ran side by side"
        );
    }
    if let Some(p) = s.get_one::<String>("json") {
        std::fs::write(p, serde_json::to_string_pretty(&r).unwrap() + "\n")?;
    }
    Ok(ExitCode::from(if !listener::scored(&r) {
        2
    } else {
        u8::from(r["pass"] == false)
    }))
}

fn cmd_voice(s: &clap::ArgMatches) -> Result<ExitCode> {
    let path = |name: &str| s.get_one::<String>(name).map(Path::new);
    let files = voice::Files {
        voice: path("voice").unwrap(),
        bed: path("bed"),
        own_voice: path("own-voice"),
        own_bed: path("own-bed"),
    };
    let r = match voice::check(&files, &NoControl) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return Ok(ExitCode::from(2));
        }
    };
    println!("{}", voice::table(&r));
    if let Some(p) = s.get_one::<String>("json") {
        std::fs::write(p, serde_json::to_string_pretty(&r).unwrap() + "\n")?;
    }
    let found = r["findings"].as_array().is_some_and(|f| !f.is_empty());
    Ok(ExitCode::from(u8::from(found)))
}

fn cmd_stimuli(s: &clap::ArgMatches) -> Result<ExitCode> {
    let want = match s.get_one::<String>("check") {
        Some(p) => stimuli::parse(&std::fs::read_to_string(p)?)?,
        None => stimuli::parse(stimuli::PUBLISHED)?,
    };
    let ctl = progress_flag();
    let mut got = stimuli::Table::new();
    for (i, klass) in [DeviceClass::A, DeviceClass::B].into_iter().enumerate() {
        ctl.progress(i as f64 / 2.0, &format!("class {} files", klass.as_str()));
        let part = CancelOnly(&ctl);
        got.extend(stimuli::collect(klass, jobs(s), &part)?);
    }
    ctl.progress(1.0, "Finished");
    end_progress();
    if let Some(p) = s.get_one::<String>("write") {
        std::fs::write(p, stimuli::render(&got))?;
        println!("wrote {p}: {} files", got.len());
        return Ok(ExitCode::SUCCESS);
    }
    let (ok, lines) = stimuli::judge(&want, &got, s.get_flag("strict-dsd"));
    println!("{}", lines.join("\n"));
    Ok(ExitCode::from(!ok as u8))
}

fn cmd_matrix(s: &clap::ArgMatches) -> Result<ExitCode> {
    let rate = *s.get_one::<u32>("rate").unwrap();
    if rate == 0 || rate % matrix::IN_RATE != 0 {
        return Err(Error::Invalid(format!(
            "--rate {rate}: the DSD rate has to be a multiple of {} Hz",
            matrix::IN_RATE
        )));
    }
    let mut devices: Vec<Box<dyn Device>> = vec![
        Box::new(ReferenceDevice::new_class_a(rate, 352_800)),
        Box::new(ReferenceDevice {
            name: "reference modulator".into(),
            ..ReferenceDevice::new(rate)
        }),
    ];
    for (id, klass) in [("decoder", DeviceClass::A), ("modulator", DeviceClass::B)] {
        for text in s.get_many::<String>(id).unwrap_or_default() {
            devices.push(matrix_device(text, klass, rate)?);
        }
    }
    let without = |t: &str| {
        s.get_many::<String>("without")
            .unwrap_or_default()
            .any(|w| w == t)
    };
    let tools = matrix::Tools {
        sox: s.get_one::<String>("sox").unwrap().clone(),
        ffmpeg: s.get_one::<String>("ffmpeg").unwrap().clone(),
        without_sox: without("sox"),
        without_ffmpeg: without("ffmpeg"),
    };
    let ctl = progress_flag();
    let input = matrix::Input {
        // the command line takes numbers only
        rate: s.get_one::<String>("in-rate").unwrap().parse().unwrap(),
        channels: channels(s),
    };
    let r = matrix::run_with(&devices, &tools, input, &ctl)?;
    end_progress();
    print!("{}", matrix::table(&r));
    if let Some(out) = s.get_one::<String>("out") {
        write_json(&r, Some(out))?;
    }
    Ok(ExitCode::from((r["complete"] != true) as u8))
}

fn cmd_dr(path: &Path) -> Result<Value> {
    let ctl = progress_flag();
    if path.is_dir() {
        let mut tracks = Vec::new();
        let mut drs = Vec::new();
        let mut entries: Vec<PathBuf> = std::fs::read_dir(path)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for p in entries {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                ext.as_str(),
                "wav" | "aif" | "aiff" | "aifc" | "dsf" | "dff"
            ) {
                let r = content::analyse(&p, &ctl)?;
                if let Some(d) = r["dr"].as_i64() {
                    drs.push(d as f64);
                }
                tracks.push(r);
            }
        }
        end_progress();
        let album_dr = if drs.is_empty() {
            Value::Null
        } else {
            json!(((drs.iter().sum::<f64>() / drs.len() as f64) + 0.5).floor() as i64)
        };
        return Ok(
            json!({"folder": path.display().to_string(), "album_dr": album_dr, "tracks": tracks}),
        );
    }
    let r = content::analyse(path, &ctl)?;
    end_progress();
    Ok(r)
}

/// The first line a device's `version` command prints; it goes into the results.
fn device_version(command: &str) -> Result<String> {
    let words = audioproof::device::split_command(command)?;
    let (prog, args) = words
        .split_first()
        .ok_or_else(|| Error::Invalid("version is an empty command".into()))?;
    let o = std::process::Command::new(prog)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| Error::Invalid(format!("version command {prog:?}: {e}")))?;
    if !o.status.success() {
        return Err(Error::Invalid(format!(
            "version command {command:?} ended with {}",
            o.status
        )));
    }
    let text = [o.stdout, o.stderr].concat();
    let text = String::from_utf8_lossy(&text);
    match text.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some(l) => Ok(l.to_string()),
        None => Err(Error::Invalid(format!(
            "version command {command:?} printed nothing"
        ))),
    }
}

/// The folder name for a device name: every character but letters, digits, `-` and `_` becomes `-`, so that
/// the result stays in the output folder. The same rule as `safe_name` in the Python tool (`plan.py`).
fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// Two names that become one folder would overwrite each other's results: refused before anything is measured.
fn check_folder_names<'a>(names: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for name in names {
        let folder = safe_name(name);
        // Windows and macOS take `DAC` and `dac` for one folder
        let key = folder.to_lowercase();
        if let Some(first) = seen.get(&key) {
            return Err(Error::Invalid(format!(
                "devices {first:?} and {name:?} would both write the report folder {folder:?}: \
                 give them names that differ in letters, digits, - or _"
            )));
        }
        seen.insert(key, name);
    }
    Ok(())
}

fn cmd_run(
    suite_path: &Path,
    out_override: Option<&String>,
    prof_override: Option<&String>,
    only: Option<Vec<String>>,
    repeat: Option<usize>,
    jobs: usize,
) -> Result<ExitCode> {
    let doc = read_toml(suite_path)?;
    let suite = read_suite(&doc)?;
    let profile = prof_override
        .map(String::as_str)
        .or(suite.profile)
        .unwrap_or("quick");
    let out_dir = PathBuf::from(
        out_override
            .map(String::as_str)
            .or(suite.out)
            .unwrap_or("report"),
    );
    check_folder_names(suite.devices.iter().map(|d| d.name))?;
    // every device and every version before the first measurement, so that an error in the last one does not cost the others
    let mut devs = vec![];
    for d in &suite.devices {
        devs.push(suite_converter(d, d.dsd_rate, suite.engine)?);
    }
    let versions = suite
        .devices
        .iter()
        .map(|d| d.version.map(device_version).transpose())
        .collect::<Result<Vec<_>>>()?;
    std::fs::create_dir_all(&out_dir)?;
    let ctl = progress_flag();
    let mut had_error = false;
    if let (Some(name), false) = (suite.name, JSON_PROGRESS.load(Ordering::Relaxed)) {
        eprintln!("suite {name}");
    }
    for ((d, dev), version) in suite.devices.iter().zip(&devs).zip(versions) {
        let (name, klass) = (d.name, d.klass);
        if !JSON_PROGRESS.load(Ordering::Relaxed) {
            eprintln!(
                "measuring {name} (class {}, profile {profile}) ...",
                klass.as_str()
            );
        }
        let measured = stereo::measure(
            dev,
            profile,
            d.in_rate.unwrap_or(suite.in_rate),
            only.as_deref(),
            repeat.unwrap_or(suite.repeat),
            jobs,
            d.channels,
            &ctl,
        );
        end_progress();
        let mut res = match measured {
            // a setting of this device; the others are measured
            Err(Error::StereoOnly(e)) => {
                eprintln!("{e}");
                had_error = true;
                // one of an earlier run would pass for the result of this one
                let old = out_dir.join(safe_name(name)).join("results.json");
                match std::fs::remove_file(&old) {
                    Ok(()) => eprintln!("{name}: removed the result of an earlier run"),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
                continue;
            }
            r => r?,
        };
        floors::add(&mut res, dev, d.in_rate.unwrap_or(suite.in_rate), &ctl)?;
        print_faults(name, &res);
        if let Some(t) = stereo::table(&res["metrics"]) {
            println!("{name}\n{t}\n");
        }
        if let Some(t) = repeat::table(&res["metrics"]) {
            println!("{name}\n{t}\n");
        }
        if run_status(name, &res, only.is_some()) != ExitCode::SUCCESS {
            had_error = true;
        }
        if let Some(v) = version {
            res["device_version"] = json!(v);
        }
        record_conditions(&mut res, dev);
        if let Some(c) = dev.container() {
            res["container"] = json!({"image": c.image(), "id": c.id()});
        }
        let dev_dir = out_dir.join(safe_name(name));
        std::fs::create_dir_all(&dev_dir)?;
        std::fs::write(
            dev_dir.join("results.json"),
            serde_json::to_string_pretty(&res).unwrap() + "\n",
        )?;
        let _ = plots::render_all(&res, &dev_dir.join("plots"))?;
    }
    Ok(if had_error {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn cmd_compare_devices(s: &clap::ArgMatches) -> Result<ExitCode> {
    let doc = read_toml(Path::new(s.get_one::<String>("suite").unwrap()))?;
    let suite = read_suite(&doc)?;
    let mut entries = vec![];
    let mut names = BTreeSet::new();
    for d in &suite.devices {
        if !names.insert(d.name) {
            return Err(Error::Invalid(format!(
                "two devices have the name {:?}: the table could not tell them apart",
                d.name
            )));
        }
        // every rate is fed to class A by us, and asked of class B in its command
        let fixed = d.command.is_some_and(|c| !c.contains("{rate}"));
        if d.klass == DeviceClass::B && !d.rates.is_empty() && fixed {
            return Err(Error::Invalid(format!(
                "device {:?}: rates needs {{rate}} in the command",
                d.name
            )));
        }
        let version = d.version.map(device_version).transpose()?;
        let mut rates = vec![d.dsd_rate];
        rates.extend(&d.rates);
        rates.sort_unstable();
        rates.dedup();
        for rate in rates {
            entries.push(compare_devices::Entry {
                name: d.name.into(),
                version: version.clone(),
                converter: suite_converter(d, rate, suite.engine)?,
                in_rate: d.in_rate.unwrap_or(suite.in_rate),
                channels: d.channels,
            });
        }
    }
    let profile = s.get_one::<String>("profile").map(String::as_str);
    let settings = compare_devices::Settings {
        profile: profile.or(suite.profile).unwrap_or("quick"),
        repeat: repeats(s).unwrap_or(suite.repeat),
        jobs: jobs(s),
        sort: s.get_one::<String>("sort").unwrap(),
    };
    // before the measurement, which is long
    let out = s.get_one::<String>("out").map(String::as_str);
    let out = out.or(suite.out).map(PathBuf::from);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir)?;
    }
    if let (Some(name), false) = (suite.name, JSON_PROGRESS.load(Ordering::Relaxed)) {
        eprintln!("suite {name}");
    }
    let ctl = progress_flag();
    let r = compare_devices::run(&entries, &settings, &ctl)?;
    end_progress();
    let json = serde_json::to_string_pretty(&r).unwrap() + "\n";
    let (markdown, csv) = (compare_devices::markdown(&r), compare_devices::csv(&r));
    if let Some(dir) = out {
        for (name, text) in [
            ("comparison.md", &markdown),
            ("comparison.csv", &csv),
            ("comparison.json", &json),
        ] {
            std::fs::write(dir.join(name), text)?;
        }
    }
    match s.get_one::<String>("format").unwrap().as_str() {
        "csv" => print!("{csv}"),
        "json" => print!("{json}"),
        _ => print!("{markdown}"),
    }
    Ok(ExitCode::from((r["complete"] != true) as u8))
}

fn dispatch(m: &clap::ArgMatches) -> Result<ExitCode> {
    if let Some(Ok(Some(t))) = m
        .subcommand()
        .map(|(_, s)| s.try_get_one::<u64>("command-timeout"))
    {
        audioproof::device::set_command_timeout(std::time::Duration::from_secs(*t));
    }
    match m.subcommand() {
        Some(("versions", _)) => {
            println!("audioproof {} (Rust)", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Some(("file", s)) => {
            let path = Path::new(s.get_one::<String>("path").unwrap());
            let ctl = progress_flag();
            let v = fileanalysis::analyse_file(
                path,
                &ctl,
                !s.get_flag("no-spectrum"),
                path.file_name().and_then(|x| x.to_str()),
            )?;
            end_progress();
            write_json(&v, s.get_one::<String>("out"))?;
            Ok(ExitCode::SUCCESS)
        }
        Some(("stimulus", s)) => {
            let out = s.get_one::<String>("out").unwrap();
            let rate = *s.get_one::<u32>("rate").unwrap();
            let secs = *s.get_one::<f64>("seconds").unwrap();
            let f0 = *s.get_one::<f64>("freq").unwrap();
            let level = s
                .get_one::<f64>("level")
                .copied()
                .unwrap_or_else(audioproof::levels::ref_dbfs);
            let fs = 352_800u32.min(rate);
            let n = (secs * fs as f64) as usize;
            let a = audioproof::levels::db_to_amp(level);
            let w = 2.0 * std::f64::consts::PI * f0;
            let src = move || -> Box<dyn Iterator<Item = Vec<f64>>> {
                Box::new((0..n).step_by(1 << 16).map(move |st| {
                    (st..(st + (1 << 16)).min(n))
                        .map(|k| a * (w * (k as f64 / fs as f64)).sin())
                        .collect()
                }))
            };
            let kind = if out.ends_with(".dff") {
                Kind::Dff
            } else {
                Kind::Dsf
            };
            let ctl = progress_flag();
            let info = audioproof::encodefile::encode_to_file(
                &src,
                n,
                fs,
                rate,
                kind,
                Path::new(out),
                &ctl as &dyn Control,
            )?;
            end_progress();
            println!(
                "wrote {out}: {} ({} overloaded samples)",
                info.ntf, info.overload_samples
            );
            Ok(ExitCode::SUCCESS)
        }
        Some(("modulate", s)) => {
            let ip = PathBuf::from(s.get_one::<String>("input").unwrap());
            let o = s.get_one::<String>("output").unwrap();
            let rate = *s.get_one::<u32>("rate").unwrap();
            let lim = PEAK_LIMIT;
            let mut head = pcm::PcmStream::open(&ip)?;
            let (fs, n) = (head.rate, head.frames as usize);
            if head.channels == 1 {
                // `src` cannot report a bad sample, it would only end early: read the file once
                // before the output is made
                let mut c = vec![Vec::new()];
                while head.read_frames(1 << 16, &mut c)? > 0 {
                    c[0].clear();
                }
                let src = move || -> Box<dyn Iterator<Item = Vec<f64>>> {
                    let Ok(mut st) = pcm::PcmStream::open(&ip) else {
                        return Box::new(std::iter::empty());
                    };
                    Box::new(std::iter::from_fn(move || {
                        let mut c = vec![Vec::new()];
                        match st.read_frames(1 << 16, &mut c) {
                            Ok(k) if k > 0 => Some(
                                c.remove(0)
                                    .into_iter()
                                    .map(|v| v.clamp(-lim, lim))
                                    .collect(),
                            ),
                            _ => None,
                        }
                    }))
                };
                audioproof::encodefile::encode_to_file(
                    &src,
                    n,
                    fs,
                    rate,
                    Kind::Dsf,
                    Path::new(o),
                    &NoControl,
                )?;
            } else {
                let (x, _) = head.read_all()?;
                let bits: Vec<Vec<i8>> = x
                    .iter()
                    .map(|c| {
                        audioproof::modulator::encode(
                            &c.iter().map(|v| v.clamp(-lim, lim)).collect::<Vec<_>>(),
                            fs,
                            rate,
                            None,
                            1.0,
                        )
                        .map(|r| r.0)
                    })
                    .collect::<Result<_>>()?;
                audioproof::dsd::write_file(Path::new(o), Kind::Dsf, &bits, rate)?;
            }
            if let (Ok(p), Some(mb)) = (std::env::var("AUDIOPROOF_CHILD_PEAK_FILE"), peak_mb()) {
                let old: u64 = std::fs::read_to_string(&p)
                    .ok()
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(0);
                let _ = std::fs::write(p, old.max(mb).to_string());
            }
            Ok(ExitCode::SUCCESS)
        }
        Some(("measure", s)) => {
            let spec = s.get_one::<String>("device").unwrap();
            let klass = match s.get_one::<String>("class").unwrap().as_str() {
                "A" => DeviceClass::A,
                "C" => DeviceClass::C,
                _ => DeviceClass::B,
            };
            let rate = *s.get_one::<u32>("rate").unwrap();
            let out_rate = *s.get_one::<u32>("out-rate").unwrap();
            let target_rate = *s.get_one::<u32>("target-rate").unwrap();
            let profile = s.get_one::<String>("profile").unwrap();
            let in_rate = *s.get_one::<u32>("in-rate").unwrap();
            let only = only_list(s);
            let extra = match s.get_one::<String>("rates") {
                Some(r) => parse_u32_list(r)?,
                None => vec![],
            };
            let program = build_program(
                spec,
                klass,
                rate,
                out_rate,
                target_rate,
                0.0,
                extra,
                None,
                source_dsd(s.get_one::<String>("source").map(String::as_str), klass)?,
                Kind::Dsf,
            );
            let dev = Converter::new(program)
                .with_format(input_format(s, klass)?)
                .with_stop_band(stop_band(s)?)
                .with_modulator(modulator(s)?);
            check_device_options(s, spec == "reference", klass)?;
            let ctl = progress_flag();
            let mut v = stereo::measure(
                &dev,
                profile,
                in_rate,
                only.as_deref(),
                repeats(s).unwrap_or(1),
                jobs(s),
                channels(s),
                &ctl,
            )?;
            record_conditions(&mut v, &dev);
            floors::add(&mut v, &dev, in_rate, &ctl)?;
            end_progress();
            print_faults(spec, &v);
            if let Some(t) = stereo::table(&v["metrics"]) {
                eprintln!("{t}");
            }
            // the result itself may go to stdout
            if let Some(t) = repeat::table(&v["metrics"]) {
                eprintln!("{t}");
            }
            write_json(&v, s.get_one::<String>("out"))?;
            if let Some(dir) = s.get_one::<String>("plots") {
                let written = plots::render_all(&v, Path::new(dir))?;
                eprintln!("wrote {} plot(s) to {dir}", written.len());
            }
            Ok(run_status(spec, &v, only.is_some()))
        }
        Some(("quick", s)) => {
            let conv = s.get_one::<String>("converter").unwrap();
            let cmd = s.get_one::<String>("command").map(String::as_str);
            let klass = match s.get_one::<String>("class").unwrap().as_str() {
                "B" => DeviceClass::B,
                "C" => DeviceClass::C,
                _ => DeviceClass::A,
            };
            let rate = *s.get_one::<u32>("rate").unwrap();
            let out_rate = *s.get_one::<u32>("out-rate").unwrap();
            let target_rate = *s.get_one::<u32>("target-rate").unwrap();
            let profile = s.get_one::<String>("profile").unwrap();
            let in_rate = *s.get_one::<u32>("in-rate").unwrap();
            let out_dir = PathBuf::from(s.get_one::<String>("out").unwrap());
            let program = build_program(
                conv,
                klass,
                rate,
                out_rate,
                target_rate,
                0.0,
                vec![],
                cmd,
                source_dsd(s.get_one::<String>("source").map(String::as_str), klass)?,
                Kind::Dsf,
            );
            let dev = Converter::new(program)
                .with_format(input_format(s, klass)?)
                .with_stop_band(stop_band(s)?)
                .with_modulator(modulator(s)?);
            check_device_options(s, conv == "reference" && cmd.is_none(), klass)?;
            let ctl = progress_flag();
            let runs = repeats(s).unwrap_or(1);
            let mut v = stereo::measure(
                &dev,
                profile,
                in_rate,
                None,
                runs,
                jobs(s),
                channels(s),
                &ctl,
            )?;
            record_conditions(&mut v, &dev);
            floors::add(&mut v, &dev, in_rate, &ctl)?;
            end_progress();
            print_faults(conv, &v);
            if let Some(t) = stereo::table(&v["metrics"]) {
                println!("{t}\n");
            }
            if let Some(t) = repeat::table(&v["metrics"]) {
                println!("{t}\n");
            }
            std::fs::create_dir_all(&out_dir)?;
            let res_path = out_dir.join("results.json");
            std::fs::write(&res_path, serde_json::to_string_pretty(&v).unwrap() + "\n")?;
            let written = plots::render_all(&v, &out_dir.join("plots"))?;
            println!("wrote {} ({} plot(s))", res_path.display(), written.len());
            Ok(run_status(conv, &v, false))
        }
        Some(("run", s)) => cmd_run(
            Path::new(s.get_one::<String>("suite").unwrap()),
            s.get_one::<String>("out"),
            s.get_one::<String>("profile"),
            only_list(s),
            repeats(s),
            jobs(s),
        ),
        Some(("null", s)) => {
            let strict = nulltest::NullLimits::default();
            let limit = |id: &str, d: f64| s.get_one::<f64>(id).copied().unwrap_or(d);
            let limits = s.get_flag("gate").then(|| nulltest::NullLimits {
                gain_db: limit("max-gain-db", strict.gain_db),
                delay_us: limit("max-offset-us", strict.delay_us),
                depth_db: limit("min-depth-db", strict.depth_db),
                length_ms: limit("max-length-ms", strict.length_ms),
                inverted: s.get_flag("allow-inverted"),
            });
            let opts = nulltest::NullOptions {
                limits,
                trim_start: *s.get_one::<f64>("trim-start").unwrap(),
                trim_end: *s.get_one::<f64>("trim-end").unwrap(),
                start: *s.get_one::<f64>("start").unwrap(),
                duration: s.get_one::<f64>("duration").copied(),
                rate: None,
                max_delay: *s.get_one::<f64>("max-delay").unwrap(),
                polarity_auto: s.get_one::<String>("polarity").unwrap() == "auto",
                gain_match: s.get_one::<String>("gain").unwrap() == "match",
                diff_gain_db: *s.get_one::<f64>("diff-gain-db").unwrap(),
                band_hz: 20000.0,
            };
            let mut items: Vec<&String> = s.get_many("items").unwrap_or_default().collect();
            let source = s.get_one::<String>("source").or_else(|| {
                let first = items.first()?.to_lowercase();
                (first.ends_with(".dsf") || first.ends_with(".dff")).then(|| items.remove(0))
            });
            items.extend(s.get_many::<String>("device").unwrap_or_default());
            // a wrong command line, like every other missing file or argument: status 2
            let usage = |text: String| {
                eprintln!("error: {text}\n\nFor more information, try 'audioproof null --help'.");
                Ok(ExitCode::from(2))
            };
            if let Some(src) = source {
                if items.is_empty() {
                    return usage("name at least one decoder to compare".into());
                }
                if let Err(e) = existing_path(src) {
                    return usage(e);
                }
                if given(s, "diff-wav") || given(s, "diff-gain-db") {
                    return usage("--diff-wav is for two WAV or AIFF files".into());
                }
                return cmd_null_dsd(s, Path::new(src), &items, &opts);
            }
            if given(s, "suite") {
                return usage("--suite names decoders for a DSF or DFF file".into());
            }
            let [a, b] = items[..] else {
                return usage(
                    "null needs two WAV or AIFF files, or a DSF or DFF file and decoders".into(),
                );
            };
            if let Err(e) = existing_path(a).and_then(|_| existing_path(b)) {
                return usage(e);
            }
            let (ta, fa) = nulltest::ArrayTrack::from_wav(Path::new(a))?;
            let (tb, fb) = nulltest::ArrayTrack::from_wav(Path::new(b))?;
            let diff_wav = s.get_one::<String>("diff-wav").map(Path::new);
            let mut res = nulltest::compare(&ta, &tb, &opts, diff_wav)?;
            let ch0 = res["channels"][0].clone();
            let g_b = ch0["gain_db"].as_f64().unwrap_or(0.0);
            res["verdict"] = nulltest::apply_format_limit(
                res["verdict"].clone(),
                &ch0,
                &[("A", &fa, 0.0), ("B", &fb, g_b)],
            );
            write_json(&res, s.get_one::<String>("out"))?;
            Ok(null_status([("B against A", &res)].into_iter()))
        }
        Some(("signals", s)) => {
            let klass = match s.get_one::<String>("class").unwrap().as_str() {
                "B" => DeviceClass::B,
                "C" => DeviceClass::C,
                _ => DeviceClass::A,
            };
            let ctl = progress_flag();
            let dir = Path::new(s.get_one::<String>("folder").unwrap());
            let r = decoders::write_signals(
                dir,
                klass,
                s.get_one::<String>("profile").unwrap(),
                *s.get_one::<u32>("rate").unwrap(),
                only_list(s).as_deref(),
                &ctl,
            )?;
            end_progress();
            for f in r["files"].as_array().unwrap() {
                println!(
                    "{}  {}",
                    f["sha256"].as_str().unwrap(),
                    f["file"].as_str().unwrap()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Some(("flac-decode", s)) => {
            verify::decode_to_wav(
                Path::new(s.get_one::<String>("input").unwrap()),
                Path::new(s.get_one::<String>("output").unwrap()),
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Some(("resampler", s)) => {
            let pairs: Vec<(u32, u32)> = match s.get_many("pairs") {
                Some(p) => p.copied().collect(),
                None => resampler::DEFAULT_PAIRS.to_vec(),
            };
            let command = s.get_one::<String>("command").map(String::as_str);
            let ctl = progress_flag();
            let r = resampler::run(command, &pairs, &ctl)?;
            end_progress();
            print!("{}", resampler::table(&r));
            if let Some(out) = s.get_one::<String>("out") {
                write_json(&r, Some(out))?;
            }
            let list = |k: &str| r[k].as_array().map_or(0, Vec::len);
            for e in r["errors"].as_array().into_iter().flatten() {
                eprintln!(
                    "{} to {} Hz: {}",
                    e["from_hz"],
                    e["to_hz"],
                    e["error"].as_str().unwrap_or("")
                );
            }
            Ok(ExitCode::from(
                (list("errors") > 0 || list("pairs") == 0) as u8,
            ))
        }
        Some(("pcm-stage", s)) => {
            let rates: Vec<u32> = match s.get_many::<u32>("rate-list") {
                Some(p) => p.copied().collect(),
                None => pcm_stage::DEFAULT_RATES.to_vec(),
            };
            let command = s.get_one::<String>("command").map(String::as_str);
            let target = s
                .get_one::<String>("target")
                .map(|t| pcm_stage::Target::load(Path::new(t)))
                .transpose()?;
            let ctl = progress_flag();
            let r = pcm_stage::run_channels(command, &rates, target.as_ref(), channels(s), &ctl)?;
            end_progress();
            print!("{}", pcm_stage::table(&r));
            if let Some(out) = s.get_one::<String>("out") {
                write_json(&r, Some(out))?;
            }
            let list = |k: &str| r[k].as_array().map_or(0, Vec::len);
            for e in r["errors"].as_array().into_iter().flatten() {
                eprintln!("{} Hz: {}", e["rate_hz"], e["error"].as_str().unwrap_or(""));
            }
            Ok(ExitCode::from(
                (list("errors") > 0 || list("rates") == 0) as u8,
            ))
        }
        Some(("audio-verify", s)) if s.get_flag("encoder") => {
            let opts = verify_encoder::EncoderOptions {
                command: s.get_one::<String>("command").unwrap().clone(),
                out: PathBuf::from(s.get_one::<String>("out").unwrap()),
                corpus: s.get_one::<String>("corpus").map(PathBuf::from),
                fuzz: *s.get_one::<usize>("fuzz").unwrap(),
                seed: *s.get_one::<u64>("seed").unwrap(),
                corrupt_per_file: *s.get_one::<usize>("corrupt-per-file").unwrap(),
                timeout: *s.get_one::<std::time::Duration>("timeout").unwrap(),
                flac: s.get_one::<String>("flac").cloned(),
                level: *s.get_one::<u32>("level").unwrap(),
            };
            let r = verify_encoder::run(&opts, &progress_flag());
            end_progress();
            let r = match r {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: audio-verify could not run: {e}");
                    return Ok(ExitCode::from(2));
                }
            };
            print!("{}", verify_encoder::table(&r));
            Ok(ExitCode::from((r["result"] != "pass") as u8))
        }
        Some(("audio-verify", s)) => {
            let opts = verify::VerifyOptions {
                command: s.get_one::<String>("command").unwrap().clone(),
                out: PathBuf::from(s.get_one::<String>("out").unwrap()),
                corpus: s.get_one::<String>("corpus").map(PathBuf::from),
                fuzz: *s.get_one::<usize>("fuzz").unwrap(),
                seed: *s.get_one::<u64>("seed").unwrap(),
                corrupt_per_file: *s.get_one::<usize>("corrupt-per-file").unwrap(),
                timeout: *s.get_one::<std::time::Duration>("timeout").unwrap(),
            };
            let ctl = progress_flag();
            let r = match verify::run(&opts, &ctl) {
                Ok(r) => r,
                Err(e) => {
                    end_progress();
                    eprintln!("error: audio-verify could not run: {e}");
                    return Ok(ExitCode::from(2));
                }
            };
            end_progress();
            for f in r["failures"].as_array().unwrap().iter().take(20) {
                let text = |k: &str| f[k].as_str().unwrap_or("").to_string();
                println!(
                    "FAIL {}: {}: {}",
                    text("kind"),
                    text("case"),
                    text("detail")
                );
            }
            if r["every_valid_file_failed"] == true {
                println!("The command failed on every valid file: check the command line first.");
            }
            println!(
                "audio-verify: {}: {} of {} cases passed; the command accepted {} damaged files that the reference refuses",
                r["result"].as_str().unwrap(),
                r["passed"],
                r["cases"],
                r["damaged_accepted_by_command_only"]
            );
            Ok(ExitCode::from((r["result"] != "pass") as u8))
        }
        Some(("identical", s)) => {
            let path = |k: &str| Path::new(s.get_one::<String>(k).unwrap());
            let max_shift = *s.get_one::<f64>("max-shift").unwrap();
            let mut r =
                match identical::compare(path("reference"), path("test"), max_shift, &NoControl) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("error: nothing was compared: {e}");
                        return Ok(ExitCode::from(2));
                    }
                };
            let pass = r["result"] == "identical"
                || (s.get_flag("allow-silence") && r["only_silence_moved"] == true);
            r["pass"] = json!(pass);
            println!(
                "{}: {}",
                r["result"].as_str().unwrap(),
                r["text"].as_str().unwrap()
            );
            if let Some(p) = s.get_one::<String>("json") {
                std::fs::write(p, serde_json::to_string_pretty(&r).unwrap() + "\n")?;
            }
            Ok(ExitCode::from(!pass as u8))
        }
        Some(("listener", s)) => cmd_listener(s),
        Some(("voice", s)) => cmd_voice(s),
        Some(("stimuli", s)) => cmd_stimuli(s),
        Some(("matrix", s)) => cmd_matrix(s),
        Some(("compare-devices", s)) => cmd_compare_devices(s),
        Some(("modcheck", s)) => {
            if let Some(files) = s.get_many::<String>("compare") {
                let read = |p: &String| -> Result<serde_json::Value> {
                    let text = std::fs::read_to_string(p)
                        .map_err(|e| Error::Invalid(format!("{p}: {e}")))?;
                    serde_json::from_str(&text).map_err(|e| Error::Invalid(format!("{p}: {e}")))
                };
                let compared = files
                    .map(read)
                    .collect::<Result<Vec<_>>>()
                    .and_then(|r| modcheck::compare(&r[0], &r[1]));
                let c = match compared {
                    Ok(c) => c,
                    Err(e) => {
                        // not status 1, which says that the bits differ
                        eprintln!("error: the results could not be compared: {e}");
                        return Ok(ExitCode::from(2));
                    }
                };
                for n in &c.notes {
                    println!("{n}");
                }
                println!(
                    "{} outputs identical, {} different, {} not compared",
                    c.same, c.different, c.not_compared
                );
                return Ok(match c.verdict() {
                    Some(true) => ExitCode::SUCCESS,
                    Some(false) => ExitCode::from(1),
                    None => ExitCode::from(2),
                });
            }
            let self_check = s.get_flag("reference");
            let command = s.get_one::<String>("command").cloned();
            if !self_check && command.is_none() {
                return Err(Error::Invalid(
                    "pass --reference, --command or --compare".into(),
                ));
            }
            let rates: Vec<u32> = s
                .get_many::<String>("rates")
                .unwrap()
                .map(|r| modcheck::parse_rate(r))
                .collect::<Result<_>>()?;
            let opts = modcheck::ModcheckOptions {
                command,
                source_dsd: source_dsd(
                    s.get_one::<String>("source").map(String::as_str),
                    DeviceClass::B,
                )?,
                rates,
                form: s.get_one::<String>("form").unwrap().clone(),
                in_rate: *s.get_one::<u32>("in-rate").unwrap(),
                gain_db: *s.get_one::<f64>("gain-db").unwrap(),
                at_loop: s.get_flag("at-loop"),
                input_format: s
                    .get_one::<String>("input-format")
                    .map(|f| Subtype::parse(f))
                    .transpose()?,
                out_dir: Some(PathBuf::from(s.get_one::<String>("out").unwrap())),
                stimuli: s.get_one::<String>("stimuli").map(PathBuf::from),
                floor: !s.get_flag("no-floor"),
                noise_modulation: s.get_flag("noise-modulation"),
                stop_band: stop_band(s)?,
            };
            let ctl = progress_flag();
            let res = modcheck::run(&opts, &ctl)?;
            end_progress();
            println!("{}", modcheck::table(&res));
            Ok(if res["pass"].as_bool() == Some(true) {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Some(("gate", s)) => {
            let old_p = Path::new(s.get_one::<String>("old").unwrap());
            let new_p = Path::new(s.get_one::<String>("new").unwrap());
            let scale = *s.get_one::<f64>("scale").unwrap();
            let mo = gate::load_result(old_p)?;
            let mn = gate::load_result(new_p)?;
            let accept: Vec<String> = s
                .get_many::<String>("accept")
                .map(|v| v.cloned().collect())
                .unwrap_or_default();
            let bad = gate::check_same_conditions(&mo, &mn);
            if !bad.is_empty() {
                return Err(Error::Invalid(format!(
                    "these two results cannot be compared: {}",
                    bad.join("; ")
                )));
            }
            let rows = gate::compare(&mo, &mn, scale, &accept)?;
            let old_name = old_p.file_name().and_then(|x| x.to_str()).unwrap_or("old");
            let new_name = new_p.file_name().and_then(|x| x.to_str()).unwrap_or("new");
            println!("{}", gate::format_table(&rows, old_name, new_name));
            let ok = gate::passed(&rows);
            if let Some(jp) = s.get_one::<String>("json") {
                std::fs::write(jp, serde_json::to_string_pretty(&json!({"pass": ok, "old": old_p.display().to_string(), "new": new_p.display().to_string(), "rows": rows})).unwrap() + "\n")?;
            }
            Ok(if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Some(("compare", s)) => {
            let [old_p, new_p] = ["old", "new"].map(|k| Path::new(s.get_one::<String>(k).unwrap()));
            let (old, new) = (gate::load_result(old_p)?, gate::load_result(new_p)?);
            let bad = repeat::check_comparable(&old, &new);
            if !bad.is_empty() {
                return Err(Error::Invalid(format!(
                    "these two results cannot be compared: {}",
                    bad.join("; ")
                )));
            }
            let rows = repeat::compare(&old["metrics"], &new["metrics"]);
            println!("{}", repeat::format_comparison(&rows, "old", "new"));
            let verdict = repeat::verdict(&rows);
            if let Some(jp) = s.get_one::<String>("json") {
                let v = json!({"pass": verdict == Some(true), "old": old_p.display().to_string(), "new": new_p.display().to_string(), "rows": rows});
                write_json(&v, Some(jp))?;
            }
            Ok(match verdict {
                Some(true) => ExitCode::SUCCESS,
                Some(false) => ExitCode::from(1),
                None => ExitCode::from(2),
            })
        }
        Some(("dr", s)) => {
            let v = cmd_dr(Path::new(s.get_one::<String>("path").unwrap()))?;
            write_json(&v, s.get_one::<String>("out"))?;
            Ok(ExitCode::SUCCESS)
        }
        _ => unreachable!(),
    }
}

fn main() -> ExitCode {
    let t0 = std::time::Instant::now();
    let m = cli().get_matches();
    let stats = m.get_flag("stats");
    let json = m
        .subcommand()
        .and_then(|(_, s)| {
            s.try_get_one::<bool>("progress-json")
                .ok()
                .flatten()
                .copied()
        })
        .unwrap_or(false);
    JSON_PROGRESS.store(json, Ordering::Relaxed);
    let code = match dispatch(&m) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("audioproof: {e}");
            ExitCode::from(1)
        }
    };
    if stats {
        let child = std::env::var("AUDIOPROOF_CHILD_PEAK_FILE")
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        eprintln!(
            "stats: wall {:.1} s, peak RSS {} MB (device child processes: {} MB)",
            t0.elapsed().as_secs_f64(),
            peak_mb().unwrap_or(0),
            child.trim()
        );
    }
    code
}

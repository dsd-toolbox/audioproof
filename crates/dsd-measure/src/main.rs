//! `dsd-measure` command line (built with `clap` 4.6, binary only via the `cli` feature).

use clap::{Arg, ArgAction, Command};
use dsd_measure::content;
use dsd_measure::control::{Control, Flag, NoControl};
use dsd_measure::device::{
    preset_command, CliDevice, CliDeviceA, CliDeviceC, Device, DeviceClass, ReferenceDevice,
    PEAK_LIMIT,
};
use dsd_measure::dsd::Kind;
use dsd_measure::error::{Error, Result};
use dsd_measure::{fileanalysis, gate, modcheck, nulltest, pcm, plots, repeat};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

/// Argument ids that name an input file or folder: must be non-empty and exist (a usage error otherwise).
const PATH_ARGS: &[&str] = &["path", "input", "suite", "track_a", "track_b", "old", "new"];
/// Other free-text arguments: must not be empty.
const TEXT_ARGS: &[&str] = &[
    "out",
    "output",
    "device",
    "converter",
    "command",
    "only",
    "rates",
    "diff-wav",
    "json",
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

/// 1 is a single run; an interval needs at least [`repeat::MIN_RUNS`].
fn repeat_count(s: &str) -> std::result::Result<usize, String> {
    match s.parse::<usize>() {
        Ok(n) if n == 1 || n >= repeat::MIN_RUNS => Ok(n),
        _ => Err(format!("use 1, or at least {}", repeat::MIN_RUNS)),
    }
}

fn repeat_arg() -> Arg {
    Arg::new("repeat")
        .long("repeat")
        .value_name("N")
        .value_parser(repeat_count)
        .help("Measure over N realisations of the test signals (8 or more) and report every table figure as x +- y dB")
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
        "file", "stimulus", "modulate", "measure", "quick", "run", "null", "modcheck", "dr",
    ] {
        c = c.mut_subcommand(name, |s| s.arg(progress_json_arg()));
    }
    with_checks(c)
}

fn cli_base() -> Command {
    Command::new("dsd-measure")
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
                .arg(Arg::new("target-rate").long("target-rate").value_parser(clap::value_parser!(u32)).default_value("11289600"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]).default_value("quick"))
                .arg(Arg::new("in-rate").long("in-rate").value_parser(clap::value_parser!(u32)).default_value("88200"))
                .arg(repeat_arg())
                .arg(Arg::new("only").long("only").help("Comma-separated test names"))
                .arg(Arg::new("rates").long("rates").help("Comma-separated extra DSD rates for the rate table"))
                .arg(Arg::new("plots").long("plots").help("Directory to write SVG plots into"))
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
                .arg(Arg::new("target-rate").long("target-rate").value_parser(clap::value_parser!(u32)).default_value("11289600"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]).default_value("quick"))
                .arg(Arg::new("in-rate").long("in-rate").value_parser(clap::value_parser!(u32)).default_value("88200"))
                .arg(repeat_arg())
                .arg(Arg::new("out").short('o').long("out").default_value("report")),
        )
        .subcommand(
            Command::new("run")
                .about("Run a TOML suite file and write results.json per device")
                .arg(Arg::new("suite").required(true))
                .arg(Arg::new("out").short('o').long("out"))
                .arg(Arg::new("profile").long("profile").value_parser(["tiny", "quick", "full", "gate"]))
                .arg(repeat_arg())
                .arg(Arg::new("only").long("only").help("Comma-separated test names")),
        )
        .subcommand(
            Command::new("null")
                .about("Compare two WAV/AIFF files with the aligned null test")
                .arg(Arg::new("track_a").required(true))
                .arg(Arg::new("track_b").required(true))
                .arg(Arg::new("trim-start").long("trim-start").value_parser(clap::value_parser!(f64)).default_value("0.5"))
                .arg(Arg::new("trim-end").long("trim-end").value_parser(clap::value_parser!(f64)).default_value("0.5"))
                .arg(Arg::new("start").long("start").value_parser(clap::value_parser!(f64)).default_value("0"))
                .arg(Arg::new("duration").long("duration").value_parser(clap::value_parser!(f64)))
                .arg(Arg::new("max-delay").long("max-delay").value_parser(clap::value_parser!(f64)).default_value("0.5"))
                .arg(Arg::new("polarity").long("polarity").value_parser(["auto", "keep"]).default_value("auto"))
                .arg(Arg::new("gain").long("gain").value_parser(["match", "none"]).default_value("match"))
                .arg(Arg::new("diff-wav").long("diff-wav"))
                .arg(Arg::new("diff-gain-db").long("diff-gain-db").value_parser(clap::value_parser!(f64)).default_value("0"))
                .arg(Arg::new("out").short('o').long("out")),
        )
        .subcommand(
            Command::new("modcheck")
                .about("Judge a PCM-to-DSD modulator at DSD512 and DSD1024 against fixed limits")
                .arg(Arg::new("command").long("command").conflicts_with("reference"))
                .arg(Arg::new("reference").long("reference").action(ArgAction::SetTrue))
                .arg(Arg::new("rates").long("rates").num_args(1..).default_values(["512", "1024"]))
                .arg(Arg::new("form").long("form").value_parser(["gate", "full"]).default_value("gate"))
                .arg(Arg::new("in-rate").long("in-rate").value_parser(clap::value_parser!(u32)).default_value("88200"))
                .arg(Arg::new("out").short('o').long("out").default_value("modcheck")),
        )
        .subcommand(
            Command::new("gate")
                .about("Release gate: fail when a new result is worse than an old one beyond repeatability")
                .arg(Arg::new("old").required(true))
                .arg(Arg::new("new").required(true))
                .arg(Arg::new("scale").long("scale").value_parser(clap::value_parser!(f64)).default_value("1"))
                .arg(Arg::new("json").long("json")),
        )
        .subcommand(
            Command::new("compare")
                .about("Compare two results measured with --repeat: a difference is marked only outside their intervals and above the floor")
                .arg(Arg::new("old").required(true))
                .arg(Arg::new("new").required(true))
                .arg(Arg::new("json").long("json").help("Write the rows as JSON to this file")),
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

#[allow(clippy::too_many_arguments)] // one argument per CLI option
fn build_device(
    spec: &str,
    klass: DeviceClass,
    rate: u32,
    out_rate: u32,
    target_rate: u32,
    gain_db: f64,
    extra_rates: Vec<u32>,
    cmd_override: Option<&str>,
) -> Result<Box<dyn Device>> {
    if spec == "reference" && cmd_override.is_none() {
        let dev = match klass {
            DeviceClass::A => ReferenceDevice::new_class_a(rate, out_rate),
            DeviceClass::B => ReferenceDevice::new(rate),
            DeviceClass::C => ReferenceDevice::new_class_c(rate, target_rate),
        };
        return Ok(Box::new(dev.with_rates(extra_rates)));
    }
    let command = cmd_override
        .or_else(|| preset_command(spec))
        .unwrap_or(spec)
        .to_string();
    Ok(match klass {
        DeviceClass::A => Box::new(CliDeviceA::new(spec, command, rate, gain_db)),
        DeviceClass::B => Box::new(CliDevice {
            name: spec.into(),
            command,
            dsd_rate: rate,
            gain_db,
        }),
        DeviceClass::C => Box::new(CliDeviceC::new(spec, command, rate, target_rate, gain_db)),
    })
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
fn check_folder_names(devices: &[toml::Value]) -> Result<()> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for name in devices
        .iter()
        .filter_map(|d| d.get("name").and_then(|v| v.as_str()))
    {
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
    only_override: Option<&String>,
    repeat_override: Option<usize>,
) -> Result<ExitCode> {
    let text = std::fs::read_to_string(suite_path)?;
    let doc: toml::Table = toml::from_str(&text)
        .map_err(|e| Error::Format(format!("{}: {e}", suite_path.display())))?;
    let suite = doc.get("suite").and_then(|v| v.as_table());
    let profile = prof_override
        .map(String::as_str)
        .or_else(|| {
            suite
                .and_then(|s| s.get("profile"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("quick");
    let out_dir = PathBuf::from(
        out_override
            .map(String::as_str)
            .or_else(|| suite.and_then(|s| s.get("out")).and_then(|v| v.as_str()))
            .unwrap_or("report"),
    );
    let in_rate = suite
        .and_then(|s| s.get("in_rate"))
        .and_then(|v| v.as_integer())
        .unwrap_or(88200) as u32;
    let runs = match (repeat_override, suite.and_then(|s| s.get("repeat"))) {
        (Some(n), _) => n,
        (None, None) => 1,
        (None, Some(v)) => v
            .as_integer()
            .and_then(|n| repeat_count(&n.to_string()).ok())
            .ok_or_else(|| {
                Error::Format(format!(
                    "suite key repeat: use 1, or at least {}",
                    repeat::MIN_RUNS
                ))
            })?,
    };
    let only: Option<Vec<String>> = only_override.map(|s| {
        s.split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    });
    let devices = doc
        .get("device")
        .and_then(|v| v.as_array())
        .ok_or_else(|| Error::Format("suite has no [[device]] tables".into()))?;
    check_folder_names(devices)?;
    std::fs::create_dir_all(&out_dir)?;
    let ctl = progress_flag();
    let mut had_error = false;
    for d in devices {
        let t = d
            .as_table()
            .ok_or_else(|| Error::Format("invalid [[device]] entry".into()))?;
        let name = t
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::Format("[[device]] missing name".into()))?;
        let adapter = t
            .get("adapter")
            .and_then(|v| v.as_str())
            .unwrap_or("reference");
        let cmd = t.get("command").and_then(|v| v.as_str());
        let klass = match t.get("class").and_then(|v| v.as_str()).unwrap_or("A") {
            "A" => DeviceClass::A,
            "B" => DeviceClass::B,
            "C" => DeviceClass::C,
            other => return Err(Error::Invalid(format!("unknown device class {other:?}"))),
        };
        let dsd_rate = t
            .get("dsd_rate")
            .and_then(|v| v.as_integer())
            .unwrap_or(2_822_400) as u32;
        let out_rate = t
            .get("out_rate")
            .and_then(|v| v.as_integer())
            .unwrap_or(352_800) as u32;
        let target_rate = t
            .get("target_rate")
            .and_then(|v| v.as_integer())
            .unwrap_or(11_289_600) as u32;
        let gain_db = t.get("gain_db").and_then(|v| v.as_float()).unwrap_or(0.0);
        let extra_rates: Vec<u32> = t
            .get("rates")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_integer().map(|n| n as u32))
                    .collect()
            })
            .unwrap_or_default();
        let dev = build_device(
            if adapter == "cli" { name } else { adapter },
            klass,
            dsd_rate,
            out_rate,
            target_rate,
            gain_db,
            extra_rates,
            cmd,
        )?;
        if !JSON_PROGRESS.load(Ordering::Relaxed) {
            eprintln!(
                "measuring {name} (class {}, profile {profile}) ...",
                klass.as_str()
            );
        }
        let res = repeat::measure_repeated(
            dev.as_ref(),
            profile,
            in_rate,
            only.as_deref(),
            runs,
            &ctl,
        )?;
        end_progress();
        if let Some(t) = repeat::table(&res["metrics"]) {
            println!("{name}\n{t}\n");
        }
        if res["errors"].as_array().is_some_and(|e| !e.is_empty()) {
            had_error = true;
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

fn dispatch(m: &clap::ArgMatches) -> Result<ExitCode> {
    match m.subcommand() {
        Some(("versions", _)) => {
            println!("dsd-measure {} (Rust)", env!("CARGO_PKG_VERSION"));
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
            if let Some(dir) = s.get_one::<String>("plots") {
                let written = plots::render_all(&v, Path::new(dir))?;
                eprintln!("wrote {} plot(s) to {dir}", written.len());
            }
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
                .unwrap_or_else(dsd_measure::levels::ref_dbfs);
            let fs = 352_800u32.min(rate);
            let n = (secs * fs as f64) as usize;
            let a = dsd_measure::levels::db_to_amp(level);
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
            let info = dsd_measure::encodefile::encode_to_file(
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
                dsd_measure::encodefile::encode_to_file(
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
                        dsd_measure::modulator::encode(
                            &c.iter().map(|v| v.clamp(-lim, lim)).collect::<Vec<_>>(),
                            fs,
                            rate,
                            None,
                            1.0,
                        )
                        .map(|r| r.0)
                    })
                    .collect::<Result<_>>()?;
                dsd_measure::dsd::write_file(Path::new(o), Kind::Dsf, &bits, rate)?;
            }
            if let (Ok(p), Some(mb)) = (std::env::var("DSDM_CHILD_PEAK_FILE"), peak_mb()) {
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
            let only: Option<Vec<String>> = s.get_one::<String>("only").map(|x| {
                x.split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            });
            let extra = match s.get_one::<String>("rates") {
                Some(r) => parse_u32_list(r)?,
                None => vec![],
            };
            let dev = build_device(spec, klass, rate, out_rate, target_rate, 0.0, extra, None)?;
            let ctl = progress_flag();
            let runs = s.get_one::<usize>("repeat").copied().unwrap_or(1);
            let v = repeat::measure_repeated(
                dev.as_ref(),
                profile,
                in_rate,
                only.as_deref(),
                runs,
                &ctl,
            )?;
            end_progress();
            // the result itself may go to stdout
            if let Some(t) = repeat::table(&v["metrics"]) {
                eprintln!("{t}");
            }
            write_json(&v, s.get_one::<String>("out"))?;
            if let Some(dir) = s.get_one::<String>("plots") {
                let written = plots::render_all(&v, Path::new(dir))?;
                eprintln!("wrote {} plot(s) to {dir}", written.len());
            }
            Ok(ExitCode::SUCCESS)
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
            let dev = build_device(conv, klass, rate, out_rate, target_rate, 0.0, vec![], cmd)?;
            let ctl = progress_flag();
            let runs = s.get_one::<usize>("repeat").copied().unwrap_or(1);
            let v = repeat::measure_repeated(dev.as_ref(), profile, in_rate, None, runs, &ctl)?;
            end_progress();
            if let Some(t) = repeat::table(&v["metrics"]) {
                println!("{t}\n");
            }
            std::fs::create_dir_all(&out_dir)?;
            let res_path = out_dir.join("results.json");
            std::fs::write(&res_path, serde_json::to_string_pretty(&v).unwrap() + "\n")?;
            let written = plots::render_all(&v, &out_dir.join("plots"))?;
            println!("wrote {} ({} plot(s))", res_path.display(), written.len());
            Ok(if v["errors"].as_array().is_some_and(|e| !e.is_empty()) {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Some(("run", s)) => cmd_run(
            Path::new(s.get_one::<String>("suite").unwrap()),
            s.get_one::<String>("out"),
            s.get_one::<String>("profile"),
            s.get_one::<String>("only"),
            s.get_one::<usize>("repeat").copied(),
        ),
        Some(("null", s)) => {
            let (ta, fa) =
                nulltest::ArrayTrack::from_wav(Path::new(s.get_one::<String>("track_a").unwrap()))?;
            let (tb, fb) =
                nulltest::ArrayTrack::from_wav(Path::new(s.get_one::<String>("track_b").unwrap()))?;
            let opts = nulltest::NullOptions {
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
            Ok(ExitCode::SUCCESS)
        }
        Some(("modcheck", s)) => {
            let self_check = s.get_flag("reference");
            let command = s.get_one::<String>("command").cloned();
            if !self_check && command.is_none() {
                return Err(Error::Invalid("pass --reference or --command".into()));
            }
            let rates: Vec<u32> = s
                .get_many::<String>("rates")
                .unwrap()
                .map(|r| modcheck::parse_rate(r))
                .collect::<Result<_>>()?;
            let opts = modcheck::ModcheckOptions {
                command,
                rates,
                form: s.get_one::<String>("form").unwrap().clone(),
                in_rate: *s.get_one::<u32>("in-rate").unwrap(),
                out_dir: Some(PathBuf::from(s.get_one::<String>("out").unwrap())),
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
            let mo = gate::load_metrics(old_p)?;
            let mn = gate::load_metrics(new_p)?;
            let bad = gate::check_same_conditions(&mo, &mn);
            if !bad.is_empty() {
                return Err(Error::Invalid(format!(
                    "these two results cannot be compared: {}",
                    bad.join("; ")
                )));
            }
            let rows = gate::compare(&mo, &mn, scale);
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
            let old_p = Path::new(s.get_one::<String>("old").unwrap());
            let new_p = Path::new(s.get_one::<String>("new").unwrap());
            let (mo, mn) = (gate::load_metrics(old_p)?, gate::load_metrics(new_p)?);
            let bad = repeat::check_comparable(&mo, &mn);
            if !bad.is_empty() {
                return Err(Error::Invalid(format!(
                    "these two results cannot be compared: {}",
                    bad.join("; ")
                )));
            }
            let rows = repeat::compare(&mo, &mn);
            println!("{}", repeat::format_comparison(&rows, "old", "new"));
            if let Some(jp) = s.get_one::<String>("json") {
                let v = json!({"old": old_p.display().to_string(), "new": new_p.display().to_string(), "rows": rows});
                write_json(&v, Some(jp))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Some(("dr", s)) => {
            let v = cmd_dr(Path::new(s.get_one::<String>("path").unwrap()))?;
            write_json(&v, s.get_one::<String>("out"))?;
            if let Some(dir) = s.get_one::<String>("plots") {
                let written = plots::render_all(&v, Path::new(dir))?;
                eprintln!("wrote {} plot(s) to {dir}", written.len());
            }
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
            eprintln!("dsd-measure: {e}");
            ExitCode::from(1)
        }
    };
    if stats {
        let child = std::env::var("DSDM_CHILD_PEAK_FILE")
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

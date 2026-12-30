//! The null test on a DSD file: each decoder turns the same file into PCM, and every one is compared with the first.
//! Also the signals command: the files a run feeds a converter, for a device that is run by hand.

use crate::control::Control;
use crate::decode::to_rate;
use crate::device::{self, Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use crate::dsd::{sha256_path_with, DsdFile, Kind};
use crate::error::{Error, Result};
use crate::measure::measure_device_jobs;
use crate::nulltest::{apply_format_limit, compare, ArrayTrack, NullOptions};
use crate::outformat::AudioFormat;
use crate::wav::{write_wav, Subtype};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The version of the built-in reference decoder and modulator: results of different versions are not comparable to the
/// last decimal. 3 since the modulator's coefficients are stored in the program.
pub const REFERENCE_CHAIN: u32 = 3;

/// Programs and reference chain behind a result.
pub fn versions() -> Value {
    json!({"audioproof": env!("CARGO_PKG_VERSION"), "engine": "rust", "reference_chain": REFERENCE_CHAIN})
}

/// One decoder of a null test.
#[derive(Clone, Debug, PartialEq)]
pub enum Decoder {
    /// The built-in decoder at an output rate that divides the DSD rate.
    Reference {
        name: String,
        out_rate: u32,
        gain_db: f64,
    },
    /// A command with `{input}` and `{output}`, run once on the whole file, without a shell.
    Command {
        name: String,
        command: String,
        input: Kind,
        /// Give the command PCM at this rate, decoded from the source by the reference decoder, instead of the DSD file.
        pcm_in: Option<u32>,
        /// The command writes DSD, which the reference decoder turns into PCM at 352.8 kHz.
        dsd_out: bool,
        gain_db: f64,
    },
}

impl Decoder {
    pub fn name(&self) -> &str {
        match self {
            Decoder::Reference { name, .. } | Decoder::Command { name, .. } => name,
        }
    }

    /// `reference`, `reference@RATE`, a known tool (`ffmpeg`, or `dsd2pcm:--filter fast` with arguments), or
    /// `NAME=COMMAND`. In front of the command, `dff:` gives it a DSDIFF file, `pcm44100:` (any rate) gives it a WAV file
    /// decoded from the source, and `dsd:` says that it writes DSD.
    pub fn parse(text: &str) -> Result<Self> {
        let t = text.trim();
        if t == "reference" || t.starts_with("reference@") {
            let out_rate = match t.strip_prefix("reference@") {
                Some(r) => r.parse().ok().filter(|r| *r > 0).ok_or_else(|| {
                    Error::Invalid(format!("{t:?}: reference@RATE needs a rate in Hz"))
                })?,
                None => 352_800,
            };
            return Ok(Self::reference(None, out_rate, 0.0));
        }
        if let (Some((name, cmd)), true) = (t.split_once('='), t.contains("{input}")) {
            let (mut kind, mut pcm, mut dsd) = (Kind::Dsf, None, false);
            let mut cmd = cmd.trim();
            while let Some((p, rest)) = cmd.split_once(':') {
                if p == "dff" {
                    kind = Kind::Dff;
                } else if p == "dsd" {
                    dsd = true;
                } else if let Some(r) = p.strip_prefix("pcm").and_then(|r| r.parse().ok()) {
                    if r == 0 {
                        return Err(Error::Invalid(format!("{p}: needs a rate in Hz")));
                    }
                    pcm = Some(r);
                } else {
                    break;
                }
                cmd = rest.trim_start();
            }
            let mut d = Self::command(name.trim(), cmd, kind, 0.0)?;
            if let Decoder::Command {
                pcm_in, dsd_out, ..
            } = &mut d
            {
                (*pcm_in, *dsd_out) = (pcm, dsd);
            }
            return Ok(d);
        }
        let (tool, args) = t.split_once(':').unwrap_or((t, ""));
        if let Some(preset) = device::preset_command(tool) {
            let args = args.trim();
            let name = format!("{tool} {args}");
            let cmd = format!("{preset} {args}");
            return Self::command(name.trim(), cmd.trim(), Kind::Dsf, 0.0);
        }
        Err(Error::Invalid(format!(
            "unknown decoder {text:?}: use reference, reference@RATE, ffmpeg, dsd2pcm, sox-dsd, NAME=COMMAND with {{input}} \
             and {{output}}, or the name of a [[device]] in --suite"
        )))
    }

    pub fn reference(name: Option<&str>, out_rate: u32, gain_db: f64) -> Self {
        let name = name.map_or_else(
            || format!("reference {} kHz", out_rate as f64 / 1000.0),
            str::to_string,
        );
        Decoder::Reference {
            name,
            out_rate,
            gain_db,
        }
    }

    pub fn command(name: &str, command: &str, input: Kind, gain_db: f64) -> Result<Self> {
        for need in ["{input}", "{output}"] {
            if !command.contains(need) {
                return Err(Error::Invalid(format!(
                    "{name}: the command has no {need}: {command:?}"
                )));
            }
        }
        device::split_command(command)?;
        Ok(Decoder::Command {
            name: name.into(),
            command: command.into(),
            input,
            pcm_in: None,
            dsd_out: false,
            gain_db,
        })
    }

    fn gain_db(&self) -> f64 {
        match self {
            Decoder::Reference { gain_db, .. } | Decoder::Command { gain_db, .. } => *gain_db,
        }
    }

    fn describe(&self) -> Value {
        match self {
            Decoder::Reference {
                name,
                out_rate,
                gain_db,
            } => {
                json!({"name": name, "adapter": "reference", "out_rate": out_rate, "gain_db": gain_db})
            }
            Decoder::Command {
                name,
                command,
                input,
                pcm_in,
                dsd_out,
                gain_db,
            } => {
                json!({"name": name, "adapter": "cli", "command": command, "gain_db": gain_db, "pcm_in": pcm_in, "dsd_out": dsd_out,
                "input_ext": if *input == Kind::Dff { "dff" } else { "dsf" }})
            }
        }
    }

    fn decode(
        &self,
        source: &Path,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(ArrayTrack, Option<AudioFormat>, Value)> {
        let (data, rate, fmt, info) = match self {
            Decoder::Reference { out_rate, .. } => {
                let dsd = DsdOut::borrow(DsdFile::open(source)?);
                let data = (0..dsd.channels())
                    .map(|c| dsd.decode(c, *out_rate, 20000.0, ctl))
                    .collect::<Result<Vec<_>>>()?;
                (data, *out_rate, None, json!({}))
            }
            Decoder::Command {
                name,
                command,
                input,
                pcm_in,
                dsd_out,
                ..
            } => {
                let f = DsdFile::open(source)?;
                let converted = f.kind != *input || pcm_in.is_some();
                let i = if let Some(fs) = pcm_in {
                    let i = work.path("in.wav");
                    let dsd = DsdOut::borrow(f);
                    let mut data = vec![];
                    for c in 0..dsd.channels() {
                        data.push(if dsd.rate % fs == 0 {
                            dsd.decode(c, *fs, 20000.0, ctl)?
                        } else {
                            let y = dsd.decode(c, 88_200, 20000.0, ctl)?;
                            to_rate(&y, 88_200, *fs, 20000.0)?
                        });
                    }
                    write_wav(&i, &data, *fs, Subtype::Pcm32)?;
                    i
                } else if converted {
                    let i = work.path(if *input == Kind::Dff {
                        "in.dff"
                    } else {
                        "in.dsf"
                    });
                    DsdOut::borrow(f).write_to(&i, *input, ctl)?;
                    i
                } else {
                    source.to_path_buf()
                };
                let o = work.path(if *dsd_out { "out.dsf" } else { "out.wav" });
                device::run_template(command, &i, &o, None, work, ctl).map_err(|e| match e {
                    Error::Cancelled => e,
                    e => Error::Format(format!("{name}: {e}")),
                })?;
                if !o.is_file() {
                    return Err(Error::Format(format!(
                        "{name}: the command ran but wrote no file at {{output}}"
                    )));
                }
                let sha = sha256_path_with(&o, ctl)?;
                if converted {
                    std::fs::remove_file(&i)?;
                }
                if *dsd_out {
                    let dsd = DsdOut::from_one(DsdFile::open(&o)?);
                    let data = (0..dsd.channels())
                        .map(|c| dsd.decode(c, 352_800, 20000.0, ctl))
                        .collect::<Result<Vec<_>>>()?;
                    let info = json!({"output_sha256": sha, "output_dsd_rate": dsd.rate});
                    return Ok((self.scaled(data, 352_800), None, info));
                }
                let (t, fmt) = ArrayTrack::from_wav(&o)?;
                std::fs::remove_file(&o)?;
                let info = json!({"output_sha256": sha, "output_format": {"container": &fmt.container, "kind": &fmt.kind,
                    "bits": fmt.bits, "rate": fmt.rate, "channels": fmt.channels}});
                (t.data, t.rate, Some(fmt), info)
            }
        };
        Ok((self.scaled(data, rate), fmt, info))
    }

    fn scaled(&self, mut data: Vec<Vec<f64>>, rate: u32) -> ArrayTrack {
        let g = 10f64.powf(self.gain_db() / 20.0);
        if g != 1.0 {
            data.iter_mut().flatten().for_each(|v| *v *= g);
        }
        ArrayTrack { data, rate }
    }
}

/// Decode `source` with every decoder and compare each with the first. The answer has `devices`, and `pairs` with `a`,
/// `b`, `result` and `verdict`. Every decoder's output is held in memory.
pub fn null_file(
    source: &Path,
    decoders: &[Decoder],
    opts: &NullOptions,
    ctl: &dyn Control,
) -> Result<Value> {
    if decoders.len() < 2 {
        return Err(Error::Invalid(
            "the null test needs at least two decoders".into(),
        ));
    }
    let src = DsdFile::open(source)?;
    let info = json!({"file": source.file_name().map(|n| n.to_string_lossy().into_owned()), "sha256": sha256_path_with(source, ctl)?,
        "rate": src.rate, "channels": src.channels, "seconds": src.samples as f64 / src.rate as f64});
    let mut work = Work::new(None)?;
    let (first, afmt, ainfo) = decoders[0].decode(source, &mut work, ctl)?;
    let entry = |d: &Decoder, t: &ArrayTrack, i: Value| json!({"describe": d.describe(), "info": i, "rate": t.rate, "channels": t.channels(), "samples": t.length()});
    let mut devices = vec![entry(&decoders[0], &first, ainfo)];
    let mut pairs = vec![];
    for (k, d) in decoders.iter().enumerate().skip(1) {
        ctl.progress(k as f64 / decoders.len() as f64, d.name());
        let (t, fmt, i) = d.decode(source, &mut work, ctl)?;
        devices.push(entry(d, &t, i));
        let mut result = compare(&first, &t, opts, None)?;
        let mut verdict = result["verdict"].take();
        result.as_object_mut().unwrap().remove("verdict");
        if verdict["tier"] != "untrustworthy" {
            let ch = result["channels"]
                .as_array()
                .and_then(|c| c.iter().find(|c| c["channel"] == verdict["channel"]))
                .cloned()
                .unwrap_or(Value::Null);
            let fitted = ch["gain_db"].as_f64().unwrap_or(0.0);
            let mut formats = vec![];
            if let Some(f) = &afmt {
                formats.push((decoders[0].name(), f, decoders[0].gain_db()));
            }
            if let Some(f) = &fmt {
                formats.push((d.name(), f, d.gain_db() + fitted));
            }
            verdict = apply_format_limit(verdict, &ch, &formats);
        }
        pairs.push(
            json!({"a": decoders[0].name(), "b": d.name(), "result": result, "verdict": verdict}),
        );
    }
    let bad = pairs
        .iter()
        .any(|p| p["verdict"]["tier"] == "untrustworthy");
    Ok(
        json!({"source": info, "versions": versions(), "devices": devices, "pairs": pairs, "untrustworthy": bad}),
    )
}

/// The reference device that also writes what it is fed: `<signal>.dsf` for class A and C, `<signal>.wav` for class B. It takes the
/// signals of the stress test as well: what it makes of them does not matter here.
struct Recorder {
    inner: ReferenceDevice,
    dir: PathBuf,
    files: Mutex<Vec<Value>>,
}

impl Recorder {
    fn keep(
        &self,
        tag: &str,
        ext: &str,
        write: impl Fn(&Path) -> Result<()>,
        ctl: &dyn Control,
    ) -> Result<()> {
        let mut files = self.files.lock().unwrap();
        let n = files.iter().filter(|f| f["signal"] == tag).count();
        let name = if n == 0 {
            format!("{tag}.{ext}")
        } else {
            format!("{tag}_{}.{ext}", n + 1)
        };
        let path = self.dir.join(&name);
        write(&path)?;
        let sha = sha256_path_with(&path, ctl)?;
        if files
            .iter()
            .any(|f| f["signal"] == tag && f["sha256"] == sha)
        {
            std::fs::remove_file(&path)?; // the same signal again: a second analysis of one run
            return Ok(());
        }
        files.push(json!({"signal": tag, "file": name, "sha256": sha}));
        Ok(())
    }
}

impl Device for Recorder {
    fn name(&self) -> &str {
        "signals"
    }
    fn dsd_rate(&self) -> u32 {
        self.inner.dsd_rate()
    }
    fn klass(&self) -> DeviceClass {
        self.inner.klass()
    }
    fn target_rate(&self) -> Option<u32> {
        self.inner.target_rate()
    }
    fn output_format(&self) -> Option<AudioFormat> {
        self.inner.output_format()
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.keep(tag, "wav", |p| write_wav(p, x, fs, Subtype::Pcm32), ctl)?;
        self.inner.pcm_to_dsd(x, fs, tag, work, ctl)
    }
    fn pcm_to_dsd_float(
        &self,
        _dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.keep(tag, "wav", |p| write_wav(p, x, fs, Subtype::Float32), ctl)?;
        self.inner.pcm_to_dsd(x, fs, tag, work, ctl)
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        self.keep(tag, "dsf", |p| dsd.write_to(p, Kind::Dsf, ctl), ctl)?;
        self.inner.dsd_to_pcm(dsd, tag, work, ctl)
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.keep(tag, "dsf", |p| dsd.write_to(p, Kind::Dsf, ctl), ctl)?;
        self.inner.dsd_to_dsd(dsd, tag, work, ctl)
    }
}

/// Write the signals a run of `profile` feeds a converter of this class into `dir`, with a list in `signals.json`.
pub fn write_signals(
    dir: &Path,
    klass: DeviceClass,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    ctl: &dyn Control,
) -> Result<Value> {
    write_signals_jobs(dir, klass, profile, in_rate, only, 1, ctl)
}

/// [`write_signals`] with `jobs` tests at a time. The files are the same for every number of jobs.
pub fn write_signals_jobs(
    dir: &Path,
    klass: DeviceClass,
    profile: &str,
    in_rate: u32,
    only: Option<&[String]>,
    jobs: usize,
    ctl: &dyn Control,
) -> Result<Value> {
    std::fs::create_dir_all(dir)?;
    let inner = match klass {
        DeviceClass::A => ReferenceDevice::new_class_a(2_822_400, 44_100),
        DeviceClass::B => ReferenceDevice::new(2_822_400),
        DeviceClass::C => ReferenceDevice::new_class_c(2_822_400, 11_289_600),
    };
    let rec = Recorder {
        inner,
        dir: dir.into(),
        files: Mutex::new(vec![]),
    };
    let r = measure_device_jobs(&rec, profile, in_rate, only, jobs, ctl)?;
    if let Some(e) = r["errors"].as_array().and_then(|e| e.first()) {
        return Err(Error::Format(format!(
            "the test {e} failed: {}",
            r["not_run"]
        )));
    }
    let files = rec.files.into_inner().unwrap();
    let out = json!({"class": klass.as_str(), "profile": profile, "in_rate": in_rate, "versions": versions(), "files": files});
    std::fs::write(
        dir.join("signals.json"),
        serde_json::to_string_pretty(&out).unwrap() + "\n",
    )?;
    Ok(out)
}

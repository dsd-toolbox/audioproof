//! A converter with what it needs around it: the PCM format it reads, and a container without network it runs in.
//!
//! [`Converter`] is a [`Device`] like the ones in [`crate::device`], which it uses, and can also say how long its program takes and
//! how much memory ([`Converter::speed`]).

use crate::control::Control;
use crate::decode::StopBand;
use crate::device::{
    fill_template, run_template, run_words, CliDevice, CliDeviceA, CliDeviceC, Device, DeviceClass,
    DsdOut, ReferenceDevice, Work,
};
use crate::error::{Error, Result};
use crate::floor::median;
use crate::levels::ref_dbfs;
use crate::measure::{cfreq, DITHER_LSB};
use crate::memory::peak_kib;
use crate::modulator::Modulator;
use crate::outformat::AudioFormat;
use crate::rng::Pcg64;
use crate::signals as sg;
use crate::wav::Subtype;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

/// The program that runs the containers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Podman,
    Docker,
}

impl Engine {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "podman" => Ok(Engine::Podman),
            "docker" => Ok(Engine::Docker),
            _ => Err(Error::Invalid(format!(
                "unknown container engine {s:?}: use podman or docker"
            ))),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Podman => "podman",
            Engine::Docker => "docker",
        }
    }
    /// What the engine prints for `args`, or why it did not end well.
    fn ask(self, args: &[&str]) -> std::result::Result<String, String> {
        let name = self.name();
        let o = Command::new(name)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("{name} does not start: {e}"))?;
        if !o.status.success() {
            let e = String::from_utf8_lossy(&o.stderr);
            return Err(e.trim().chars().take(400).collect());
        }
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    }
}

/// A container image a converter is started in. It gets no network, no rights, a file system it can only read, and one folder with
/// nothing but its input, where it writes its output.
#[derive(Clone, Debug)]
pub struct Container {
    engine: Engine,
    image: String,
    id: String,
}

/// The folder of the files, as the converter sees it.
const INSIDE: &str = "/work";

impl Container {
    /// The image has to be on this machine: nothing is fetched.
    pub fn new(engine: Engine, image: &str) -> Result<Self> {
        if image.is_empty() || image.starts_with('-') || image.contains(char::is_whitespace) {
            return Err(Error::Invalid(format!(
                "{image:?} is no name of a container image"
            )));
        }
        let id = engine
            .ask(&["image", "inspect", "--format", "{{.Id}}", image])
            .map_err(|e| {
                Error::Invalid(format!(
                    "the container image {image:?} cannot be used; it has to be on this machine, pull or build it first: {e}"
                ))
            })?;
        Ok(Container {
            engine,
            image: image.into(),
            id,
        })
    }
    pub fn image(&self) -> &str {
        &self.image
    }
    /// The hash the engine knows the image by.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The arguments of the engine, for the command `words` with the files in `dir`.
    fn arguments(&self, name: &str, dir: &Path, words: &[String]) -> Result<Vec<String>> {
        let (prog, args) = words
            .split_first()
            .ok_or_else(|| Error::Invalid("empty device command".into()))?;
        let user = match self.engine {
            Engine::Podman => "0:0".into(), // without root rights this is the user who started it
            Engine::Docker => owner(dir)?,
        };
        let folder = format!("{}:{INSIDE}:Z", dir.display());
        let mut all: Vec<String> = [
            self.engine.name(),
            "run",
            "--rm",
            "--name",
            name,
            "--pull",
            "never",
            "--network",
            "none",
            "--read-only",
            "--tmpfs",
            "/tmp",
            "--cap-drop",
            "all",
            "--security-opt",
            "no-new-privileges",
            "--log-driver",
            "none",
            "--user",
            &user,
            "--volume",
            &folder,
            "--workdir",
            INSIDE,
            "--entrypoint",
            prog,
            // what was asked for its id, and not what a tag points to by now
            &self.id,
        ]
        .map(String::from)
        .into();
        all.extend_from_slice(args);
        Ok(all)
    }

    /// Convert one file. `watch` gets the process number of the converter on this machine, where the engine tells it.
    #[allow(clippy::too_many_arguments)] // those of a start, and how it is watched
    fn run(
        &self,
        command: &str,
        i: &Path,
        o: &Path,
        rate: Option<u32>,
        work: &mut Work,
        ctl: &dyn Control,
        watch: Option<&mut dyn FnMut(u32)>,
    ) -> Result<Duration> {
        let place = work.enter(i, rate, ctl)?;
        let dir = work.path("container");
        std::fs::create_dir(&dir)?;
        let inside = |what: &str, p: &Path| {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("bin");
            format!("{what}.{ext}")
        };
        let (from, to) = (inside("input", i), inside("output", o));
        std::fs::rename(i, dir.join(&from))?;
        let words = fill_template(
            command,
            &format!("{INSIDE}/{from}"),
            &format!("{INSIDE}/{to}"),
            rate,
        )?;
        // the work folder has a random name, so no other run uses this one
        let name: Vec<&str> = [dir.parent(), Some(&dir)]
            .into_iter()
            .flatten()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        let name = name.join("-");
        let words = self.arguments(&name, &dir, &words)?;
        let took = match watch {
            None => {
                // each question takes the engine a moment, and one that runs containers elsewhere never has the answer
                let (mut pid, mut questions) = (None, 10);
                run_words(&words, work, ctl, SLOW, &mut |_| {
                    let Some(place) = &place else { return };
                    if pid.is_none() && questions > 0 {
                        questions -= 1;
                        pid = self.process(&name);
                    }
                    place.saw(pid.and_then(peak_kib));
                })
            }
            Some(watch) => {
                let mut pid = None;
                run_words(&words, work, ctl, FAST, &mut |_| {
                    pid = pid.or_else(|| self.process(&name));
                    if let Some(p) = pid {
                        watch(p);
                    }
                })
            }
        };
        if took.is_err() {
            // only the engine's client was stopped, and the container may still run
            let _ = self.engine.ask(&["rm", "--force", &name]);
        }
        let took = took?;
        let made = dir.join(&to);
        // no link: it would be followed on this side, to any file of this user
        let plain = std::fs::symlink_metadata(&made).is_ok_and(|m| m.is_file());
        if !plain {
            return Err(Error::Format(
                "the device command ended well and wrote no output file".into(),
            ));
        }
        std::fs::rename(&made, o)?;
        let _ = std::fs::remove_dir_all(&dir);
        Ok(took)
    }

    /// The process number of a running container on this machine. The engine may run them on another one, or in a virtual machine:
    /// a number counts only when that process here belongs to the container.
    fn process(&self, name: &str) -> Option<u32> {
        let format = "{{.State.Pid}} {{.Id}}";
        let said = self
            .engine
            .ask(&["container", "inspect", "--format", format, name])
            .ok()?;
        let (pid, id) = said.split_once(' ')?;
        let pid: u32 = pid.parse().ok().filter(|p| *p > 0)?;
        let group = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
        (!id.is_empty() && group.contains(id)).then_some(pid)
    }
}

/// User and group of a folder, as `docker run --user` takes them.
#[cfg(unix)]
fn owner(dir: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(dir)?;
    Ok(format!("{}:{}", m.uid(), m.gid()))
}

#[cfg(not(unix))]
fn owner(_: &Path) -> Result<String> {
    Ok("0:0".into())
}

/// Time between two looks at a converter: in a measurement, and when its time and memory are read.
const SLOW: Duration = Duration::from_millis(20);
const FAST: Duration = Duration::from_millis(2);

/// What converts.
pub enum Program {
    BuiltIn(ReferenceDevice),
    A(CliDeviceA),
    B(CliDevice),
    C(CliDeviceC),
}

/// A converter, the PCM format it reads (class B), and its container.
pub struct Converter {
    program: Program,
    format: Subtype,
    container: Option<Container>,
    stop_band: StopBand,
    modulator: Modulator,
}

/// Seconds of sound of one timing run, and how many of them are made.
pub const SPEED_SECONDS: f64 = 20.0;
pub const SPEED_RUNS: usize = 3;

impl Converter {
    /// A converter that reads 32-bit integer PCM (class B) and runs without a container.
    pub fn new(program: Program) -> Self {
        Converter {
            program,
            format: Subtype::Pcm32,
            container: None,
            stop_band: StopBand::Db160,
            modulator: Modulator::Usual,
        }
    }
    /// Give a class B converter PCM in this format. 16 and 24 bits are dithered (TPDF), as they have to be.
    pub fn with_format(mut self, format: Subtype) -> Self {
        self.format = format;
        self
    }
    /// Read the DSD of a class B or C converter with this stop band of the reference decoder.
    pub fn with_stop_band(mut self, stop_band: StopBand) -> Self {
        self.stop_band = stop_band;
        self
    }
    /// Feed a class A converter DSD from this reference modulator.
    pub fn with_modulator(mut self, modulator: Modulator) -> Self {
        self.modulator = modulator;
        self
    }
    /// Start the command in a container. The built-in converters have none.
    pub fn in_container(mut self, container: Option<Container>) -> Self {
        self.container = container;
        self
    }
    pub fn format(&self) -> Subtype {
        self.format
    }
    pub fn container(&self) -> Option<&Container> {
        self.container.as_ref()
    }
    pub fn is_built_in(&self) -> bool {
        matches!(self.program, Program::BuiltIn(_))
    }
    /// Does a class A converter get DSDIFF instead of DSF?
    pub fn reads_dff(&self) -> bool {
        matches!(&self.program, Program::A(d) if d.input_kind == crate::dsd::Kind::Dff)
    }

    fn device(&self) -> &dyn Device {
        match &self.program {
            Program::BuiltIn(d) => d,
            Program::A(d) => d,
            Program::B(d) => d,
            Program::C(d) => d,
        }
    }
    fn command(&self) -> Option<&str> {
        match &self.program {
            Program::BuiltIn(_) => None,
            Program::A(d) => Some(&d.command),
            Program::B(d) => Some(&d.command),
            Program::C(d) => Some(&d.command),
        }
    }

    fn start(
        &self,
        i: &Path,
        o: &Path,
        rate: Option<u32>,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<()> {
        let command = self.command().unwrap_or_default();
        match &self.container {
            None => run_template(command, i, o, rate, work, ctl),
            Some(c) => c.run(command, i, o, rate, work, ctl, None).map(|_| ()),
        }
    }

    /// How long the program takes for [`SPEED_SECONDS`] of a tone, and how much memory: `seconds` (the median of [`SPEED_RUNS`]),
    /// `times_real_time`, `peak_memory_mib` (null where the system does not tell it). A container is started within that time.
    /// `None` for a built-in converter, which is no program of its own.
    pub fn speed(&self, channels: u32, in_rate: u32, ctl: &dyn Control) -> Result<Option<Value>> {
        let Some(command) = self.command() else {
            return Ok(None);
        };
        let seen: Mutex<(Vec<f64>, Option<u64>)> = Mutex::default();
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            let mut most = None;
            let mut watch = |pid| most = most.max(peak_kib(pid));
            let took = match &self.container {
                None => {
                    let (from, to) = (i.to_string_lossy(), o.to_string_lossy());
                    let words = fill_template(command, &from, &to, rate)?;
                    run_words(&words, work, ctl, FAST, &mut watch)?
                }
                Some(c) => c.run(command, i, o, rate, work, ctl, Some(&mut watch))?,
            };
            let mut seen = seen.lock().unwrap();
            seen.0.push(took.as_secs_f64());
            seen.1 = seen.1.max(most);
            Ok(())
        };
        let mut work = Work::new(None)?;
        let tones = |fs: u32| -> Vec<Vec<f64>> {
            let n = (SPEED_SECONDS * fs as f64) as usize;
            let tone = |hz: f64| sg::sine(cfreq(hz), ref_dbfs(), fs as f64, n, 0.0);
            let both = [1000.0, 1237.0].map(tone);
            both.into_iter().take(channels as usize).collect()
        };
        let dsd = match self.klass().is_dsd_in() {
            true => {
                let modulator = ReferenceDevice::new(self.dsd_rate());
                Some(modulator.pcm_to_dsd(&tones(88_200), 88_200, "speed", &mut work, ctl)?)
            }
            false => None,
        };
        let x = match dsd {
            Some(_) => vec![],
            None => quantised(&tones(in_rate), self.format).into_owned(),
        };
        for _ in 0..SPEED_RUNS {
            match (&self.program, &dsd) {
                (Program::A(d), Some(s)) => {
                    d.convert(&start, s, "speed", &mut work, ctl)?;
                }
                (Program::C(d), Some(s)) => {
                    d.convert(&start, s, "speed", &mut work, ctl)?;
                }
                (Program::B(d), _) => {
                    let (f, r) = (self.format, d.dsd_rate);
                    d.convert(&start, f, r, &x, in_rate, "speed", &mut work, ctl)?;
                }
                _ => return Ok(None),
            }
        }
        let (mut times, most) = seen.into_inner().unwrap();
        let seconds = median(&mut times);
        Ok(Some(json!({
            "seconds": seconds,
            "times_real_time": SPEED_SECONDS / seconds.max(1e-6),
            "peak_memory_mib": most.map(|k| k as f64 / 1024.0),
        })))
    }
}

/// The seed of the dither for these samples. Another realisation of a signal gets another dither, and the same samples, for the
/// converter and its floor or in two channels, get the same one. Every bit counts, so a machine that calculates the last bit of a
/// sine differently has another dither.
fn dither_seed(y: &[f64]) -> u64 {
    let mut h = Sha256::new();
    for v in y {
        h.update(v.to_le_bytes());
    }
    let h = h.finalize();
    h.iter().take(8).fold(0, |s, b| (s << 8) | u64::from(*b))
}

/// `x` as a file of the format holds it. 16 and 24 bits get TPDF dither first ([`dither_seed`]).
fn quantised(x: &[Vec<f64>], format: Subtype) -> Cow<'_, [Vec<f64>]> {
    let step = match format {
        Subtype::Pcm16 => 1.0 / 32_768.0,
        Subtype::Pcm24 => 1.0 / 8_388_608.0,
        Subtype::Float32 => {
            let single = |c: &Vec<f64>| c.iter().map(|v| *v as f32 as f64).collect();
            return Cow::Owned(x.iter().map(single).collect());
        }
        Subtype::Pcm32 | Subtype::Float64 => return Cow::Borrowed(x),
    };
    let round = |y: &Vec<f64>| {
        let dither = crate::measure::tpdf(y.len(), &mut Pcg64::seed(dither_seed(y)));
        let steps = y
            .iter()
            .zip(dither)
            .map(|(v, d)| (v / step + d / DITHER_LSB).round_ties_even() * step);
        steps.map(|v| v.clamp(-1.0, 1.0 - step)).collect()
    };
    Cow::Owned(x.iter().map(round).collect())
}

/// One channel as a converter reads it from a file of the format: [`quantised`], and rounded as [`crate::wav::write_wav`] does.
pub(crate) fn in_file(x: &[f64], format: Subtype) -> Vec<f64> {
    let y = quantised(&[x.to_vec()], format).into_owned().remove(0);
    if format != Subtype::Pcm32 {
        return y;
    }
    let scale = 2f64.powi(31);
    y.iter()
        .map(|v| (v * scale).round_ties_even().clamp(-scale, scale - 1.0) / scale)
        .collect()
}

impl Device for Converter {
    fn name(&self) -> &str {
        self.device().name()
    }
    fn dsd_rate(&self) -> u32 {
        self.device().dsd_rate()
    }
    fn klass(&self) -> DeviceClass {
        self.device().klass()
    }
    fn gain_db(&self) -> f64 {
        self.device().gain_db()
    }
    fn target_rate(&self) -> Option<u32> {
        self.device().target_rate()
    }
    fn extra_rates(&self) -> &[u32] {
        self.device().extra_rates()
    }
    fn output_format(&self) -> Option<AudioFormat> {
        self.device().output_format()
    }
    fn source_dsd_rate(&self) -> Option<u32> {
        self.device().source_dsd_rate()
    }
    fn stop_band(&self) -> StopBand {
        self.stop_band
    }
    fn modulator(&self) -> Modulator {
        self.modulator
    }
    fn takes_full_scale(&self) -> bool {
        self.device().takes_full_scale()
    }
    fn pcm_to_dsd(
        &self,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.pcm_to_dsd_at(self.dsd_rate(), x, fs, tag, work, ctl)
    }
    fn pcm_to_dsd_at(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let x = quantised(x, self.format);
        let Program::B(d) = &self.program else {
            return self
                .device()
                .pcm_to_dsd_at(dsd_rate, &x, fs, tag, work, ctl)
                .map(|o| o.with_stop_band(self.stop_band));
        };
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            self.start(i, o, rate, work, ctl)
        };
        d.convert(&start, self.format, dsd_rate, &x, fs, tag, work, ctl)
            .map(|o| o.with_stop_band(self.stop_band))
    }
    fn pcm_to_dsd_float(
        &self,
        dsd_rate: u32,
        x: &[Vec<f64>],
        fs: u32,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let Program::B(d) = &self.program else {
            return self
                .device()
                .pcm_to_dsd_float(dsd_rate, x, fs, tag, work, ctl)
                .map(|o| o.with_stop_band(self.stop_band));
        };
        let format = match self.format {
            Subtype::Pcm16 | Subtype::Pcm24 => {
                let name = self.format.name();
                return Err(Error::Invalid(format!("its input_format is {name}")));
            }
            Subtype::Float64 => Subtype::Float64,
            // 32-bit integers are what a converter gets when nothing is said, so it may read floating point too
            Subtype::Pcm32 | Subtype::Float32 => Subtype::Float32,
        };
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            self.start(i, o, rate, work, ctl)
        };
        d.convert(&start, format, dsd_rate, x, fs, tag, work, ctl)
            .map(|o| o.with_stop_band(self.stop_band))
    }
    fn dsd_to_pcm(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        let Program::A(d) = &self.program else {
            return self.device().dsd_to_pcm(dsd, tag, work, ctl);
        };
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            self.start(i, o, rate, work, ctl)
        };
        d.convert(&start, dsd, tag, work, ctl)
    }
    fn dsd_to_dsd(
        &self,
        dsd: &DsdOut,
        tag: &str,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        let Program::C(d) = &self.program else {
            return self
                .device()
                .dsd_to_dsd(dsd, tag, work, ctl)
                .map(|o| o.with_stop_band(self.stop_band));
        };
        let start = |i: &Path, o: &Path, rate, work: &mut Work, ctl: &dyn Control| {
            self.start(i, o, rate, work, ctl)
        };
        d.convert(&start, dsd, tag, work, ctl)
            .map(|o| o.with_stop_band(self.stop_band))
    }
    fn reference_convert(
        &self,
        dsd: &DsdOut,
        target_rate: u32,
        work: &mut Work,
        ctl: &dyn Control,
    ) -> Result<DsdOut> {
        self.device()
            .reference_convert(dsd, target_rate, work, ctl)
            .map(|o| o.with_stop_band(self.stop_band))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dithered_file_has_the_noise_of_its_word_length() {
        let x = vec![sg::sine(997.0, -6.0, 44_100.0, 1 << 16, 0.0); 2];
        for (format, bits) in [(Subtype::Pcm16, 16), (Subtype::Pcm24, 24)] {
            let step = 2f64.powi(1 - bits);
            let y = quantised(&x, format);
            assert_eq!(y[0], y[1], "equal channels stay equal");
            let on_grid = y[0].iter().all(|v| (v / step).fract() == 0.0);
            assert!(on_grid, "{bits} bits");
            let e = y[0].iter().zip(&x[0]).map(|(a, b)| (a - b) * (a - b));
            let rms = (e.sum::<f64>() / x[0].len() as f64).sqrt();
            // rounding step^2 / 12 and dither step^2 / 6
            assert!((rms / (step * 0.5) - 1.0).abs() < 0.02, "{bits}: {rms}");
        }
        let two = [x[0].clone(), vec![0.0; 1 << 16]];
        let y = quantised(&two, Subtype::Pcm16);
        assert_ne!(y[0], y[1]);
        assert!(matches!(quantised(&x, Subtype::Pcm32), Cow::Borrowed(_)));
        let y = quantised(&x, Subtype::Float32);
        assert_eq!(y[0][5], x[0][5] as f32 as f64);
        // nothing leaves the range of an integer file
        let loud = [vec![1.0, -1.0, 1.5]];
        let y = quantised(&loud, Subtype::Pcm16);
        assert!(y[0].iter().all(|v| (-1.0..1.0).contains(v)));
    }

    /// How alike the errors of two files are: 2/3 with the same dither, whose power is twice that of the rounding.
    fn shared_noise(x: [&Vec<f64>; 2], format: Subtype) -> f64 {
        let errors = x.map(|x| {
            let y = quantised(std::slice::from_ref(x), format);
            let e = y[0].iter().zip(x).map(|(a, b)| a - b);
            e.collect::<Vec<f64>>()
        });
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let [a, b] = &errors;
        dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
    }

    #[test]
    fn every_realisation_gets_another_dither() {
        let n = 1 << 16;
        let real = [0, 1].map(crate::repeat::Realisation);
        let tones = real.map(|r| r.tone(1000.0, -9.0, 44_100, n));
        // silence with 32-bit dither: far below one step of 16 bits
        let silent = real.map(|r| crate::measure::tpdf(n, &mut Pcg64::seed(r.seed(5))));
        for format in [Subtype::Pcm16, Subtype::Pcm24] {
            for [a, b] in [&tones, &silent] {
                let alike = shared_noise([a, b], format);
                assert!(alike.abs() < 0.03, "{}: {alike}", format.name());
                // the same samples are the same file, for the converter and for its floor
                let file = |x: &Vec<f64>| quantised(std::slice::from_ref(x), format).into_owned();
                assert_eq!(file(a), file(a));
            }
        }
    }

    #[test]
    fn the_stress_test_gets_what_the_converter_reads() {
        let built_in = Converter::new(Program::BuiltIn(ReferenceDevice::new(2_822_400)));
        assert!(!built_in.takes_full_scale());
        let device = CliDevice {
            name: "x".into(),
            command: "no-such-program {input} {output}".into(),
            dsd_rate: 2_822_400,
            gain_db: 0.0,
            source_dsd: None,
            rates: vec![],
        };
        let c = Converter::new(Program::B(device)).with_format(Subtype::Pcm16);
        assert!(c.takes_full_scale());
        let mut work = Work::new(None).unwrap();
        let x = [vec![1.5; 100]];
        let ctl = crate::control::NoControl;
        let e = c.pcm_to_dsd_float(2_822_400, &x, 44_100, "loud", &mut work, &ctl);
        let e = e.err().unwrap().to_string();
        assert!(e.contains("input_format is pcm16"), "{e}");
    }

    #[test]
    fn a_container_gets_no_network_no_rights_and_one_folder() {
        let c = Container {
            engine: Engine::Podman,
            image: "conv:1".into(),
            id: "sha256:abc".into(),
        };
        let words = ["conv", "-q", "/work/input.wav"].map(String::from);
        let all = c.arguments("n", Path::new("/t/x"), &words).unwrap();
        let text = all.join(" ");
        for part in [
            "podman run --rm --name n ",
            "--pull never",
            "--network none",
            "--read-only",
            "--cap-drop all",
            "--security-opt no-new-privileges",
            "--volume /t/x:/work:Z",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(text.ends_with("--entrypoint conv sha256:abc -q /work/input.wav"));
        assert_eq!(all.iter().filter(|a| *a == "--volume").count(), 1);
        for bad in ["", "-v", "a b"] {
            assert!(Container::new(Engine::Podman, bad).is_err(), "{bad:?}");
        }
        assert!(Engine::parse("lxc").is_err());
    }
}

//! The matrix: one device measured with test signals and readbacks that are not all ours.
//!
//! A class A device gets the same three signals as DSD from three modulators: the built-in one, a plain 5th-order loop and
//! SoX-DSD. The DSD of a class B device is read back by three decoders: the built-in one, SoX-DSD and ffmpeg. A figure that
//! changes from row to row belongs to the modulator or the decoder beside the device, not to the device. A row whose tool
//! is not installed cannot be measured: the answer names it, and is not complete.

use crate::analyse as an;
use crate::control::{CancelOnly, Control};
use crate::decoders::versions;
use crate::device::{failed_soon, run_template, Device, DeviceClass, DsdOut, Work};
use crate::dsd::{DsdFile, Kind};
use crate::encodefile::encode_to_file_with;
use crate::error::{Error, Result};
use crate::levels::{db_to_amp, ref_dbfs};
use crate::measure::{nfft_for, REF_FS, REF_NFFT};
use crate::memory;
use crate::pcm::PcmStream;
use crate::signals as sg;
use crate::wav::{write_wav, Subtype};
use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::time::Instant;

/// PCM rate of the test signals, unless [`Input`] says something else.
pub const IN_RATE: u32 = 88_200;
/// The PCM rates a class B device can be fed with.
pub const IN_RATES: [u32; 4] = [44_100, 88_200, 176_400, 352_800];
/// Number of test signals.
const SIGNALS: usize = 3;
/// Length of each signal in seconds.
const SECONDS: f64 = 2.0;
/// What is left out at the end of a record, where the filters of the tools run out.
const END_S: f64 = 0.25;
/// Order and largest gain of the plain loop.
const PLAIN_LOOP: (usize, f64) = (5, 1.5);
/// SoX-DSD writes PCM full scale as 50 % modulation; its input is raised by this factor so that every modulator works at the same level.
const SOX_INPUT_GAIN: f64 = 2.0;

const BUILT_IN: &str = "built-in";
const PLAIN: &str = "5th-order loop";
const SOX: &str = "SoX-DSD";
const FFMPEG: &str = "ffmpeg";

/// Where the optional programs are: a name on the search path, or a path.
#[derive(Clone, Debug)]
pub struct Tools {
    pub sox: String,
    pub ffmpeg: String,
    /// Leave the rows with SoX-DSD out: they were not asked for.
    pub without_sox: bool,
    /// Leave the rows with ffmpeg out.
    pub without_ffmpeg: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Tools {
            sox: "sox".into(),
            ffmpeg: "ffmpeg".into(),
            without_sox: false,
            without_ffmpeg: false,
        }
    }
}

/// What the devices are fed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// PCM rate for class B devices, one of [`IN_RATES`].
    pub rate: u32,
    /// 1, or 2 for the same signal in both channels. The first channel of the output is measured.
    pub channels: u32,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            rate: IN_RATE,
            channels: 1,
        }
    }
}

impl Input {
    /// Can every one of the devices be measured with it?
    fn check(self, devices: &[Box<dyn Device>]) -> Result<()> {
        if !(1..=2).contains(&self.channels) {
            return Err(Error::Invalid(format!(
                "{} channels: a device is fed with one or two",
                self.channels
            )));
        }
        if !IN_RATES.contains(&self.rate) {
            return Err(Error::Invalid(format!(
                "{} Hz is no input rate of the matrix: it has {IN_RATES:?}",
                self.rate
            )));
        }
        let b = devices.iter().filter(|d| d.klass() == DeviceClass::B);
        match b.map(|d| d.dsd_rate()).find(|r| r % self.rate != 0) {
            Some(r) => Err(Error::Invalid(format!(
                "the DSD rate {r} Hz is no multiple of the input rate {} Hz",
                self.rate
            ))),
            None => Ok(()),
        }
    }
    fn name(self, klass: DeviceClass) -> String {
        let channels = if self.channels == 1 { "mono" } else { "stereo" };
        match klass {
            DeviceClass::B => format!("{channels} PCM at {} Hz", self.rate),
            _ => format!("{channels} DSD"),
        }
    }
    /// The options of the command line that ask for it.
    fn options(self, klass: DeviceClass) -> String {
        match klass {
            DeviceClass::B => format!("--in-rate {} --channels {}", self.rate, self.channels),
            _ => format!("--channels {}", self.channels),
        }
    }
    /// What to try with a device of this class and DSD rate that fails with this input.
    fn others(self, klass: DeviceClass, dsd_rate: u32) -> Vec<Input> {
        let channels = 3 - self.channels;
        let mut all = vec![Input { channels, ..self }];
        if klass == DeviceClass::B {
            let rate = if self.rate == 44_100 { IN_RATE } else { 44_100 };
            if dsd_rate % rate == 0 {
                all.extend([Input { rate, ..self }, Input { rate, channels }]);
            }
        }
        all
    }
}

/// The outputs of a device for the three signals; `convert` makes the one of signal `i` with an input. When the first signal
/// fails, other inputs are tried, so that the error tells a converter that refuses its input from one that is broken.
fn outputs<T>(
    d: &dyn Device,
    input: Input,
    convert: &mut dyn FnMut(usize, Input) -> Result<T>,
) -> Result<Vec<T>> {
    let klass = d.klass();
    let started = Instant::now();
    let first = match convert(0, input) {
        Ok(v) => v,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(e) if memory::is_killed_error(&e) || !failed_soon(started.elapsed()) => return Err(e),
        Err(e) => {
            let fed = input.name(klass);
            for other in input.others(klass, d.dsd_rate()) {
                let started = Instant::now();
                match convert(0, other) {
                    Ok(_) => {
                        return Err(Error::Invalid(format!(
                            "the converter does not take {fed}, but it takes {}: measure it with {}. With {fed}: {e}",
                            other.name(klass),
                            other.options(klass)
                        )))
                    }
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(_) if !failed_soon(started.elapsed()) => break,
                    Err(_) => {}
                }
            }
            return Err(Error::Invalid(format!(
                "the converter fails with {fed}, and no other input that was tried works: {e}"
            )));
        }
    };
    let mut all = vec![first];
    for i in 1..SIGNALS {
        all.push(convert(i, input)?);
    }
    Ok(all)
}

/// The three test signals at [`IN_RATE`] with the names their files carry: 1 kHz at 0 dB SACD, the same 60 dB lower, and
/// 19 and 20 kHz together.
pub fn signals() -> [(&'static str, Vec<f64>); SIGNALS] {
    signals_at(IN_RATE)
}

/// [`signals`] at another PCM rate, one of [`IN_RATES`].
pub fn signals_at(rate: u32) -> [(&'static str, Vec<f64>); SIGNALS] {
    let fs = rate as f64;
    let n = (SECONDS * fs) as usize;
    let tone = |level: f64| sg::sine(tone_hz(), level, fs, n, 0.0);
    let (f1, f2) = pair_hz();
    let nfft = nfft_for(fs, REF_NFFT);
    [
        ("tone", tone(ref_dbfs())),
        ("low", tone(ref_dbfs() - 60.0)),
        ("pair", sg::ccif(fs, n, nfft, f1, f2, ref_dbfs()).0),
    ]
}

fn tone_hz() -> f64 {
    sg::coherent_freq(1000.0, REF_FS, REF_NFFT)
}

fn pair_hz() -> (f64, f64) {
    let f = |hz| sg::coherent_freq(hz, REF_FS, REF_NFFT);
    (f(19_000.0), f(20_000.0))
}

/// What a row has to have.
const FIGURES: [&str; 5] = ["gain_db", "sinad_db", "thd_db", "dr_a_db", "imd_db"];

/// One record: samples and rate.
type Pcm = (Vec<f64>, u32);

/// The last whole analysis window before the end margin.
fn window(y: &Pcm) -> Result<(&[f64], f64, usize)> {
    let fs = y.1 as f64;
    let n = nfft_for(fs, REF_NFFT);
    let end = y.0.len().saturating_sub((END_S * fs) as usize);
    if end < n {
        return Err(Error::Format(format!(
            "the output is too short: {} samples at {} Hz",
            y.0.len(),
            y.1
        )));
    }
    Ok((&y.0[end - n..end], fs, n))
}

/// The figures of one cell, from the records of [`signals`]. The dynamic range is read after the gain is taken out.
fn figures(out: &[Pcm]) -> Result<Value> {
    let [tone, low, pair] = out else {
        unreachable!("three signals")
    };
    let (x, fs, n) = window(tone)?;
    let t = an::tone_metrics(x, fs, tone_hz(), n, (20.0, 20000.0), 9, None);
    let gain = t["fundamental_dbfs"]
        .as_f64()
        .filter(|v| *v > -100.0)
        .ok_or_else(|| Error::Format("there is no tone in the output".into()))?
        - ref_dbfs();
    let (x, fs, n) = window(low)?;
    let level = db_to_amp(-gain);
    let x: Vec<f64> = x.iter().map(|v| v * level).collect();
    let dr = an::dynamic_range(&x, fs, tone_hz(), n, (20.0, 20000.0));
    let (x, fs, n) = window(pair)?;
    let (f1, f2) = pair_hz();
    let imd = an::imd_ccif(x, fs, n, f1, f2);
    Ok(
        json!({"gain_db": gain, "sinad_db": t["sinad_db"], "thd_db": t["thd_db"], "dr_a_db": dr["dr_a_db"],
        "imd_db": imd["imd_db"], "output_rate": tone.1}),
    )
}

/// A program as one word of a command template.
fn quoted(program: &str) -> String {
    format!("\"{}\"", program.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Whether a program ends well with `arg` and what it prints, or why it cannot be used.
fn ask(program: &str, arg: &str) -> std::result::Result<(bool, String), String> {
    match Command::new(program).arg(arg).stdin(Stdio::null()).output() {
        Ok(o) => {
            let text = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
            Ok((o.status.success(), text))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("{program} is not installed"))
        }
        Err(e) => Err(format!("{program} does not start: {e}")),
    }
}

/// Why this SoX cannot be used, when it cannot. The usual SoX has no DSD; its help lists the formats and the effects.
fn sox_missing(program: &str, need: &[&str]) -> Option<String> {
    let help = match ask(program, "--help") {
        Ok((_, h)) => h, // some builds end their help with status 1
        Err(e) => return Some(e),
    };
    let has = |w: &&str| {
        help.split_whitespace()
            .any(|x| x.trim_end_matches(['*', '+', '#']) == *w)
    };
    (!need.iter().all(has))
        .then(|| format!("{program} is a SoX without DSD (SoX-DSD is a fork of it)"))
}

/// A test signal as DSD from one of the modulators.
fn modulate(
    source: &str,
    tools: &Tools,
    tag: &str,
    x: &[f64],
    rate: u32,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<DsdOut> {
    let path = work.path(&format!("{tag}.dsf"));
    if source == SOX {
        let wav = work.path(&format!("{tag}.wav"));
        let loud: Vec<f64> = x.iter().map(|v| v * SOX_INPUT_GAIN).collect();
        write_wav(&wav, &[loud], IN_RATE, Subtype::Pcm32)?;
        let cmd = format!(
            "{} {{input}} {{output}} rate -v {{rate}} sdm -f sdm-8",
            quoted(&tools.sox)
        );
        run_template(&cmd, &wav, &path, Some(rate), work, ctl)?;
        std::fs::remove_file(&wav)?;
        let f = DsdFile::open(&path)?;
        f.validate()?;
        if f.rate != rate {
            return Err(Error::Format(format!(
                "SoX-DSD wrote {} Hz instead of {rate} Hz",
                f.rate
            )));
        }
        return Ok(DsdOut::from_one(f));
    }
    let design = (source == PLAIN).then_some(PLAIN_LOOP);
    let src =
        || -> Box<dyn Iterator<Item = Vec<f64>> + '_> { Box::new(std::iter::once(x.to_vec())) };
    let info = encode_to_file_with(
        &src,
        x.len(),
        IN_RATE,
        rate,
        design,
        1.0,
        Kind::Dsf,
        &path,
        ctl,
    )?;
    let out = DsdOut::from_one(DsdFile::open(&path)?);
    if info.overload_samples > 0 {
        return Err(Error::Format("the modulator overloaded".into()));
    }
    Ok(out)
}

/// The DSD of a class B device as PCM from one of the decoders.
fn read_back(
    decoder: &str,
    tools: &Tools,
    tag: &str,
    dsd: &DsdOut,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<Pcm> {
    // the DSD decoders of some ffmpeg builds read DSDIFF and not DSF
    let (cmd, kind, ext) = match decoder {
        SOX => (
            format!(
                "{} {{input}} -b 32 -e floating-point {{output}} rate -v 352800",
                quoted(&tools.sox)
            ),
            Kind::Dsf,
            "dsf",
        ),
        FFMPEG => (
            format!(
                "{} -nostdin -v error -y -i {{input}} -c:a pcm_f32le {{output}}",
                quoted(&tools.ffmpeg)
            ),
            Kind::Dff,
            "dff",
        ),
        _ => {
            let fs = REF_FS as u32;
            return Ok((dsd.decode(0, fs, 20000.0, ctl)?, fs));
        }
    };
    let (i, o) = (
        work.path(&format!("{tag}.{ext}")),
        work.path(&format!("{tag}.wav")),
    );
    dsd.write_to(&i, kind, ctl)?;
    run_template(&cmd, &i, &o, None, work, ctl)?;
    let (ys, fs) = PcmStream::open(&o)?.read_all()?;
    std::fs::remove_file(&i)?;
    std::fs::remove_file(&o)?;
    first_channel(ys, fs)
}

fn first_channel(ys: Vec<Vec<f64>>, fs: u32) -> Result<Pcm> {
    match ys.into_iter().next() {
        Some(y) => Ok((y, fs)),
        None => Err(Error::Format("the output has no channel".into())),
    }
}

/// An error of one cell stays in that cell; a cancel ends the run.
fn cell<T>(r: Result<T>) -> Result<std::result::Result<T, String>> {
    match r {
        Ok(v) => Ok(Ok(v)),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(e) => Ok(Err(e.to_string())),
    }
}

/// Measure every device in every combination. The answer has `rows`, `not_measured` (the rows whose tool is missing, and why),
/// `left_out` (what the caller did not want), `input` (what the devices were fed with) and `errors` (the number of rows without all
/// their figures). `complete` is true only when every row that was asked for has its figures. Class C devices are refused.
pub fn run(devices: &[Box<dyn Device>], tools: &Tools, ctl: &dyn Control) -> Result<Value> {
    run_with(devices, tools, Input::default(), ctl)
}

/// [`run`] with another PCM rate for the class B devices, or with two channels for all of them.
pub fn run_with(
    devices: &[Box<dyn Device>],
    tools: &Tools,
    input: Input,
    ctl: &dyn Control,
) -> Result<Value> {
    if let Some(d) = devices.iter().find(|d| d.klass() == DeviceClass::C) {
        return Err(Error::Invalid(format!(
            "{}: the matrix is for class A and B devices",
            d.name()
        )));
    }
    input.check(devices)?;
    let has = |k: DeviceClass| devices.iter().any(|d| d.klass() == k);
    let (mut missing, mut left_out) = (vec![], vec![]);
    let mut sources = vec![BUILT_IN, PLAIN];
    let mut decoders = vec![BUILT_IN];
    let (a, b) = (has(DeviceClass::A), has(DeviceClass::B));
    let (a_sox, b_sox, b_ff) = (
        format!("class A with test signals from {SOX}"),
        format!("class B read back by {SOX}"),
        format!("class B read back by {FFMPEG}"),
    );
    if tools.without_sox {
        left_out.extend(
            [(a, &a_sox), (b, &b_sox)]
                .iter()
                .filter(|r| r.0)
                .map(|r| r.1.clone()),
        );
    } else {
        if a {
            match sox_missing(&tools.sox, &["dsf", "sdm"]) {
                None => sources.push(SOX),
                Some(why) => missing.push(format!("{a_sox}: {why}")),
            }
        }
        if b {
            match sox_missing(&tools.sox, &["dsf"]) {
                None => decoders.push(SOX),
                Some(why) => missing.push(format!("{b_sox}: {why}")),
            }
        }
    }
    if b && tools.without_ffmpeg {
        left_out.push(b_ff);
    } else if b {
        match ask(&tools.ffmpeg, "-version") {
            Ok((true, _)) => decoders.push(FFMPEG),
            Ok((false, _)) => missing.push(format!("{b_ff}: {} -version fails", tools.ffmpeg)),
            Err(why) => missing.push(format!("{b_ff}: {why}")),
        }
    }
    let quiet = CancelOnly(ctl);
    let mut work = Work::new(None)?;
    let sig = signals();
    let cells = |d: &dyn Device| match d.klass() {
        DeviceClass::B => decoders.len(),
        _ => sources.len(),
    };
    let total: usize = devices.iter().map(|d| cells(d.as_ref())).sum();
    let mut rows: Vec<Value> = vec![];
    let mut add = |d: &dyn Device, with: &str, r: std::result::Result<Value, String>| {
        let (key, other) = match d.klass() {
            DeviceClass::B => ("readback", "stimulus"),
            _ => ("stimulus", "readback"),
        };
        let mut row = match r {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        };
        row["class"] = json!(d.klass().as_str());
        row["device"] = json!(d.name());
        row["dsd_rate"] = json!(d.dsd_rate());
        row[key] = json!(with);
        row[other] = Value::Null;
        rows.push(row);
        ctl.progress(rows.len() as f64 / total as f64, d.name());
    };
    for source in &sources {
        // made once for each DSD rate, so that every device gets the same bits
        let mut made: Vec<(u32, std::result::Result<Vec<DsdOut>, String>)> = vec![];
        for d in devices.iter().filter(|d| d.klass() == DeviceClass::A) {
            let rate = d.dsd_rate();
            let at = match made.iter().position(|m| m.0 == rate) {
                Some(i) => i,
                None => {
                    let dsd = sig
                        .iter()
                        .map(|(tag, x)| modulate(source, tools, tag, x, rate, &mut work, &quiet))
                        .collect::<Result<Vec<_>>>();
                    made.push((rate, cell(dsd)?));
                    made.len() - 1
                }
            };
            let r = match &made[at].1 {
                Err(e) => Err(format!("test signal: {e}")),
                Ok(dsd) => {
                    let out = outputs(d.as_ref(), input, &mut |i, fed| {
                        let s = dsd[i].repeated(fed.channels as usize)?;
                        let (ys, fs) = d.dsd_to_pcm(&s, sig[i].0, &mut work, &quiet)?;
                        first_channel(ys, fs)
                    });
                    cell(out.and_then(|o| figures(&o)))?
                }
            };
            add(d.as_ref(), source, r);
        }
    }
    let pcm = signals_at(input.rate);
    for d in devices.iter().filter(|d| d.klass() == DeviceClass::B) {
        let dsd = outputs(d.as_ref(), input, &mut |i, fed| {
            let (tag, x) = match fed.rate == input.rate {
                true => pcm[i].clone(),
                false => signals_at(fed.rate)[i].clone(),
            };
            let x = vec![x; fed.channels as usize];
            d.pcm_to_dsd(&x, fed.rate, tag, &mut work, &quiet)
        });
        let dsd = cell(dsd)?;
        for decoder in &decoders {
            let r = match &dsd {
                Err(e) => Err(e.clone()),
                Ok(dsd) => {
                    let out = sig
                        .iter()
                        .zip(dsd)
                        .map(|((tag, _), s)| read_back(decoder, tools, tag, s, &mut work, &quiet))
                        .collect::<Result<Vec<_>>>();
                    cell(out.and_then(|o| figures(&o)))?
                }
            };
            add(d.as_ref(), decoder, r);
        }
    }
    // a row without one of its figures is no measured row
    let whole = |r: &Value| {
        FIGURES
            .iter()
            .all(|k| r[k].as_f64().is_some_and(f64::is_finite))
    };
    let errors = rows.iter().filter(|r| !whole(r)).count();
    let complete = errors == 0 && missing.is_empty();
    Ok(
        json!({"versions": versions(), "input": {"pcm_rate": input.rate, "channels": input.channels}, "rows": rows, "not_measured": missing, "left_out": left_out, "errors": errors, "complete": complete}),
    )
}

/// The answer of [`run`] as text: one line for each row, then what is missing.
pub fn table(r: &Value) -> String {
    let rows: Vec<&Value> = r["rows"].as_array().into_iter().flatten().collect();
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let device = |r: &Value| format!("{} {}", text(&r["class"]), text(&r["device"]));
    let with = |r: &Value| match r["class"] == "B" {
        true => format!("read back by {}", text(&r["readback"])),
        false => format!("signals from {}", text(&r["stimulus"])),
    };
    let width = |f: &dyn Fn(&Value) -> String, least: usize| {
        let longest = rows.iter().map(|r| f(r).chars().count()).max();
        longest.unwrap_or(0).max(least)
    };
    let (w1, w2) = (width(&device, 6), width(&with, 4));
    let mut s = format!(
        "{:w1$}  {:w2$}  {:>8}  {:>8}  {:>8}  {:>8}  {:>8}\n",
        "device", "with", "gain dB", "SINAD dB", "THD dB", "DR(A) dB", "IMD dB"
    );
    for r in rows {
        s += &format!("{:w1$}  {:w2$}", device(r), with(r));
        if let Some(e) = r["error"].as_str() {
            s += &format!("  error: {e}");
        } else {
            let fig = |k: &str, digits: usize| match r[k].as_f64() {
                // a tiny negative number would print as -0.000
                Some(v) if v.abs() < 0.5 * 10f64.powi(-(digits as i32)) => {
                    format!("  {:>8.digits$}", 0.0)
                }
                Some(v) => format!("  {v:>8.digits$}"),
                None => format!("  {:>8}", "-"),
            };
            s += &fig("gain_db", 3);
            for k in ["sinad_db", "thd_db", "dr_a_db", "imd_db"] {
                s += &fig(k, 1);
            }
        }
        s.push('\n');
    }
    let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    for l in list("left_out") {
        s += &format!("left out: {}\n", text(&l));
    }
    for l in list("not_measured") {
        s += &format!("NOT MEASURED: {}\n", text(&l));
    }
    if r["complete"] != true {
        s += &format!(
            "INCOMPLETE, this is no pass: {} row(s) failed, {} kind(s) of row could not be measured for want of a tool\n",
            r["errors"],
            list("not_measured").len()
        );
    }
    s
}

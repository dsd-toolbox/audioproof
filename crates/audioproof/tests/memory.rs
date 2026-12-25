//! Peak memory of the streaming encoder on a generated DSD256 stimulus, at two lengths:
//! the peak must not grow with the length. Each length runs in its own process so that
//! `VmHWM` of /proc/self/status belongs to it alone.
//! Linux only: the peak is read from /proc.
#![cfg(target_os = "linux")]

use audioproof::modulator::*;
use audioproof::{signals, Result};
use std::process::Command;

struct Count {
    bits: u64,
    plus: u64,
}
impl BitSink for Count {
    fn push(&mut self, b: &[i8]) -> Result<()> {
        self.bits += b.len() as u64;
        self.plus += b.iter().filter(|&&v| v > 0).count() as u64;
        Ok(())
    }
    fn reset(&mut self) -> Result<()> {
        self.bits = 0;
        self.plus = 0;
        Ok(())
    }
}

fn hwm_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    s.lines()
        .find(|l| l.starts_with("VmHWM"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

/// The child: encode `secs` seconds of a 1 kHz tone at -6 dBFS to DSD256 and print the peak RSS.
#[test]
fn child_encode() {
    let Ok(secs) = std::env::var("AUDIOPROOF_MEM_SECS") else {
        return;
    };
    let secs: usize = secs.parse().unwrap();
    let fs = 352_800u32;
    let n = secs * fs as usize;
    let chunk = 1 << 16;
    let src = move || -> Box<dyn Iterator<Item = Vec<f64>>> {
        Box::new((0..n).step_by(chunk).map(move |s| {
            let e = (s + chunk).min(n);
            let w = 2.0 * std::f64::consts::PI * 1000.0 / fs as f64;
            let a = audioproof::levels::db_to_amp(-6.0);
            (s..e).map(|k| a * (w * k as f64).sin()).collect()
        }))
    };
    let _ = signals::silence(0);
    let mut sink = Count { bits: 0, plus: 0 };
    let t = std::time::Instant::now();
    let info = encode_stream(
        &src,
        n,
        fs,
        11_289_600,
        None,
        1.0,
        &mut sink,
        &audioproof::control::NoControl,
    )
    .unwrap();
    println!(
        "CHILD secs={secs} bits={} plus={} ntf=\"{}\" overload={} wall_s={:.2} HWM_KB={}",
        sink.bits,
        sink.plus,
        info.ntf,
        info.overload_samples,
        t.elapsed().as_secs_f64(),
        hwm_kb()
    );
}

#[test]
fn peak_memory_does_not_grow_with_length() {
    let exe = std::env::current_exe().unwrap();
    let mut peaks = vec![];
    for secs in [4usize, 16] {
        let out = Command::new(&exe)
            .args(["child_encode", "--exact", "--nocapture"])
            .env("AUDIOPROOF_MEM_SECS", secs.to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text
            .lines()
            .find(|l| l.starts_with("CHILD"))
            .unwrap_or_else(|| {
                panic!(
                    "no child output: {text} {}",
                    String::from_utf8_lossy(&out.stderr)
                )
            });
        println!("{line}");
        let kb: u64 = line
            .rsplit("HWM_KB=")
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        peaks.push(kb);
    }
    println!(
        "peak RSS: {} MB at 4 s, {} MB at 16 s of DSD256",
        peaks[0] / 1024,
        peaks[1] / 1024
    );
    assert!(peaks[1] < 500 * 1024, "peak over 500 MB");
    assert!(
        peaks[1] as f64 <= peaks[0] as f64 * 1.15 + 20.0 * 1024.0,
        "peak grew with length: {peaks:?}"
    );
}

/// The child for the file path: write `secs` seconds of DSD256 to a temporary file, analyse it, print the peak RSS.
#[test]
fn child_analyse() {
    let Ok(secs) = std::env::var("AUDIOPROOF_MEM_FILE_SECS") else {
        return;
    };
    let secs: usize = secs.parse().unwrap();
    let fs = 352_800u32;
    let n = secs * fs as usize;
    let chunk = 1 << 16;
    let src = move || -> Box<dyn Iterator<Item = Vec<f64>>> {
        Box::new((0..n).step_by(chunk).map(move |s| {
            (s..(s + chunk).min(n))
                .map(|k| 0.5 * (2.0 * std::f64::consts::PI * 1000.0 * (k as f64 / fs as f64)).sin())
                .collect()
        }))
    };
    let path = std::env::temp_dir().join(format!("dsdm-mem-{}-{secs}.dsf", std::process::id()));
    audioproof::encodefile::encode_to_file(
        &src,
        n,
        fs,
        11_289_600,
        audioproof::dsd::Kind::Dsf,
        &path,
        &audioproof::control::NoControl,
    )
    .unwrap();
    let t = std::time::Instant::now();
    let r =
        audioproof::fileanalysis::analyse_file(&path, &audioproof::control::NoControl, true, None)
            .unwrap();
    let _ = std::fs::remove_file(&path);
    println!(
        "CHILD secs={secs} dr={} analyse_wall_s={:.2} HWM_KB={}",
        r["dr"]["dr"],
        t.elapsed().as_secs_f64(),
        hwm_kb()
    );
}

#[test]
fn analysis_peak_memory_does_not_grow_with_file_length() {
    let exe = std::env::current_exe().unwrap();
    let mut peaks = vec![];
    for secs in [8usize, 32] {
        let out = Command::new(&exe)
            .args(["child_analyse", "--exact", "--nocapture"])
            .env("AUDIOPROOF_MEM_FILE_SECS", secs.to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text
            .lines()
            .find(|l| l.starts_with("CHILD"))
            .unwrap_or_else(|| {
                panic!(
                    "no child output: {text} {}",
                    String::from_utf8_lossy(&out.stderr)
                )
            });
        println!("{line}");
        peaks.push(
            line.rsplit("HWM_KB=")
                .next()
                .unwrap()
                .trim()
                .parse::<u64>()
                .unwrap(),
        );
    }
    println!(
        "peak RSS writing and analysing DSD256: {} MB at 8 s, {} MB at 32 s",
        peaks[0] / 1024,
        peaks[1] / 1024
    );
    assert!(peaks[1] < 500 * 1024);
    assert!(
        peaks[1] as f64 <= peaks[0] as f64 * 1.15 + 20.0 * 1024.0,
        "peak grew with length: {peaks:?}"
    );
}

/// A DSD256 to 48 kHz decoder, which the built-in one is not: a windowed sinc over the bits, worked in pieces, so that it
/// holds little beside its output.
struct To48;
impl audioproof::device::Device for To48 {
    fn name(&self) -> &str {
        "DSD256 to 48 kHz"
    }
    fn dsd_rate(&self) -> u32 {
        11_289_600
    }
    fn klass(&self) -> audioproof::device::DeviceClass {
        audioproof::device::DeviceClass::A
    }
    fn dsd_to_pcm(
        &self,
        dsd: &audioproof::device::DsdOut,
        _tag: &str,
        _work: &mut audioproof::device::Work,
        _ctl: &dyn audioproof::control::Control,
    ) -> Result<(Vec<Vec<f64>>, u32)> {
        // 5 output samples last 1176 bits
        const HALF: usize = 2352;
        const GROUPS: usize = 1024;
        let filters: Vec<(usize, Vec<f32>)> = (0..5)
            .map(|q| {
                let (at, rest) = (q * 1176 / 5, (q * 1176 % 5) as f64 / 5.0);
                let h: Vec<f64> = (0..2 * HALF)
                    .map(|i| {
                        let t = i as f64 - HALF as f64 - rest;
                        let x = 2.0 * std::f64::consts::PI * 20_000.0 / 11_289_600.0 * t;
                        let w = (std::f64::consts::PI * t / (2 * HALF + 2) as f64).cos();
                        w * w * if x == 0.0 { 1.0 } else { x.sin() / x }
                    })
                    .collect();
                let sum: f64 = h.iter().sum();
                (at, h.iter().map(|v| (v / sum) as f32).collect())
            })
            .collect();
        let decode = |ch: usize| -> Result<Vec<f64>> {
            let n = dsd.samples();
            let mut y = Vec::with_capacity(n / 1176 * 5);
            for from in (0..n / 1176).step_by(GROUPS) {
                let to = (from + GROUPS).min(n / 1176);
                // the bits from HALF before the first group to HALF after the last; silence outside the stream
                let mut x = vec![0f32; (to - from) * 1176 + 2 * HALF];
                let (first, skip) = match (from * 1176).checked_sub(HALF) {
                    Some(b) => (b, 0),
                    None => (0, HALF - from * 1176),
                };
                let bits = dsd.bits(ch, first, (to * 1176 + HALF).min(n))?;
                x[skip..]
                    .iter_mut()
                    .zip(&bits)
                    .for_each(|(x, b)| *x = *b as f32);
                for g in 0..to - from {
                    for (at, h) in &filters {
                        let mut sums = [0f32; 16]; // side by side, for speed
                        let x = &x[g * 1176 + at..][..2 * HALF];
                        for (x, h) in x.chunks_exact(16).zip(h.chunks_exact(16)) {
                            for i in 0..16 {
                                sums[i] += x[i] * h[i];
                            }
                        }
                        y.push(sums.iter().map(|v| *v as f64).sum());
                    }
                }
            }
            Ok(y)
        };
        let y = (0..dsd.channels()).map(decode).collect::<Result<_>>()?;
        Ok((y, 48_000))
    }
}

/// The child for the impulse test of a DSD decoder. Its streams are longest at DSD256 to 48 kHz: 109 s, against 24 s to 44.1 kHz.
#[test]
fn child_impulse() {
    let Ok(rate) = std::env::var("AUDIOPROOF_MEM_DSD_RATE") else {
        return;
    };
    let out: u32 = std::env::var("AUDIOPROOF_MEM_OUT_RATE")
        .unwrap()
        .parse()
        .unwrap();
    let rate: u32 = rate.parse().unwrap();
    let built_in = audioproof::device::ReferenceDevice::new_class_a(rate, out);
    let dev: &dyn audioproof::device::Device = match (rate, out) {
        (11_289_600, 48_000) => &To48,
        _ => &built_in,
    };
    let only = ["impulse".to_string()];
    let ctl = &audioproof::control::NoControl;
    let t = std::time::Instant::now();
    let r = audioproof::measure::measure_device(dev, "tiny", 88_200, Some(&only), ctl).unwrap();
    println!(
        "CHILD rate={rate} out={out} measurable={} wall_s={:.1} HWM_KB={}",
        r["metrics"]["impulse"]["measurable"],
        t.elapsed().as_secs_f64(),
        hwm_kb()
    );
    if !r["not_run"].as_object().unwrap().is_empty() {
        println!("{}", r["not_run"]);
    }
}

#[test]
fn the_impulse_test_does_not_hold_its_streams_in_memory() {
    let exe = std::env::current_exe().unwrap();
    let peak = |rate: u32, out_rate: u32| -> u64 {
        let out = Command::new(&exe)
            .args(["child_impulse", "--exact", "--nocapture"])
            .env("AUDIOPROOF_MEM_DSD_RATE", rate.to_string())
            .env("AUDIOPROOF_MEM_OUT_RATE", out_rate.to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().find(|l| l.starts_with("CHILD"));
        let line =
            line.unwrap_or_else(|| panic!("{text} {}", String::from_utf8_lossy(&out.stderr)));
        println!("{line}");
        assert!(line.contains("measurable=true"), "{line}");
        line.rsplit("HWM_KB=")
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    };
    let low = peak(2_822_400, 44_100);
    let (high, longest) = (peak(11_289_600, 44_100), peak(11_289_600, 48_000));
    println!(
        "peak RSS of the impulse test: {} MB at DSD64, {} MB at DSD256, {} MB at DSD256 to 48 kHz",
        low / 1024,
        high / 1024,
        longest / 1024
    );
    assert!(high.max(longest) < 500 * 1024, "{low} {high} {longest}");
}

/// The child for the two streams of the impulse test alone: write them for DSD256 and print the peak RSS.
#[test]
fn child_onebit_streams() {
    let Ok(out) = std::env::var("AUDIOPROOF_MEM_STREAMS_OUT_RATE") else {
        return;
    };
    let plan = audioproof::onebit::Plan::new(11_289_600, out.parse().unwrap()).unwrap();
    let dir = std::env::temp_dir().join(format!("dsdm-mem-onebit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let t = std::time::Instant::now();
    let r = plan.write(
        &dir.join("plain.dsf"),
        &dir.join("turned.dsf"),
        &audioproof::control::NoControl,
    );
    let _ = std::fs::remove_dir_all(&dir);
    r.unwrap();
    println!(
        "CHILD out={out} bits={} wall_s={:.1} HWM_KB={}",
        plan.len(),
        t.elapsed().as_secs_f64(),
        hwm_kb()
    );
}

/// The streams last 24 s for an output of 44.1 kHz and 109 s for 48 kHz.
#[test]
fn writing_the_impulse_streams_does_not_grow_with_their_length() {
    let exe = std::env::current_exe().unwrap();
    let peaks = [44_100u32, 48_000].map(|rate| -> u64 {
        let out = Command::new(&exe)
            .args(["child_onebit_streams", "--exact", "--nocapture"])
            .env("AUDIOPROOF_MEM_STREAMS_OUT_RATE", rate.to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().find(|l| l.starts_with("CHILD"));
        let line =
            line.unwrap_or_else(|| panic!("{text} {}", String::from_utf8_lossy(&out.stderr)));
        println!("{line}");
        line.rsplit("HWM_KB=")
            .next()
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    });
    println!(
        "peak RSS writing the impulse streams for DSD256: {} MB for 44.1 kHz, {} MB for 48 kHz",
        peaks[0] / 1024,
        peaks[1] / 1024
    );
    assert!(
        peaks[1] as f64 <= peaks[0] as f64 * 1.15 + 20.0 * 1024.0,
        "peak grew with length: {peaks:?}"
    );
}

/// The child for PCM files: write `secs` seconds of 16-bit stereo 44.1 kHz WAV (a piece at a time), run the content analysis, print the peak RSS.
#[test]
fn child_pcm() {
    use std::io::Write;
    let Ok(secs) = std::env::var("AUDIOPROOF_MEM_PCM_SECS") else {
        return;
    };
    let secs: usize = secs.parse().unwrap();
    let fs = 44_100usize;
    let n = secs * fs;
    let path = std::env::temp_dir().join(format!("dsdm-mem-pcm-{}-{secs}.wav", std::process::id()));
    {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let data = (n * 4) as u32;
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        for v in [
            16u32.to_le(),
            0x0002_0001u32.to_le(),
            fs as u32,
            fs as u32 * 4,
            0x0010_0004u32,
        ] {
            f.write_all(&v.to_le_bytes()).unwrap();
        }
        f.write_all(b"data").unwrap();
        f.write_all(&data.to_le_bytes()).unwrap();
        for k in 0..n {
            let s =
                (0.3 * 32767.0 * (2.0 * std::f64::consts::PI * 997.0 * k as f64 / fs as f64).sin())
                    as i16;
            f.write_all(&s.to_le_bytes()).unwrap();
            f.write_all(&(s / 2).to_le_bytes()).unwrap();
        }
    }
    let t = std::time::Instant::now();
    let r = audioproof::content::analyse(&path, &audioproof::control::NoControl).unwrap();
    let _ = std::fs::remove_file(&path);
    println!(
        "CHILD secs={secs} fmt={} analyse_wall_s={:.2} HWM_KB={}",
        r["format"],
        t.elapsed().as_secs_f64(),
        hwm_kb()
    );
}

#[test]
fn pcm_analysis_peak_memory_does_not_grow_with_file_length() {
    let exe = std::env::current_exe().unwrap();
    let mut peaks = vec![];
    for secs in [30usize, 600] {
        let out = Command::new(&exe)
            .args(["child_pcm", "--exact", "--nocapture"])
            .env("AUDIOPROOF_MEM_PCM_SECS", secs.to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text
            .lines()
            .find(|l| l.starts_with("CHILD"))
            .unwrap_or_else(|| {
                panic!(
                    "no child output: {text} {}",
                    String::from_utf8_lossy(&out.stderr)
                )
            });
        println!("{line}");
        peaks.push(
            line.rsplit("HWM_KB=")
                .next()
                .unwrap()
                .trim()
                .parse::<u64>()
                .unwrap(),
        );
    }
    println!(
        "peak RSS analysing a WAV: {} MB at 30 s, {} MB at 600 s (the file is 5 MB and 106 MB)",
        peaks[0] / 1024,
        peaks[1] / 1024
    );
    assert!(
        peaks[1] as f64 <= peaks[0] as f64 * 1.15 + 20.0 * 1024.0,
        "peak grew with length: {peaks:?}"
    );
}

/// The device stand-in `modulate` (WAV in, DSF out) had read the whole WAV as f64 (8 bytes per sample), so its peak grew with the length
/// (203 to 273 MB between two holds). It now streams mono files. Both lengths are past one encoder piece
/// (2^20 input samples, about 24 s at 44.1 kHz): a shorter file has a smaller working set, which is not a leak.
/// The peak must stay flat between these two.
#[test]
fn modulate_peak_memory_does_not_grow_with_length() {
    use std::io::Write;
    let fs = 44_100usize;
    let mut peaks = vec![];
    for secs in [60usize, 300] {
        let dir = std::env::temp_dir().join(format!("dsdm-mod-{}-{secs}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (wav, out, peak) = (dir.join("in.wav"), dir.join("out.dsf"), dir.join("peak"));
        {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&wav).unwrap());
            let data = (secs * fs * 2) as u32;
            f.write_all(b"RIFF").unwrap();
            f.write_all(&(36 + data).to_le_bytes()).unwrap();
            f.write_all(b"WAVEfmt ").unwrap();
            for v in [16u32, 0x0001_0001, fs as u32, fs as u32 * 2, 0x0010_0002] {
                f.write_all(&v.to_le_bytes()).unwrap();
            }
            f.write_all(b"data").unwrap();
            f.write_all(&data.to_le_bytes()).unwrap();
            for k in 0..secs * fs {
                let s = (0.3
                    * 32767.0
                    * (2.0 * std::f64::consts::PI * 997.0 * k as f64 / fs as f64).sin())
                    as i16;
                f.write_all(&s.to_le_bytes()).unwrap();
            }
        }
        let st = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args([
                "modulate",
                wav.to_str().unwrap(),
                out.to_str().unwrap(),
                "2822400",
            ])
            .env("AUDIOPROOF_CHILD_PEAK_FILE", &peak)
            .status()
            .unwrap();
        assert!(st.success());
        peaks.push(
            std::fs::read_to_string(&peak)
                .unwrap()
                .trim()
                .parse::<u64>()
                .unwrap(),
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    println!(
        "modulate peak RSS: {} MB at 60 s, {} MB at 300 s",
        peaks[0], peaks[1]
    );
    assert!(
        peaks[1] as f64 <= peaks[0] as f64 * 1.15 + 20.0,
        "peak grew with length: {peaks:?}"
    );
}

//! The noise in the audio band against the level of the tone beside it (`modcheck --noise-modulation`).
//!
//! The noise of a good modulator does not depend on the signal. It is read at digital silence and beside a 1 kHz tone from -100 to
//! 0 dB SACD, everywhere in the same band without the same few lines around the tone. One record is one draw of a chaotic loop, so each
//! level has [`RUNS`] of them: other phases of the tone, and for silence, which has nothing to vary, one stretch after the other of
//! one file.

use crate::analyse as an;
use crate::control::{CancelOnly, Control};
use crate::device::{run_template, DsdOut, Work};
use crate::dsd::DsdFile;
use crate::error::{Error, Result};
use crate::floor::median;
use crate::levels::{db_of, db_value, ref_dbfs, sacd_text};
use crate::measure::nfft_for;
use crate::modcheck::{
    analysis_rate, as_read, f1k, pcm_win, reference_file, write_input, written, ModcheckOptions,
    FLOOR_MARGIN_DB, LEAD_S, NFFT, TAIL_S, WIN_S,
};
use crate::repeat::Realisation;
use crate::wav::Subtype;
use serde_json::{json, Value};

/// Records for each level.
const RUNS: usize = 8;
/// Levels of the tone in dB SACD; `None` is digital silence.
const LEVELS: [Option<i32>; 7] = [
    None,
    Some(-100),
    Some(-80),
    Some(-60),
    Some(-40),
    Some(-20),
    Some(0),
];
const BAND: (f64, f64) = (20.0, 20_000.0);

/// Noise in dBFS: for each level, one figure for each record.
type Records = [Vec<f64>; LEVELS.len()];

/// The table of one rate.
#[derive(Default)]
pub(crate) struct NoiseTable {
    converter: Records,
    reference: Records,
    test_file: [Option<f64>; LEVELS.len()],
    /// Why the converter has no figure from some level on.
    pub(crate) error: Option<String>,
    no_reference: Option<String>,
}

fn level_name(level: Option<i32>) -> String {
    level.map_or("silence".into(), |db| format!("{db} dB SACD"))
}

/// The files that give [`RUNS`] records of a level.
fn files(level: Option<i32>) -> usize {
    if level.is_some() {
        RUNS
    } else {
        1
    }
}

fn signal(level: Option<i32>, run: usize, in_rate: u32) -> Vec<f64> {
    let samples = |s: f64| (s * f64::from(in_rate)) as usize;
    match level {
        None => vec![0.0; samples(LEAD_S + RUNS as f64 * WIN_S + TAIL_S)],
        Some(db) => {
            let n = samples(LEAD_S + WIN_S + TAIL_S);
            Realisation(run as u32).tone(f1k(), ref_dbfs() + f64::from(db), in_rate, n)
        }
    }
}

/// The noise of a record in the audio band without the lines around the tone, whether there is one or not.
fn noise_dbfs(y: &[f64], fs: f64, nfft: usize) -> f64 {
    let p = an::power_spectrum(y, nfft, an::Win::Bh7);
    let mask = an::band_mask(nfft, fs, BAND.0, BAND.1);
    let tone = an::tone_bin(f1k(), nfft, fs);
    an::db(an::notch_noise(&p, tone, &mask, an::LOBE)) + an::SINE_REF_DB
}

/// The noise of every record in a stream. A tone needs no correction for the delay of the converter: it is steady, and the lead and
/// the tail are longer than the largest delay allowed.
fn read(stream: &DsdOut, level: Option<i32>, ctl: &dyn Control) -> Result<Vec<f64>> {
    let fs = analysis_rate(stream.rate);
    let records = RUNS / files(level);
    let one = |k: usize| {
        let from = LEAD_S + k as f64 * WIN_S;
        let seconds = NFFT as f64 / f64::from(fs); // at most WIN_S
        let y = pcm_win(stream, 0, from, seconds, fs, 0.05, BAND.1, ctl)?;
        if y.len() < NFFT {
            return Err(Error::Format("the output is too short".into()));
        }
        Ok(noise_dbfs(&y, f64::from(fs), NFFT))
    };
    (0..records).map(one).collect()
}

/// The records of every level at each of the `rates`, of the converter and where asked for of the built-in modulator.
pub(crate) fn measure(
    opts: &ModcheckOptions,
    rates: &[u32],
    format: Subtype,
    work: &mut Work,
    ctl: &dyn Control,
) -> Result<Vec<NoiseTable>> {
    let mut tables: Vec<NoiseTable> = rates.iter().map(|_| NoiseTable::default()).collect();
    for (at, level) in LEVELS.into_iter().enumerate() {
        for run in 0..files(level) {
            let name = level_name(level);
            ctl.progress(0.0, &format!("noise at {name}, run {}", run + 1));
            let ctl = &CancelOnly(ctl); // one file at a time is no progress to show
            let x = signal(level, run, opts.in_rate);
            let heard = as_read(opts, &x, format);
            let input = match &opts.command {
                Some(command) => {
                    let tag = format!("noise_{at}_{run}");
                    Some((command, write_input(opts, &tag, &x, format, work, ctl)?))
                }
                None => None,
            };
            let mut test_file = None;
            if let (0, Some((_, path))) = (run, &input) {
                test_file = Some(if opts.source_dsd.is_some() {
                    let s = DsdOut::borrow(DsdFile::open(path)?).with_stop_band(opts.stop_band);
                    median(&mut read(&s, level, ctl)?)
                } else {
                    let fs = f64::from(opts.in_rate);
                    let lead = (LEAD_S * fs) as usize;
                    noise_dbfs(&heard[lead..], fs, nfft_for(fs, NFFT))
                });
            }
            for (t, &rate) in tables.iter_mut().zip(rates) {
                if ctl.cancelled() {
                    return Err(Error::Cancelled);
                }
                if t.error.is_some() {
                    continue;
                }
                t.test_file[at] = t.test_file[at].or(test_file);
                let reference = |work: &mut Work| -> Result<Vec<f64>> {
                    let (f, _) = reference_file("noise", &heard, opts.in_rate, rate, work, ctl)?;
                    let s = DsdOut::from_one(f).with_stop_band(opts.stop_band);
                    read(&s, level, ctl)
                };
                let own = match &input {
                    Some((command, path)) => {
                        let o = work.path("noise.dsf");
                        run_template(command, path, &o, Some(rate), work, ctl)
                            .and_then(|_| {
                                let seconds = x.len() as f64 / f64::from(opts.in_rate);
                                written(opts, &o, rate, seconds)
                            })
                            .and_then(|s| read(&s, level, ctl))
                    }
                    None => reference(work),
                };
                match own {
                    Ok(v) => t.converter[at].extend(v),
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(e) => {
                        t.error = Some(format!("noise at {name}: {e}"));
                        continue;
                    }
                }
                if !opts.floor || input.is_none() || t.no_reference.is_some() {
                    continue;
                }
                match reference(work) {
                    Ok(v) => t.reference[at].extend(v),
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(e) => t.no_reference = Some(e.to_string()),
                }
            }
            if let Some((_, path)) = input {
                std::fs::remove_file(path)?;
            }
        }
    }
    Ok(tables)
}

/// The middle of the records of a level; `None` when some are missing.
fn middle(records: &[f64]) -> Option<f64> {
    (records.len() == RUNS).then(|| median(&mut records.to_vec()))
}

/// By how much the noise beside a tone changes from one level to another. Silence is not part of it: a loop at exact silence can fall
/// into a pattern without noise. `None` without all levels, or when one of them has no noise at all.
fn change(records: &Records) -> Option<f64> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (_, r) in LEVELS.iter().zip(records).filter(|(l, _)| l.is_some()) {
        let v = middle(r)?;
        (lo, hi) = (lo.min(v), hi.max(v));
    }
    Some(hi - lo).filter(|v| v.is_finite())
}

impl NoiseTable {
    /// The table for `modcheck.json`. `change_db` is what the converter does to the level of the signal, where it is known.
    pub(crate) fn result(&self, change_db: Option<f64>) -> Value {
        let mut rows = vec![];
        for (at, level) in LEVELS.into_iter().enumerate() {
            let Some(noise) = middle(&self.converter[at]) else {
                continue;
            };
            let each = self.converter[at].iter().copied();
            let (reference, file) = (middle(&self.reference[at]), self.test_file[at]);
            let near = |f: f64| noise <= f + FLOOR_MARGIN_DB;
            let known = reference.is_some() || file.is_some();
            let at_floor = reference.is_some_and(near) || file.is_some_and(near);
            rows.push(json!({
                "level_db_sacd": db_value(level.map_or(f64::NEG_INFINITY, f64::from)),
                "loop_input_db_sacd": level.and_then(|l| Some(f64::from(l) + change_db?)),
                "noise_dbfs": db_value(noise),
                "lowest_dbfs": db_value(each.clone().fold(f64::INFINITY, f64::min)),
                "highest_dbfs": db_value(each.fold(f64::NEG_INFINITY, f64::max)),
                "reference_dbfs": reference.map(db_value),
                "test_signal_dbfs": file.map(db_value),
                "at_floor": known.then_some(at_floor),
            }));
        }
        json!({
            "band_hz": [BAND.0, BAND.1],
            "tone_hz": f1k(),
            "runs": RUNS,
            "levels": rows,
            "change_db": change(&self.converter),
            "reference_change_db": change(&self.reference),
            "no_reference": self.no_reference,
        })
    }
}

/// Append the table of a rate to the lines of the report, if it has one.
pub(crate) fn print(rate: &Value, lines: &mut Vec<String>) {
    let t = &rate["noise_modulation"];
    let Some(rows) = t["levels"].as_array().filter(|r| !r.is_empty()) else {
        return;
    };
    let name = rate["name"].as_str().unwrap_or("");
    let num = |v: &Value| match db_of(v) {
        None => "-".to_string(),
        Some(f64::NEG_INFINITY) => crate::levels::SILENT.to_string(),
        Some(x) => format!("{x:.2}"),
    };
    // the built-in modulator has no floor but itself
    let floors = rows.iter().any(|r| !r["at_floor"].is_null());
    lines.push(format!(
        "{name}: noise 20 Hz-20 kHz in dBFS beside a 1 kHz tone, {} runs for each level",
        t["runs"]
    ));
    lines.push(String::new());
    let mut head =
        "| Tone, dB SACD | Loop input, dB SACD | Median | Lowest | Highest |".to_string();
    if floors {
        head += &format!(" Test file | Floor at {name} |");
    }
    lines.push(head);
    lines.push(format!("|{}", "---:|".repeat(if floors { 7 } else { 5 })));
    for r in rows {
        let mark = if r["at_floor"] == true { " \\*" } else { "" };
        let tone = match r["level_db_sacd"].as_f64() {
            None => "silence".to_string(),
            Some(x) => format!("{x:.0}"),
        };
        let at_loop = r["loop_input_db_sacd"].as_f64();
        let mut line = format!(
            "| {tone} | {} | {}{mark} | {} | {} |",
            at_loop.map_or("-".into(), sacd_text),
            num(&r["noise_dbfs"]),
            num(&r["lowest_dbfs"]),
            num(&r["highest_dbfs"]),
        );
        if floors {
            let (file, reference) = (&r["test_signal_dbfs"], &r["reference_dbfs"]);
            line += &format!(" {} | {} |", num(file), num(reference));
        }
        lines.push(line);
    }
    lines.push(String::new());
    if let Some(db) = t["change_db"].as_f64() {
        let floor = match t["reference_change_db"].as_f64() {
            Some(f) => format!(", that of the built-in modulator by {f:.2} dB"),
            None => String::new(),
        };
        lines.push(format!(
            "From -100 to 0 dB SACD the noise changes by {db:.2} dB{floor}."
        ));
        lines.push(String::new());
    }
    if let Some(why) = t["no_reference"].as_str() {
        lines.push(format!("No floor at {name}: {why}"));
        lines.push(String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::NoControl;
    use crate::rng::Pcg64;

    /// White noise whose power beside the notched tone is `dbfs`, added to a signal.
    fn add_white(x: &mut [f64], dbfs: f64, fs: f64, seed: u64) {
        let lines = (2 * an::LOBE + 1) as f64 * 352_800.0 / NFFT as f64;
        let part = (BAND.1 - BAND.0 - lines) / (fs / 2.0);
        let rms = (10f64.powf(dbfs / 10.0) / 2.0 / part).sqrt();
        let mut rng = Pcg64::seed(seed);
        for v in x {
            *v += 12f64.sqrt() * rms * (rng.random() - 0.5);
        }
    }

    /// Known answer: white noise of a known power before the reference modulator, another one at each level, is read within 0.1 dB at
    /// every level, and so is its change. The modulator's own noise at DSD128 is 40 dB lower.
    #[test]
    fn known_noise_is_read_at_every_level() {
        let known = [-130.0, -130.0, -129.0, -127.5, -125.0, -122.0, -120.0];
        let (in_rate, ctl) = (88_200, &NoControl);
        let mut work = Work::new(None).unwrap();
        let mut t = NoiseTable::default();
        for (at, level) in LEVELS.into_iter().enumerate() {
            for run in 0..files(level) {
                let mut x = signal(level, run, in_rate);
                let seed = (100 * at + run) as u64;
                add_white(&mut x, known[at], f64::from(in_rate), seed);
                let (f, _) = reference_file("x", &x, in_rate, 5_644_800, &mut work, ctl).unwrap();
                let v = read(&DsdOut::from_one(f), level, ctl).unwrap();
                t.converter[at].extend(v);
            }
        }
        let r = t.result(Some(0.0));
        for (row, want) in r["levels"].as_array().unwrap().iter().zip(known) {
            println!("{want}: {row}");
            let of = |k: &str| row[k].as_f64().unwrap();
            assert!((of("noise_dbfs") - want).abs() <= 0.1, "{want}: {row}");
            assert!(of("highest_dbfs") - of("lowest_dbfs") < 0.6, "{row}");
            assert!(row["at_floor"].is_null());
        }
        assert_eq!(r["levels"].as_array().unwrap().len(), LEVELS.len());
        let change = r["change_db"].as_f64().unwrap();
        assert!((change - 10.0).abs() <= 0.15, "{change}");
    }

    /// Silence is not part of the change, a level without all its records has no row, and the mark begins 6 dB above the floor.
    #[test]
    fn the_table_says_what_it_knows() {
        let mut t = NoiseTable::default();
        for (at, r) in t.converter.iter_mut().enumerate() {
            *r = vec![-150.0 + at as f64; RUNS];
            t.reference[at] = vec![-154.5; RUNS];
        }
        t.converter[0] = vec![f64::NEG_INFINITY; RUNS];
        let r = t.result(Some(-6.0));
        assert_eq!(r["change_db"], 5.0);
        assert_eq!(r["reference_change_db"], 0.0);
        let marks: Vec<_> = (0..7).map(|k| r["levels"][k]["at_floor"] == true).collect();
        // -inf, -149, -148 and so on against -154.5
        assert_eq!(marks, [true, true, false, false, false, false, false]);
        assert_eq!(r["levels"][0]["noise_dbfs"], "-inf");
        let mut lines = vec![];
        print(&json!({"name": "DSD64", "noise_modulation": r}), &mut lines);
        let text = lines.join("\n");
        assert!(text.contains("| silence | - | -inf \\* |"), "{text}");
        assert!(text.contains("| 0 | -6.00 | -144.00 |"), "{text}");
        assert!(text.contains("changes by 5.00 dB, that of the built-in modulator by 0.00 dB"));
        assert!(text.contains("| Test file | Floor at DSD64 |"), "{text}");
        t.reference = Records::default();
        let mut lines = vec![];
        print(
            &json!({"name": "DSD64", "noise_modulation": t.result(None)}),
            &mut lines,
        );
        let text = lines.join("\n");
        assert!(!text.contains("Test file"), "{text}");
        assert!(text.contains("| 0 | - | -144.00 | -144.00 | -144.00 |\n"));
        t.converter[6].pop();
        let r = t.result(None);
        assert_eq!(r["levels"].as_array().unwrap().len(), 6);
        assert!(r["change_db"].is_null());
    }
}

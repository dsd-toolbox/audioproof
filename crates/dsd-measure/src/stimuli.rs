//! The frozen list of test signals: the SHA-256 of every file the quick profile feeds a converter, and a check that this
//! machine makes the same ones.
//!
//! Two kinds of file, two rules. The PCM files (class B) come from fixed seeds and have to be the same. The DSD files (class
//! A) are the bits of the reference modulator, which is chaotic: one part in 10^14 at its input writes another stream with the
//! same statistics. Another processor or system may write other bits, so a difference there is only reported, unless the
//! caller is strict.

use crate::control::Control;
use crate::decoders::{write_signals_jobs, REFERENCE_CHAIN};
use crate::device::DeviceClass;
use crate::error::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

/// File name (`A/levels.dsf`) to SHA-256.
pub type Table = BTreeMap<String, String>;

/// The list this version was released with.
pub const PUBLISHED: &str = include_str!("../data/stimuli.sha256");

const HEADER: &str = "# dsd-measure stimuli.sha256";

/// Make the quick profile's files of one class in a temporary folder and hash them.
pub fn collect(klass: DeviceClass, jobs: usize, ctl: &dyn Control) -> Result<Table> {
    let dir = tempfile::tempdir()?;
    let r = write_signals_jobs(dir.path(), klass, "quick", 88_200, None, jobs, ctl)?;
    let files = r["files"].as_array().into_iter().flatten();
    Ok(files
        .filter_map(|f| {
            let name = format!("{}/{}", klass.as_str(), f["file"].as_str()?);
            Some((name, f["sha256"].as_str()?.to_string()))
        })
        .collect())
}

/// The text of a list, which `sha256sum -c` reads as well.
pub fn render(table: &Table) -> String {
    let mut s = format!(
        "{HEADER}\n# dsd-measure: {}\n# reference-chain: {REFERENCE_CHAIN}\n# machine: {}\n# system: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    for (name, sha) in table {
        s += &format!("{sha}  {name}\n");
    }
    s
}

/// Read a list. A line that is neither a comment nor a hash with a name is an error, and so is an empty list.
pub fn parse(text: &str) -> Result<Table> {
    let mut t = Table::new();
    for l in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (sha, name) = l
            .split_once("  ")
            .filter(|(h, _)| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| Error::Format(format!("not a line of a hash list: {l:?}")))?;
        if t.insert(name.into(), sha.to_ascii_lowercase()).is_some() {
            return Err(Error::Format(format!("{name} is in the list twice")));
        }
    }
    if t.is_empty() {
        return Err(Error::Format("the hash list has no files".into()));
    }
    Ok(t)
}

fn is_dsd(name: &str) -> bool {
    name.ends_with(".dsf") || name.ends_with(".dff")
}

/// Compare the files made here with a list: whether the check passes, and what to print.
pub fn judge(want: &Table, got: &Table, strict_dsd: bool) -> (bool, Vec<String>) {
    let (mut ok, mut lines) = (true, vec![]);
    let (mut same, mut different) = ([0, 0], [0, 0]); // PCM, DSD
    let names: BTreeSet<&String> = want.keys().chain(got.keys()).collect();
    for n in names {
        let dsd = is_dsd(n);
        match (want.get(n), got.get(n)) {
            (Some(a), Some(b)) if a == b => same[dsd as usize] += 1,
            (Some(_), Some(_)) => {
                different[dsd as usize] += 1;
                if dsd && !strict_dsd {
                    lines.push(format!("different DSD (reported only): {n}"));
                } else {
                    ok = false;
                    lines.push(format!("DIFFERENT: {n}"));
                }
            }
            (Some(_), None) => {
                ok = false;
                lines.push(format!("MISSING: {n}"));
            }
            _ => {
                ok = false;
                lines.push(format!("NOT IN THE LIST: {n}"));
            }
        }
    }
    lines.push(format!(
        "same: {} PCM, {} DSD; different: {} PCM, {} DSD",
        same[0], same[1], different[0], different[1]
    ));
    (ok, lines)
}

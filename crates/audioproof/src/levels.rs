//! Level conventions: 0 dB SACD is 50 % modulation (-6.02 dBFS), the peak level 71.43 %.

use serde_json::{json, Value};

/// The level of exact digital silence in a result. JSON has no number for minus infinity.
pub const SILENT: &str = "-inf";

/// A figure in dB for a result: [`SILENT`] for minus infinity, `null` for what is no number.
pub fn db_value(db: f64) -> Value {
    if db == f64::NEG_INFINITY {
        json!(SILENT)
    } else {
        json!(db)
    }
}

/// A figure of a result as a number, minus infinity for [`SILENT`]; `None` when it was not measured.
pub fn db_of(v: &Value) -> Option<f64> {
    if *v == SILENT {
        Some(f64::NEG_INFINITY)
    } else {
        v.as_f64()
    }
}

/// A noise level below this is exact silence: older results have about -2997 dBFS for it.
const SILENT_BELOW_DBFS: f64 = -1000.0;

/// [`db_of`] for a noise figure of a result that may be an older one: minus infinity for silence in both forms.
pub(crate) fn noise_of(v: &Value) -> Option<f64> {
    match db_of(v) {
        Some(db) if db < SILENT_BELOW_DBFS => Some(f64::NEG_INFINITY),
        db => db,
    }
}

/// 0 dB SACD in dBFS.
pub fn ref_dbfs() -> f64 {
    20.0 * 0.5f64.log10()
}

/// Peak level (+3.1 dB SACD, 71.43 % modulation) in dBFS.
pub fn peak_dbfs() -> f64 {
    20.0 * (71.43f64 / 100.0).log10()
}

/// Decibels to a linear amplitude: `10 ** (db / 20)` as Python computes it.
pub fn db_to_amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Linear amplitude to decibels, minus infinity for zero.
pub fn amp_to_db(a: f64) -> f64 {
    20.0 * a.log10()
}

/// PCM level in dBFS to dB SACD.
pub fn dbfs_to_sacd(dbfs: f64) -> f64 {
    dbfs - ref_dbfs()
}

/// A level in dB SACD for the terminal: two decimals, and no minus sign before a zero.
pub(crate) fn sacd_text(db_sacd: f64) -> String {
    format!("{:.2}", (db_sacd * 100.0).round() / 100.0 + 0.0)
}

/// dB SACD to dBFS.
pub fn sacd_to_dbfs(db_sacd: f64) -> f64 {
    db_sacd + ref_dbfs()
}

/// `list` in the order of `key`, the lowest first; equal ones stay as they were. For short lists: each `sort_by` with a closure of
/// its own adds 7 kB to the program.
pub(crate) fn in_order<T>(list: Vec<T>, key: impl Fn(&T) -> f64) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(list.len());
    for one in list {
        let k = key(&one);
        let at = out.partition_point(|o| key(o).total_cmp(&k).is_le());
        out.insert(at, one);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_order_sorts_and_keeps_equal_ones_as_they_were() {
        let list = vec![(3.0, 'a'), (1.0, 'b'), (3.0, 'c'), (-1.0, 'd'), (1.0, 'e')];
        let names: String = in_order(list, |x| x.0).iter().map(|x| x.1).collect();
        assert_eq!(names, "dbeac");
        assert!(in_order(Vec::<f64>::new(), |x| *x).is_empty());
    }
}

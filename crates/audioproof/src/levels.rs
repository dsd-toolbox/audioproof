//! Level conventions: 0 dB SACD is 50 % modulation (-6.02 dBFS), the peak level 71.43 %.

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

/// Linear amplitude to decibels, floored at 1e-300.
pub fn amp_to_db(a: f64) -> f64 {
    20.0 * a.max(1e-300).log10()
}

/// PCM level in dBFS to dB SACD.
pub fn dbfs_to_sacd(dbfs: f64) -> f64 {
    dbfs - ref_dbfs()
}

/// dB SACD to dBFS.
pub fn sacd_to_dbfs(db_sacd: f64) -> f64 {
    db_sacd + ref_dbfs()
}

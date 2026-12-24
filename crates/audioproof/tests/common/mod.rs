//! Loader for the recorded oracle vectors (`oracle/vec.py` format).
#![allow(dead_code)]
use serde_json::Value;

pub struct Vectors {
    pub cases: Vec<Value>,
    pub bin: Vec<u8>,
}

impl Vectors {
    pub fn load(name: &str) -> Self {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");
        let cases =
            serde_json::from_slice(&std::fs::read(format!("{dir}{name}.json")).unwrap()).unwrap();
        Vectors {
            cases,
            bin: std::fs::read(format!("{dir}{name}.bin")).unwrap(),
        }
    }
    pub fn arr(&self, v: &Value) -> Vec<f64> {
        let off = v["off"].as_u64().unwrap() as usize;
        let len = v["len"].as_u64().unwrap() as usize;
        (0..len)
            .map(|i| f64::from_le_bytes(self.bin[off + 8 * i..off + 8 * i + 8].try_into().unwrap()))
            .collect()
    }
    pub fn bytes(&self, v: &Value) -> Vec<u8> {
        let off = v["off"].as_u64().unwrap() as usize;
        let len = v["len"].as_u64().unwrap() as usize;
        self.bin[off..off + len].to_vec()
    }
    /// Bits packed LSB first, as `numpy.packbits(bitorder="little")`, as +-1.
    pub fn bits(&self, v: &Value, n: usize) -> Vec<i8> {
        let b = self.bytes(v);
        (0..n)
            .map(|i| {
                if (b[i / 8] >> (i % 8)) & 1 == 1 {
                    1
                } else {
                    -1
                }
            })
            .collect()
    }
    pub fn inp(&self, c: &Value, k: &str) -> Vec<f64> {
        self.arr(&c["in"][k])
    }
    pub fn out(&self, c: &Value, k: &str) -> Vec<f64> {
        self.arr(&c["out"][k])
    }
    pub fn of<'a>(&'a self, f: &'a str) -> impl Iterator<Item = &'a Value> {
        self.cases.iter().filter(move |c| c["fn"] == f)
    }
}

pub fn ulp_diff(a: f64, b: f64) -> u64 {
    if a == b {
        return 0;
    }
    let (x, y) = (a.to_bits() as i64, b.to_bits() as i64);
    let (x, y) = (
        if x < 0 { i64::MIN - x } else { x },
        if y < 0 { i64::MIN - y } else { y },
    );
    x.abs_diff(y)
}

/// (largest |a-b| / largest |b|, largest ulp distance, number of unequal elements)
pub fn cmp(a: &[f64], b: &[f64]) -> (f64, u64, usize) {
    assert_eq!(a.len(), b.len(), "length");
    let scale = b.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-300);
    let rel = a
        .iter()
        .zip(b)
        .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()))
        / scale;
    let ulp = a
        .iter()
        .zip(b)
        .map(|(x, y)| ulp_diff(*x, *y))
        .max()
        .unwrap_or(0);
    (rel, ulp, a.iter().zip(b).filter(|(x, y)| x != y).count())
}

pub fn check(what: &str, a: &[f64], b: &[f64], rel_max: f64) {
    let (rel, ulp, ne) = cmp(a, b);
    println!("{what}: rel {rel:.2e} ulp {ulp} unequal {ne}/{}", a.len());
    assert!(rel <= rel_max, "{what}: rel {rel:e} > {rel_max:e}");
}

/// Recursive comparison of two JSON results: numbers within `abs` (or relative `rel`) of each other, everything else equal.
/// Returns the worst difference seen and where.
pub fn same_json(
    path: &str,
    got: &Value,
    want: &Value,
    abs: f64,
    rel: f64,
    worst: &mut (f64, String),
) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            let d = (a - b).abs();
            let allowed = abs.max(rel * b.abs());
            if d / allowed.max(1e-300) > worst.0 {
                *worst = (d / allowed.max(1e-300), format!("{path}: {a} vs {b}"));
            }
            assert!(d <= allowed, "{path}: {a} vs {b} (allowed {allowed})");
        }
        (Value::Object(a), Value::Object(b)) => {
            let ka: std::collections::BTreeSet<_> = a.keys().collect();
            let kb: std::collections::BTreeSet<_> = b.keys().collect();
            assert_eq!(ka, kb, "{path}: keys");
            for (k, v) in a {
                same_json(&format!("{path}.{k}"), v, &b[k], abs, rel, worst);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                same_json(&format!("{path}[{i}]"), x, y, abs, rel, worst);
            }
        }
        _ => assert_eq!(got, want, "{path}"),
    }
}

/// Every number of a JSON value by path.
pub fn numbers(path: &str, v: &Value, out: &mut std::collections::BTreeMap<String, f64>) {
    match v {
        Value::Number(n) => {
            out.insert(path.to_string(), n.as_f64().unwrap());
        }
        Value::Object(o) => o
            .iter()
            .for_each(|(k, x)| numbers(&format!("{path}.{k}"), x, out)),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .for_each(|(i, x)| numbers(&format!("{path}[{i}]"), x, out)),
        _ => {}
    }
}

/// `thd_wide_vs_frequency` counts a harmonic above the audio band when it stands 10 dB above the noise beside it. The 5th
/// harmonic of a 5, 10 or 15 kHz tone does that at DSD64 or misses it by little (5 to 11 dB in runs whose inputs differ by
/// 1e-12): in 3 of 24 such runs one of these figures was 18 to 39 dB higher than in the others. So it is not compared with other
/// runs; it has to stay at or below its bound, which counts every harmonic, is steady, and is compared.
pub fn wide_thd_below_its_bound(metrics: &Value) {
    let (wide, bound) = (
        metrics["thd_wide_vs_frequency"].as_object().unwrap(),
        &metrics["thd_wide_vs_frequency_bound"],
    );
    for f in ["5000", "10000", "15000"] {
        // at an output rate of 44.1 kHz there is no harmonic to look at, and neither figure
        match (wide[f].as_f64(), bound[f].as_f64()) {
            (Some(w), Some(b)) => assert!(w <= b + 0.01, "{f} Hz: {w} above its bound {b}"),
            (Some(w), None) => panic!("{f} Hz: {w} without a bound"),
            (None, _) => {}
        }
    }
}

/// `got` must lie in the spread of the recorded `variants` (runs of Python with last-bit changes of the input, which give other
/// realisations of the modulator's noise), widened by `widen` times the spread (at least 0.15 dB: four realisations underestimate the spread of a noise figure) and by one printed unit `unit`.
/// Returns the largest `distance outside the spread / unit`; names and the spread are printed.
pub fn in_envelope(name: &str, got: &Value, variants: &[Value], widen: f64, unit: f64) -> f64 {
    in_envelope_min(name, got, variants, widen, unit, &|_, _| 0.15)
}

/// [`in_envelope`] with the smallest widening given per figure: `min_width(path, mean of the Python values)`.
pub fn in_envelope_min(
    name: &str,
    got: &Value,
    variants: &[Value],
    widen: f64,
    unit: f64,
    min_width: &dyn Fn(&str, f64) -> f64,
) -> f64 {
    let mut g = std::collections::BTreeMap::new();
    numbers(name, got, &mut g);
    let vs: Vec<_> = variants
        .iter()
        .map(|v| {
            let mut m = std::collections::BTreeMap::new();
            numbers(name, v, &mut m);
            m
        })
        .collect();
    for k in vs[0].keys() {
        assert!(g.contains_key(k), "{k} is missing from the Rust result");
    }
    let mut worst = 0.0f64;
    let mut widest = (0.0f64, String::new());
    for (k, x) in &g {
        assert!(
            vs.iter().all(|m| m.contains_key(k)),
            "{k} is missing from a Python result"
        );
        let lo = vs.iter().map(|m| m[k]).fold(f64::MAX, f64::min);
        let hi = vs.iter().map(|m| m[k]).fold(f64::MIN, f64::max);
        let spread = hi - lo;
        if spread > widest.0 {
            widest = (spread, k.clone());
        }
        let mean = vs.iter().map(|m| m[k]).sum::<f64>() / vs.len() as f64;
        let w = (widen * spread).max(min_width(k, mean));
        let (a, b) = (lo - w - unit, hi + w + unit);
        let out = if *x < a {
            a - x
        } else if *x > b {
            x - b
        } else {
            0.0
        };
        assert!(
            out == 0.0,
            "{k}: {x} outside {lo}..{hi} (spread {spread}, widened to {a}..{b})"
        );
        worst = worst.max(out / unit);
    }
    println!(
        "{name}: {} figures inside the Python spread; widest spread {:.3} at {}",
        g.len(),
        widest.0,
        widest.1
    );
    worst
}

#![cfg(feature = "plots")]

use audioproof::plots::{self, PLOT_HEIGHT, PLOT_KEYS, PLOT_WIDTH};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("audioproof-plots-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_result() -> Value {
    let f_log: Vec<f64> = vec![
        20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
    ];
    let fr_mag: Vec<f64> = vec![-0.02, -0.01, 0.0, 0.0, 0.0, 0.0, 0.0, -0.01, -0.04, -0.15];
    let noise_y: Vec<f64> = vec![
        -152.0, -151.0, -150.0, -149.0, -148.0, -148.0, -147.0, -145.0, -142.0, -135.0,
    ];
    let f_wide: Vec<f64> = vec![
        1000.0, 5000.0, 10_000.0, 20_000.0, 50_000.0, 100_000.0, 200_000.0,
    ];
    let y_wide: Vec<f64> = vec![-148.0, -145.0, -142.0, -135.0, -110.0, -90.0, -65.0];
    let spec_f: Vec<f64> = (0..200).map(|i| i as f64 * 110.0).collect();
    let spec_db: Vec<f64> = spec_f
        .iter()
        .map(|f| {
            if (*f - 1000.0).abs() < 60.0 {
                -6.0
            } else {
                -135.0
            }
        })
        .collect();
    let jtest_f: Vec<f64> = (0..100).map(|i| 9000.0 + i as f64 * 40.0).collect();
    let jtest_db: Vec<f64> = jtest_f
        .iter()
        .map(|f| {
            if (*f - 11_025.0).abs() < 30.0 {
                -60.0
            } else {
                -140.0
            }
        })
        .collect();
    let lv: Vec<f64> = vec![-120.0, -90.0, -60.0, -30.0, -12.0, -6.02];
    let lv_thdn: Vec<f64> = vec![-18.0, -48.0, -78.0, -108.0, -126.0, -130.0];
    let lv_err: Vec<f64> = vec![0.3, 0.1, 0.02, 0.01, 0.0, 0.0];
    let thdn_f_y: Vec<f64> = vec![
        -128.0, -129.0, -130.0, -130.0, -130.0, -130.0, -129.5, -129.0, -128.0, -126.0,
    ];
    let h: Vec<f64> = (0..256)
        .map(|i| {
            let x = i as f64 - 128.0;
            if x == 0.0 {
                1.0
            } else {
                (x * 0.5).sin() / (x * 0.5) * (-x * x / 800.0).exp()
            }
        })
        .collect();
    let s: Vec<f64> = (0..256)
        .map(|i| {
            if i < 64 {
                0.0
            } else {
                1.0 - 0.1 * (-(i as f64 - 64.0) / 16.0).exp() * ((i as f64 - 64.0) * 0.3).cos()
            }
        })
        .collect();
    let flt_f: Vec<f64> = vec![
        100.0, 500.0, 1000.0, 5000.0, 10_000.0, 20_000.0, 40_000.0, 80_000.0, 150_000.0,
    ];
    let flt_db: Vec<f64> = vec![0.0, 0.0, 0.0, 0.0, -0.02, -0.1, -35.0, -100.0, -120.0];
    let gd_us: Vec<f64> = vec![0.1, 0.1, 0.0, 0.0, 0.0, 0.0, -0.1, -0.2, -0.3, -0.5];
    let t_d: Vec<f64> = (0..20).map(|i| i as f64).collect();
    let t_min: Vec<f64> = vec![-68.0; 20];
    let t_max: Vec<f64> = vec![68.0; 20];
    let t_mean: Vec<f64> = (0..20).map(|i| (i as f64 * 0.4).sin() * 2.0).collect();
    let t_ov: Vec<f64> = (0..80).map(|i| -100.0 + i as f64 * 5.0).collect();
    let r_ov: Vec<f64> = t_ov
        .iter()
        .map(|t| {
            if *t < 0.0 {
                -135.0
            } else {
                -135.0 + 40.0 * (-t / 15.0).exp()
            }
        })
        .collect();

    json!({
        "metrics": {
            "device_class": "A",
            "reference_floor": {
                "chain": {"thdn_db": -132.0},
                "decoder_alone": {"thdn_db": -145.0}
            },
            "rates": {
                "DSD64": {"sinad_db": 122.4, "dr_a_db": 126.1, "thdn_db": -122.4},
                "DSD128": {"sinad_db": 128.0, "dr_a_db": 131.5, "thdn_db": -128.0},
                "DSD256": {"sinad_db": 132.2, "dr_a_db": 135.0, "thdn_db": -132.2}
            }
        },
        "plots": {
            "fr": {"f": f_log, "mag_db": fr_mag},
            "noise": {"f": f_log, "dbfs_hz": noise_y, "fs": 352800, "ref_24bit_tpdf": -144.0},
            "noise_wide": {"f": f_wide, "dbfs_hz": y_wide, "decode_rate": 705600},
            "levels": {"level": lv, "thdn_db": lv_thdn, "thd_db": lv_thdn, "error_db": lv_err},
            "thdn_freq": {"f": f_log, "thdn_db": thdn_f_y},
            "spectrum_1k": {"f": spec_f, "db": spec_db},
            "multitone": {"f": spec_f, "db": spec_db, "tone_f": [1000.0, 5000.0, 10000.0], "tone_db": [-26.0, -26.0, -26.0]},
            "imd_smpte": {"f": spec_f, "db": spec_db},
            "imd_ccif": {"f": spec_f, "db": spec_db},
            "tone_15k": {"f": spec_f, "db": spec_db},
            "jtest": {"f": jtest_f, "db": jtest_db},
            "impulse": {"fs": 352800.0, "h": h, "center": 128.0, "output_rate": 352800},
            "step": {"fs": 352800.0, "s": s, "center": 64.0},
            "filter": {"f": flt_f, "mag_db": flt_db},
            "group_delay": {"f": f_log, "gd_us": gd_us},
            "density": {"t": t_d, "min": t_min, "max": t_max, "mean": t_mean},
            "imd_sweep": {
                "ccif_centre": [10000.0, 13000.0, 16000.0, 19500.0],
                "ccif_db": [-128.0, -126.0, -124.0, -122.0],
                "smpte_level": [-60.0, -30.0, -12.0, 0.0],
                "smpte_db": [-75.0, -105.0, -122.0, -124.0]
            },
            "alias": {"tone": [25000.0, 40000.0, 60000.0, 80000.0], "image_db": [-110.0, -135.0, -142.0, -145.0], "nyquist": 22050.0},
            "image_rejection": {"tone": [25000.0, 40000.0, 60000.0, 80000.0], "image_db": [-112.0, -136.0, -144.0, -146.0], "nyquist": 22050.0},
            "overload": {"t_ms": t_ov, "rms_db": r_ov, "base_db": -135.0, "burst_start_ms": -50.0}
        }
    })
}

fn assert_valid_svg(svg: &str, key: &str) {
    assert!(!svg.is_empty(), "{key}: empty SVG");
    assert!(svg.starts_with("<svg"), "{key}: missing <svg header");
    assert!(
        svg.trim_end().ends_with("</svg>"),
        "{key}: missing </svg> trailer"
    );
    assert!(
        svg.contains(&format!("width=\"{PLOT_WIDTH}\"")),
        "{key}: wrong width"
    );
    assert!(
        svg.contains(&format!("height=\"{PLOT_HEIGHT}\"")),
        "{key}: wrong height"
    );
    assert!(
        svg.contains("Measured with audioproof"),
        "{key}: missing footer provenance"
    );
}

fn sha256_hex(s: &str) -> String {
    let digest = Sha256::digest(s.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

macro_rules! plot_test {
    ($name:ident, $key:expr) => {
        #[test]
        fn $name() {
            let dir = temp_dir($key);
            let res = sample_result();
            let svg = plots::render_plot($key, &res)
                .unwrap()
                .expect(concat!($key, " should render"));
            assert_valid_svg(&svg, $key);
            let path = dir.join(concat!($key, ".svg"));
            std::fs::write(&path, &svg).unwrap();
            let meta = std::fs::metadata(&path).unwrap();
            assert!(
                meta.len() > 500,
                "{}: SVG file unexpectedly small ({} bytes)",
                $key,
                meta.len()
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    };
}

plot_test!(renders_fr, "fr");
plot_test!(renders_noise, "noise");
plot_test!(renders_noise_wide, "noise_wide");
plot_test!(renders_levels, "levels");
plot_test!(renders_linearity, "linearity");
plot_test!(renders_thdn_freq, "thdn_freq");
plot_test!(renders_spectrum_1k, "spectrum_1k");
plot_test!(renders_multitone, "multitone");
plot_test!(renders_imd_smpte, "imd_smpte");
plot_test!(renders_imd_ccif, "imd_ccif");
plot_test!(renders_tone_15k, "tone_15k");
plot_test!(renders_jtest, "jtest");
plot_test!(renders_impulse, "impulse");
plot_test!(renders_step, "step");
plot_test!(renders_filter, "filter");
plot_test!(renders_group_delay, "group_delay");
plot_test!(renders_density, "density");
plot_test!(renders_imd_sweep, "imd_sweep");
plot_test!(renders_alias, "alias");
plot_test!(renders_image_rejection, "image_rejection");
plot_test!(renders_overload, "overload");
plot_test!(renders_rate_table, "rate_table");

#[test]
fn render_all_writes_every_plot() {
    let dir = temp_dir("all");
    let res = sample_result();
    let written = plots::render_all(&res, &dir).unwrap();
    assert_eq!(written.len(), PLOT_KEYS.len());
    for key in PLOT_KEYS {
        let p = dir.join(format!("{key}.svg"));
        assert!(p.exists(), "missing {key}.svg");
        assert!(std::fs::metadata(&p).unwrap().len() > 500);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn absent_plot_returns_none() {
    let empty = json!({"metrics": {}, "plots": {}});
    assert!(plots::render_plot("fr", &empty).unwrap().is_none());
    assert!(plots::render_plot("rate_table", &empty).unwrap().is_none());
}

#[test]
fn golden_fr_svg_hash() {
    let res = sample_result();
    let svg1 = plots::render_plot("fr", &res).unwrap().unwrap();
    let svg2 = plots::render_plot("fr", &res).unwrap().unwrap();
    assert_eq!(svg1, svg2, "SVG rendering must be deterministic");
    // the picture names the version of the program; a new version is no new picture
    let version = concat!("audioproof ", env!("CARGO_PKG_VERSION"));
    assert!(svg1.contains(version));
    // the hash is from the time of the old name: with it put back, the picture has not moved by one byte
    let old = svg1
        .replace(version, "dsd-measure 0.1.0")
        .replace("dsd-toolbox/audioproof", "dsd-toolbox/dsd-measure");
    let h1 = sha256_hex(&old);
    assert_eq!(
        h1, "82e4819c1bc8eb0ab21f4a99a4b916e8cdbe5e857aae5c1ec391562aaff8cc2d",
        "golden fr.svg SHA-256 changed (computed {h1})"
    );
}

/// The `cx`, `cy` of every marker in the SVG.
fn markers(svg: &str) -> Vec<(String, String)> {
    let attr = |tag: &str, name: &str| {
        let from = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
        tag[from..].split('"').next().unwrap().to_string()
    };
    svg.split("<circle")
        .skip(1)
        .map(|tag| (attr(tag, "cx"), attr(tag, "cy")))
        .collect()
}

#[test]
fn a_value_outside_the_axis_has_no_marker_on_the_edge() {
    // Plot, data object, array, index of the changed value, a value outside the axis.
    for (key, data, array, i, value) in [
        ("fr", "fr", "mag_db", 4, 2.5),
        ("fr", "fr", "mag_db", 4, -9.0),
        ("levels", "levels", "thdn_db", 2, 12.0),
        ("levels", "levels", "level", 0, -140.0),
        ("linearity", "levels", "error_db", 1, 7.0),
        ("thdn_freq", "thdn_freq", "thdn_db", 4, -50.0),
        ("thdn_freq", "thdn_freq", "thdn_db", 9, -50.0),
        ("multitone", "multitone", "tone_db", 1, -3.0),
        ("imd_sweep", "imd_sweep", "ccif_db", 1, -40.0),
        ("imd_sweep", "imd_sweep", "smpte_db", 0, -40.0),
        ("alias", "alias", "image_db", 0, -20.0),
        ("image_rejection", "image_rejection", "image_db", 3, -190.0),
    ] {
        let mut res = sample_result();
        let before = markers(&plots::render_plot(key, &res).unwrap().unwrap());
        res["plots"][data][array][i] = json!(value);
        let after = markers(&plots::render_plot(key, &res).unwrap().unwrap());
        assert_eq!(after.len() + 1, before.len(), "{key} {array} {value}");
        assert!(
            after.iter().all(|m| before.contains(m)),
            "{key} {array} {value}: a marker moved"
        );
    }
}

#[test]
fn a_series_outside_the_axis_draws_no_line() {
    const SERIES: &str = "#0072B2";
    let mut res = sample_result();
    let svg = plots::render_plot("noise_wide", &res).unwrap().unwrap();
    assert!(svg.contains(SERIES));
    res["plots"]["noise_wide"]["dbfs_hz"] =
        json!([-20.0, -20.0, -20.0, -20.0, -20.0, -20.0, -20.0]);
    let svg = plots::render_plot("noise_wide", &res).unwrap().unwrap();
    assert!(!svg.contains(SERIES));
}

#[test]
fn a_reference_line_outside_the_axis_is_left_out() {
    let mut res = sample_result();
    let svg = plots::render_plot("thdn_freq", &res).unwrap().unwrap();
    assert!(svg.contains("reference floor"));
    res["metrics"]["reference_floor"]["chain"]["thdn_db"] = json!(-40.0);
    let svg = plots::render_plot("thdn_freq", &res).unwrap().unwrap();
    assert!(!svg.contains("reference floor"));
}

/// Points outside the fixed axes are not drawn, and the plot says how many.
#[test]
fn a_plot_says_how_many_points_it_does_not_show() {
    let data = |loud: f64| json!({"metrics": {}, "plots": {"noise": {"f": [20.0, 100.0, 1000.0, 10000.0], "dbfs_hz": [-150.0, -151.0, loud, loud]}}});
    let svg = |loud: f64| plots::render_plot("noise", &data(loud)).unwrap().unwrap();
    assert!(svg(-40.0).contains("2 of 4 points lie outside the axes"));
    assert!(!svg(-140.0).contains("outside the axes"));
}

//! M2 against the recorded Python 0.1.4 results: stimuli, file I/O, NTF design, interpolation, modulator, encode.
mod common;
use common::*;
use dsd_measure::dsd::{self, DsdFile, Kind};
use dsd_measure::modulator::*;
use dsd_measure::{signals as sg, wav};

fn f(c: &serde_json::Value, k: &str) -> f64 {
    c["args"][k].as_f64().unwrap()
}
fn u(c: &serde_json::Value, k: &str) -> usize {
    c["args"][k].as_u64().unwrap() as usize
}

#[test]
fn stimuli() {
    let v = Vectors::load("m2");
    for c in v.of("sine") {
        check(
            "sine",
            &sg::sine(
                f(c, "f"),
                f(c, "level"),
                f(c, "fs"),
                u(c, "n"),
                f(c, "phase"),
            ),
            &v.out(c, "y"),
            1e-15,
        );
    }
    for c in v.of("coherent_freq") {
        let g = sg::coherent_freq(f(c, "f"), f(c, "fs"), u(c, "nfft"));
        assert_eq!(g, f(c, "out"), "coherent_freq({})", f(c, "f"));
    }
    for c in v.of("with_lead") {
        let y = sg::with_lead(&v.inp(c, "x"), f(c, "fs"), 0.5, 0.1, 0.05);
        check("with_lead", &y, &v.out(c, "y"), 1e-15);
    }
    for c in v.of("trim") {
        check(
            "trim",
            &sg::trim(&v.inp(c, "x"), f(c, "fs"), 0.5, 0.1),
            &v.out(c, "y"),
            0.0,
        );
    }
    for c in v.of("sweep") {
        let (x, inv) = sg::sweep(
            f(c, "f0"),
            f(c, "f1"),
            f(c, "level"),
            f(c, "fs"),
            f(c, "dur"),
        );
        check("sweep x", &x, &v.out(c, "x"), 2e-12); // numpy exp differs from libm by 1 ulp; sin of a large argument amplifies it
        check("sweep inv", &inv, &v.out(c, "inv"), 2e-12);
    }
    for c in v.of("impulse") {
        check(
            "impulse",
            &sg::impulse(100, dsd_measure::levels::ref_dbfs(), None),
            &v.out(c, "y"),
            0.0,
        );
    }
    for c in v.of("step") {
        check(
            "step",
            &sg::step(100, dsd_measure::levels::ref_dbfs(), None),
            &v.out(c, "y"),
            0.0,
        );
    }
    for c in v.of("two_tone") {
        check(
            "two_tone",
            &sg::two_tone(1000.0, 1100.0, -10.0, -12.0, f(c, "fs"), 600),
            &v.out(c, "y"),
            1e-15,
        );
    }
    let r = dsd_measure::levels::ref_dbfs();
    for c in v.of("smpte") {
        check(
            "smpte",
            &sg::smpte(f(c, "fs"), 700, 4096, r).0,
            &v.out(c, "y"),
            1e-15,
        );
    }
    for c in v.of("ccif") {
        check(
            "ccif",
            &sg::ccif(f(c, "fs"), 700, 4096, 19000.0, 20000.0, r).0,
            &v.out(c, "y"),
            1e-15,
        );
    }
    for c in v.of("tone_15k") {
        check(
            "tone_15k",
            &sg::tone_15k(f(c, "fs"), 700, 4096, -12.0).0,
            &v.out(c, "y"),
            1e-15,
        );
    }
    for c in v.of("multitone_freqs") {
        let (fr, bins) = sg::multitone_freqs(f(c, "fs"), u(c, "nfft"));
        check("multitone freqs", &fr, &v.out(c, "f"), 1e-15);
        assert_eq!(
            bins.iter().map(|&b| b as f64).collect::<Vec<_>>(),
            v.out(c, "bins")
        );
    }
    for c in v.of("multitone_standard") {
        let (x, fr, bins) = sg::multitone_standard(r, Some(4096), None);
        check("multitone_standard", &x, &v.out(c, "y"), 1e-14);
        check("multitone f", &fr, &v.out(c, "f"), 0.0);
        assert_eq!(
            bins.iter().map(|&b| b as f64).collect::<Vec<_>>(),
            v.out(c, "bins")
        );
    }
    for c in v.of("jtest") {
        check("jtest", &sg::jtest(1000, 24, -3.0), &v.out(c, "y"), 1e-15);
    }
    for c in v.of("level_steps") {
        let (x, marks) = sg::level_steps(1000.0, 8000.0, 1 << 12, -6.0, -18.0, 3.0, 0.01);
        check("level_steps", &x, &v.out(c, "y"), 1e-15);
        assert_eq!(marks.len(), c["args"]["marks"].as_array().unwrap().len());
    }
    for c in v.of("polarity_pulse") {
        check(
            "polarity_pulse",
            &sg::polarity_pulse(4096, r),
            &v.out(c, "y"),
            1e-15,
        );
    }
    for c in v.of("peak_sine") {
        check(
            "peak_sine",
            &sg::peak_sine(1000.0, f(c, "fs"), 300),
            &v.out(c, "y"),
            1e-15,
        );
    }
}

fn hexs(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

#[test]
fn wav_aiff_roundtrip() {
    let v = Vectors::load("m2");
    for c in v.of("wav") {
        let file = v.bytes(&c["file_u8"]);
        let (back, rate) = dsd_measure::pcm::PcmStream::new(Box::new(std::io::Cursor::new(file)))
            .unwrap()
            .read_all()
            .unwrap();
        assert_eq!(rate, 48000);
        let flat: Vec<f64> = back.iter().flatten().cloned().collect();
        check(
            c["args"]["subtype"].as_str().unwrap(),
            &flat,
            &v.out(c, "back"),
            0.0,
        );
        // writing the same data gives the same bytes
        let data = v.inp(c, "data");
        let chans: Vec<Vec<f64>> = data.chunks(300).map(|c| c.to_vec()).collect();
        let tmp = std::env::temp_dir().join(format!(
            "dsdm-{}.wav",
            c["args"]["subtype"].as_str().unwrap()
        ));
        wav::write_wav(
            &tmp,
            &chans,
            48000,
            wav::Subtype::parse(c["args"]["subtype"].as_str().unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            hexs(&std::fs::read(&tmp).unwrap()),
            c["args"]["sha256"].as_str().unwrap(),
            "{} bytes",
            c["args"]["subtype"]
        );
    }
    for c in v.of("aiff") {
        let (back, _) = dsd_measure::pcm::PcmStream::new(Box::new(std::io::Cursor::new(
            v.bytes(&c["file_u8"]),
        )))
        .unwrap()
        .read_all()
        .unwrap();
        let flat: Vec<f64> = back.iter().flatten().cloned().collect();
        check(
            c["args"]["kind"].as_str().unwrap(),
            &flat,
            &v.out(c, "back"),
            0.0,
        );
    }
}

#[test]
fn dsd_files() {
    let v = Vectors::load("m2");
    for c in v.of("dsdfile") {
        let kind = if c["args"]["kind"] == "dsf" {
            Kind::Dsf
        } else {
            Kind::Dff
        };
        let nb = u(c, "nb");
        let packed: Vec<u8> = v.inp(c, "bits").iter().map(|x| *x as u8).collect();
        let all: Vec<i8> = (0..2 * nb)
            .map(|i| {
                if (packed[i / 8] >> (i % 8)) & 1 == 1 {
                    1
                } else {
                    -1
                }
            })
            .collect();
        let bits = vec![all[..nb].to_vec(), all[nb..].to_vec()];
        let tmp =
            std::env::temp_dir().join(format!("dsdm-t.{}", c["args"]["kind"].as_str().unwrap()));
        dsd::write_file(&tmp, kind, &bits, 2822400).unwrap();
        let written = std::fs::read(&tmp).unwrap();
        let want = v.bytes(&c["file_u8"]);
        let first = written.iter().zip(&want).position(|(a, b)| a != b);
        println!("{:?} vs {:?}", &written[92..100], &want[92..100]);
        assert!(
            written == want,
            "file bytes: len {} vs {}, first difference at {:?}",
            written.len(),
            want.len(),
            first
        );
        assert_eq!(hexs(&written), c["args"]["sha256"].as_str().unwrap());
        let f = DsdFile::open(&tmp).unwrap();
        assert_eq!(
            (f.channels, f.rate as u64, f.samples),
            (u(c, "ch"), 2822400, u(c, "samples"))
        );
        assert_eq!(
            f.bits(0, 0, f.samples).unwrap(),
            v.bits(&c["bits0"], f.samples)
        );
        assert_eq!(
            f.bits(1, 77, 9000).unwrap(),
            v.bits(&c["bits1_range"], 9000 - 77)
        );
    }
    let conv = v.cases.iter().find(|c| c["fn"] == "convert").unwrap();
    let (a, b) = (
        std::env::temp_dir().join("dsdm-t.dsf"),
        std::env::temp_dir().join("dsdm-t.dff"),
    );
    let (ca, cb) = (
        std::env::temp_dir().join("dsdm-c.dff"),
        std::env::temp_dir().join("dsdm-c.dsf"),
    );
    dsd::convert(&a, &ca, Kind::Dff).unwrap();
    dsd::convert(&b, &cb, Kind::Dsf).unwrap();
    println!(
        "dsf->dff equals written dff: {}",
        std::fs::read(&ca).unwrap() == std::fs::read(&b).unwrap()
    );
    println!(
        "dff->dsf equals written dsf: {}",
        std::fs::read(&cb).unwrap() == std::fs::read(&a).unwrap()
    );
    assert_eq!(
        dsd::sha256_path(&ca).unwrap(),
        conv["args"]["dsf_to_dff"].as_str().unwrap()
    );
    // Python's convert pads a DSF with zero bits (a -100 % burst, the thing write_dsf avoids); this port
    // pads with the idle pattern like write_dsf, so only the pad bytes differ from the recorded hash.
    assert_eq!(std::fs::read(&cb).unwrap(), std::fs::read(&a).unwrap());
    assert_ne!(
        dsd::sha256_path(&cb).unwrap(),
        conv["args"]["dff_to_dsf"].as_str().unwrap()
    );
}

/// The designs in use are the Python tool's stored numbers, bit for bit, at every rate of the ladders.
#[test]
fn stored_ntf_is_pythons() {
    let set: serde_json::Value = serde_json::from_str(include_str!("../data/ntf.json")).unwrap();
    let designs = set["designs"].as_array().unwrap();
    assert_eq!(designs.len(), 44);
    let hex = |x: f64| {
        let bits = x.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i64 - 1023;
        let sign = if x < 0.0 { "-" } else { "" };
        format!("{sign}0x1.{:013x}p{exp:+}", bits & ((1 << 52) - 1))
    };
    for d in designs {
        let (b, a) = design_ntf(
            d["order"].as_u64().unwrap() as usize,
            d["hinf"].as_f64().unwrap(),
            d["fs"].as_f64().unwrap(),
            20000.0,
        );
        for (got, want) in [(&b, &d["b"]), (&a, &d["a"])] {
            let got: Vec<String> = got.iter().map(|&x| hex(x)).collect();
            assert_eq!(serde_json::json!(got), *want);
        }
    }
}

/// The data files are copies, so that the crate can be packaged alone: hold them equal to the Python tool's.
#[test]
fn shared_data_files_equal_the_python_tools() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let python = here.join("../../../src/dsd_measure/data");
    if !python.is_dir() {
        return; // the crate on its own
    }
    for f in ["ntf.json", "chain_range.json", "multitone32.json"] {
        let (ours, theirs) = (here.join("data").join(f), python.join(f));
        assert!(
            std::fs::read(&ours).unwrap() == std::fs::read(&theirs).unwrap(),
            "{f} differs from the Python tool's"
        );
    }
}

#[test]
fn ntf_design() {
    let v = Vectors::load("m2");
    for c in v.of("design_ntf") {
        let (b, a) = compute_ntf(u(c, "order"), f(c, "hinf"), f(c, "rate"), 20000.0);
        check(
            &format!("ntf b {}", c["args"]["order"]),
            &b,
            &v.out(c, "b"),
            1e-12,
        );
        check(
            &format!("ntf a {}", c["args"]["order"]),
            &a,
            &v.out(c, "a"),
            1e-12,
        );
    }
}

#[test]
fn interpolation() {
    let v = Vectors::load("m2");
    for c in v.of("stage_filter") {
        let h = &stage_filters(&[u(c, "L")], 160.0)[0].1;
        let _ = h;
    }
    for (d, fft) in v.of("interpolate_direct").zip(v.of("interpolate_fft")) {
        let y = interpolate(&v.inp(d, "x"), u(d, "ratio")).unwrap();
        check("interpolate vs direct", &y, &v.out(d, "y"), 1e-13);
        check("interpolate vs fft", &y, &v.out(fft, "y"), 1e-13);
    }
}

#[test]
fn modulator_bit_identical() {
    let v = Vectors::load("m2");
    for c in v.of("modulate") {
        let (u_, b, a) = (v.inp(c, "u"), v.inp(c, "b"), v.inp(c, "a"));
        let order = a.len() - 1;
        let mut st = DsmState::new(order);
        let mut bits = vec![0i8; u_.len()];
        let mut wmax = 0.0;
        let split = if u_.len() >= 100000 { 60000 } else { u_.len() };
        let o1 = dsm_run(
            &u_[..split],
            &mut bits[..split],
            &b,
            &a,
            &mut st,
            2.0,
            &mut wmax,
        );
        let o2 = dsm_run(
            &u_[split..],
            &mut bits[split..],
            &b,
            &a,
            &mut st,
            2.0,
            &mut wmax,
        );
        assert_eq!(bits, v.bits(&c["bits"], u_.len()), "bitstream differs");
        assert_eq!(o1 + o2, c["args"]["over_total"].as_u64().unwrap());
        println!("wmax {} vs {}", wmax, c["args"]["wmax"].as_f64().unwrap());
        assert_eq!(wmax, c["args"]["wmax"].as_f64().unwrap());
        println!(
            "modulate order {order}: {} bits identical, overload {}",
            u_.len(),
            o1 + o2
        );
    }
}

#[test]
fn encode_vs_python() {
    let v = Vectors::load("m2");
    for c in v.of("encode") {
        let x = v.inp(c, "x");
        let fs = u(c, "fs") as u32;
        let (bits, info) = encode(&x, fs, 2822400, None, 1.0).unwrap();
        let py = v.bits(&c["bits"], bits.len());
        let same = bits.iter().zip(&py).filter(|(a, b)| a == b).count();
        println!(
            "encode {fs}: agreement {:.6} {} {}",
            same as f64 / bits.len() as f64,
            info.ntf,
            info.overload_samples
        );
        assert_eq!(info.ntf, c["args"]["info"]["ntf"].as_str().unwrap());
        assert_eq!(
            info.overload_samples,
            c["args"]["info"]["overload_samples"].as_u64().unwrap()
        );
        // the stream is chaotic: bits may differ after interpolation rounding; the sine must still be in it
        let mean = |b: &[i8]| b.iter().map(|&v| v as f64).sum::<f64>() / b.len() as f64;
        assert!((mean(&bits) - mean(&py)).abs() < 0.01);
        // the wanted tone must have the same amplitude in both streams (1 part in 1e3 here)
        let f0 = if fs == 44100 { 1000.0 } else { 997.0 };
        let tone = |b: &[i8]| {
            let w = 2.0 * std::f64::consts::PI * f0 / 2822400.0;
            let (mut re, mut im) = (0.0, 0.0);
            for (n, &v) in b.iter().enumerate() {
                re += v as f64 * (w * n as f64).cos();
                im += v as f64 * (w * n as f64).sin();
            }
            re.hypot(im) / b.len() as f64 * 2.0
        };
        let (a, b) = (tone(&bits), tone(&py));
        println!("encode {fs}: tone amplitude rust {a:.6} python {b:.6}");
        assert!(((a - b) / b).abs() < 1e-3);
    }
}

//! `onebit`: the impulse response of a DSD decoder, against filters whose response is known.

use audioproof::analyse::{group_delay_us, impulse_metrics, response_from_impulse};
use audioproof::control::NoControl;
use audioproof::dsd::DsdFile;
use audioproof::onebit::{response, Plan, Response};
use audioproof::rng::Pcg64;

/// A decoder with a known filter: the output sample `m` is the sum of the bits times `f`, which begins `lead` bits before it.
fn decode(bits: &[i8], f: &[f64], dsd: u32, out: u32) -> Vec<f64> {
    let g = |mut a: u64, mut b: u64| {
        while b > 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let k = g(dsd as u64, out as u64);
    let (p, q) = (dsd as u64 / k, out as u64 / k);
    let n = bits.len() as u64 * q / p;
    (0..n)
        .map(|m| {
            // only the samples that lie on a bit are read by the measurement; the others may be anything
            if m % q != 0 {
                return f64::NAN;
            }
            let at = (m / q * p) as usize;
            (0..f.len().min(at + 1))
                .map(|i| f[i] * bits[at - i] as f64)
                .sum()
        })
        .collect()
}

/// A windowed sinc, `n` taps, with its corner at `fc`. `n` is odd: linear phase about its middle.
fn sinc(n: usize, fc: f64, fs: f64) -> Vec<f64> {
    let mid = (n / 2) as f64;
    let h: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 - mid;
            let x = 2.0 * std::f64::consts::PI * fc / fs * t;
            let w = (std::f64::consts::PI * t / n as f64).cos().powi(4);
            w * if t == 0.0 { 1.0 } else { x.sin() / x }
        })
        .collect();
    let s: f64 = h.iter().sum();
    h.iter().map(|v| v / s).collect()
}

fn round(y: &mut [f64], bits: i32) {
    let q = 2f64.powi(bits - 1);
    y.iter_mut().for_each(|v| *v = (*v * q).round() / q);
}

fn measure(f: &[f64], out: u32, spoil: impl Fn(usize, &mut Vec<f64>)) -> Result<Response, String> {
    let plan = Plan::new(2_822_400, out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let [p, t] = ["plain.dsf", "turned.dsf"].map(|n| dir.path().join(n));
    let bits = plan.write(&p, &t, &NoControl).unwrap();
    let read = |p| {
        let d = DsdFile::open(p).unwrap();
        d.bits(0, 0, d.samples).unwrap()
    };
    let (p, t) = (read(&p), read(&t));
    // the bits that were turned, and no other
    let turned: Vec<i8> = p
        .iter()
        .zip(&t)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| *a)
        .collect();
    assert!(turned == bits && !bits.is_empty() && p.len() == t.len());
    let mut a = decode(&p, f, 2_822_400, out);
    let mut b = decode(&t, f, 2_822_400, out);
    spoil(0, &mut a);
    spoil(1, &mut b);
    response(&plan, &bits, &a, &b, (f.len() / 2) as f64 / 2_822_400.0).map_err(|e| e.to_string())
}

/// The value of the measured response `i` bits after the bit.
fn at(r: &Response, i: usize) -> f64 {
    let k = i as isize - r.start;
    if k < 0 || k as usize >= r.h.len() {
        0.0
    } else {
        r.h[k as usize]
    }
}

#[test]
fn the_response_is_the_filter_at_every_output_rate() {
    let f = sinc(1601, 30_000.0, 2_822_400.0);
    let peak = f[800];
    for out in [44_100, 88_200, 352_800, 48_000, 96_000] {
        let r = measure(&f, out, |_, _| {}).unwrap();
        let worst = (0..f.len()).fold(0.0f64, |m, i| m.max((at(&r, i) - f[i]).abs()));
        assert!(worst < 1e-12 * peak.abs().max(1.0), "{out}: {worst:e}");
        assert!(r.floor_db() < -180.0, "{out}: {}", r.floor_db());
    }
}

/// Rounding to 24 and 16 bits, with random dither: the error the measurement states is the one it has.
#[test]
fn the_error_that_is_stated_is_the_real_one() {
    let f = sinc(1601, 30_000.0, 2_822_400.0);
    for (bits, dither, floor) in [(24, false, -95.0), (24, true, -90.0), (16, true, -40.0)] {
        let r = measure(&f, 88_200, |i, y| {
            if dither {
                let mut g = Pcg64::seed(100 + i as u64);
                let q = 2f64.powi(1 - bits);
                y.iter_mut()
                    .for_each(|v| *v += (g.random() - g.random()) * q);
            }
            round(y, bits);
        })
        .unwrap();
        let d: Vec<f64> = (0..f.len()).map(|i| at(&r, i) - f[i]).collect();
        let rms = (d.iter().map(|v| v * v).sum::<f64>() / d.len() as f64).sqrt();
        println!(
            "{bits} bits, dither {dither}: floor {:.1} dB, error {:e}, real {rms:e}",
            r.floor_db(),
            r.error
        );
        assert!(
            (0.8..1.25).contains(&(rms / r.error)),
            "{bits}: {rms:e} for {:e}",
            r.error
        );
        assert!(r.floor_db() < floor, "{bits}: {}", r.floor_db());
    }
}

/// Ringing, corners and group delay of a filter whose values are known, read from a 24-bit output.
#[test]
fn ringing_corners_and_group_delay_are_those_of_the_filter() {
    let f = sinc(2401, 40_000.0, 2_822_400.0);
    let fs = 2_822_400.0;
    let r = measure(&f, 88_200, |_, y| round(y, 24)).unwrap();
    let (got, want) = (
        impulse_metrics(&r.h, fs, -80.0),
        impulse_metrics(&f, fs, -80.0),
    );
    for k in ["pre_ringing_samples", "post_ringing_samples"] {
        let (g, w) = (got[k].as_f64().unwrap(), want[k].as_f64().unwrap());
        // one lobe of this filter is 35 to 45 bits long; whether the last one just passes the line is up to the rounding
        assert!((g - w).abs() <= 45.0 && w > 200.0, "{k}: {g} for {w}");
    }
    let corner = |h: &[f64], db: f64| {
        let (fr, mag, _) = response_from_impulse(h, fs, 1 << 20);
        let k = mag.iter().position(|m| *m < -db).unwrap();
        fr[k]
    };
    for db in [0.1, 3.0, 60.0] {
        let (g, w) = (corner(&r.h, db), corner(&f, db));
        assert!((g - w).abs() < 0.001 * w, "-{db} dB: {g} for {w}");
    }
    let (fr, gd) = group_delay_us(&r.h, fs, 1 << 17);
    for (x, g) in fr
        .iter()
        .zip(&gd)
        .filter(|(x, _)| (1000.0..20_000.0).contains(*x))
    {
        assert!(g.abs() < 0.05, "{x} Hz: {g} us");
    }
}

/// Minimum phase, a delay and inverted polarity.
#[test]
fn a_filter_that_only_rings_afterwards_is_seen_as_such() {
    let f: Vec<f64> = (0..3000)
        .map(|i| -(-(i as f64) / 120.0).exp() * (i as f64 / 25.0).sin())
        .collect();
    let r = measure(&f, 88_200, |_, y| round(y, 24)).unwrap();
    let m = impulse_metrics(&r.h, 2_822_400.0, -60.0);
    assert_eq!(m["filter_type"], "minimum phase", "{m}");
    assert!(r.h.iter().sum::<f64>() < 0.0);
}

/// What does not follow single bits gives no figure.
#[test]
fn a_converter_that_cannot_be_measured_is_refused() {
    let f = sinc(1601, 30_000.0, 2_822_400.0);
    let e = measure(&f, 88_200, |_, y| y.fill(0.0)).err().unwrap();
    assert!(e.contains("single bits do not come through"), "{e}");
    // Noise far above the response, whose peak is 0.02. With a tenth of it the peak is 6 to 9 times the error and the limit is 8:
    // the answer then hangs on which bits are turned, and those differ from one system's `sin` to another's.
    let e = measure(&f, 88_200, |i, y| {
        let mut g = Pcg64::seed(i as u64);
        y.iter_mut().for_each(|v| *v += 0.5 * (g.random() - 0.5));
    })
    .err()
    .unwrap();
    assert!(e.contains("single bits do not come through"), "{e}");
    let e = measure(&f, 88_200, |_, y| y.truncate(y.len() / 2))
        .err()
        .unwrap();
    assert!(e.contains("ends before"), "{e}");
    // one value that is not a number, and values whose squares are too large
    for spoil in [f64::NAN, f64::INFINITY, 1e200] {
        let e = measure(&f, 88_200, |i, y| {
            if i == 1 {
                y.iter_mut()
                    .skip(200_000)
                    .take(4000)
                    .for_each(|v| *v += spoil);
            }
        })
        .err()
        .unwrap();
        assert!(e.contains("not finite"), "{spoil}: {e}");
    }
    assert!(Plan::new(2_822_400, 0).is_err() && Plan::new(2_822_400, 44_101).is_err());
}

mod measured {
    use audioproof::control::{Control, NoControl};
    use audioproof::decode::to_rate;
    use audioproof::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
    use audioproof::error::Result;
    use audioproof::measure::measure_device;
    use audioproof::rng::Pcg64;
    use serde_json::Value;

    /// The built-in decoder with something done to its output; the second argument counts the runs.
    struct Spoilt(
        ReferenceDevice,
        fn(&mut Vec<f64>, u64),
        std::sync::atomic::AtomicU64,
        u32,
    );
    impl Device for Spoilt {
        fn name(&self) -> &str {
            "spoilt"
        }
        fn dsd_rate(&self) -> u32 {
            self.0.dsd_rate()
        }
        fn klass(&self) -> DeviceClass {
            DeviceClass::A
        }
        fn dsd_to_pcm(
            &self,
            d: &DsdOut,
            tag: &str,
            w: &mut Work,
            c: &dyn Control,
        ) -> Result<(Vec<Vec<f64>>, u32)> {
            let (mut y, mut fs) = self.0.dsd_to_pcm(d, tag, w, c)?;
            if self.3 != fs {
                // the built-in decoder has no output in the 48 kHz family
                for y in y.iter_mut() {
                    *y = to_rate(y, fs, self.3, 20_000.0)?;
                }
                fs = self.3;
            }
            let n = self.2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            y.iter_mut().for_each(|y| (self.1)(y, n));
            Ok((y, fs))
        }
    }

    fn impulse(dev: &dyn Device, in_rate: u32) -> Value {
        let only = ["impulse".to_string()];
        measure_device(dev, "tiny", in_rate, Some(&only), &NoControl).unwrap()
    }
    fn spoilt(out: u32, f: fn(&mut Vec<f64>, u64)) -> Value {
        let own = if out % 11_025 == 0 { out } else { 176_400 };
        let inner = ReferenceDevice::new_class_a(2_822_400, own);
        impulse(&Spoilt(inner, f, Default::default(), out), 88_200)
    }
    fn no_figure(m: &Value) {
        for k in [
            "pre_ringing_samples",
            "post_ringing_samples",
            "pre_ringing_ms",
            "post_ringing_ms",
            "filter_type",
        ] {
            assert!(m["impulse"][k].is_null(), "{k}: {m}");
        }
        for k in ["minus_0p1_db_hz", "minus_3_db_hz", "minus_60_db_hz"] {
            assert!(m["filter_summary"][k].is_null(), "{k}: {m}");
        }
        for k in ["at_1k", "at_10k", "at_20k"] {
            assert!(m["group_delay_us"][k].is_null(), "{k}: {m}");
        }
        for k in ["impulse", "filter_summary", "group_delay_us"] {
            assert_eq!(m[k]["measurable"], false, "{k}: {m}");
        }
        assert!(m["impulse"]["not_measurable_reason"].is_string());
    }

    /// The same filter at every output rate gives its corner; at 88.2 kHz and more the old method read noise.
    #[test]
    fn a_decoder_is_read_at_rates_of_both_families() {
        for out in [44_100, 88_200, 176_400, 48_000, 96_000] {
            let r = spoilt(out, |_, _| {});
            let m = &r["metrics"];
            assert_eq!(m["impulse"]["measurable"], true, "{out}: {m}");
            assert_eq!(m["impulse"]["filter_type"], "linear phase", "{out}");
            let corner = m["filter_summary"]["minus_3_db_hz"].as_f64().unwrap();
            assert!(
                corner > 20_000.0 && corner < 0.7 * out as f64,
                "{out}: {corner}"
            );
            let ringing = m["impulse"]["ringing"].as_array().unwrap();
            assert_eq!(ringing.len(), 3, "{out}: {m}");
            for p in ["impulse", "filter", "group_delay"] {
                assert!(r["plots"][p].is_object(), "{out}: {p}");
            }
        }
    }

    /// Noise of its own that is another in every run: no figure and no plot, and the reason.
    #[test]
    fn a_noisy_decoder_gives_no_figure_and_no_plot() {
        let r = spoilt(88_200, |y, n| {
            let mut g = Pcg64::seed(900 + n);
            y.iter_mut().for_each(|v| *v += 2e-4 * (g.random() - 0.5));
        });
        no_figure(&r["metrics"]);
        for p in ["impulse", "filter", "group_delay"] {
            assert!(r["plots"].get(p).is_none(), "{p}");
        }
    }

    /// A converter that switches its output off in silence is measured like any other.
    #[test]
    fn a_mute_on_silence_does_not_hide_the_filter() {
        let mute = |y: &mut Vec<f64>, _: u64| {
            if y.iter().all(|v| v.abs() < 1e-4) {
                y.fill(0.0);
            }
        };
        let (a, b) = (spoilt(88_200, mute), spoilt(88_200, |_, _| {}));
        assert_eq!(a["metrics"]["impulse"], b["metrics"]["impulse"]);
    }

    /// A modulator fed at 176.4 kHz is read at that rate, where the noise of its stream hides the impulse.
    #[test]
    fn a_modulator_whose_noise_hides_the_impulse_gives_no_figure() {
        let r = impulse(&ReferenceDevice::new(2_822_400), 176_400);
        no_figure(&r["metrics"]["reference_decoder_only"]);
        assert!(r["plots"].get("filter").is_none());
    }
}

//! The `resampler` command: a filter that is known in closed form reads as its formula says, and each planted fault is found.

use audioproof::control::NoControl;
use audioproof::device::Work;
use audioproof::error::Result;
use audioproof::pcm::PcmStream;
use audioproof::resampler::{measure_pair, run, table};
use audioproof::wav::{write_wav, Subtype};
use dsd_signal::fir::firwin_lowpass;
use dsd_signal::resample::{default_filter, resample_poly};
use dsd_signal::window::Window;
use serde_json::Value;
use std::f64::consts::PI;
use std::path::Path;

/// A short polyphase filter: about 0.1 dB of ripple near the edge and images that are far above every floor.
fn short_filter(x: &[f64], from: u32, to: u32) -> Vec<f64> {
    let (up, down, h) = default_filter(to as usize, from as usize);
    resample_poly(x, up, down, &h)
}

/// A long filter whose own images are below -140 dB, for faults that are small.
fn long_filter(x: &[f64], from: u32, to: u32) -> Vec<f64> {
    let (up, down, _) = default_filter(to as usize, from as usize);
    let widest = up.max(down);
    let h = firwin_lowpass(256 * widest + 1, 0.96 / widest as f64, Window::Kaiser(16.0));
    resample_poly(x, up, down, &h)
}

/// The gain of [`short_filter`] at `hz` before folding.
fn formula(from: u32, to: u32, hz: f64) -> f64 {
    let (up, _, h) = default_filter(to as usize, from as usize);
    let (mid, fs) = ((h.len() / 2) as f64, up as f64 * from as f64);
    h.iter()
        .enumerate()
        .map(|(i, v)| v * (2.0 * PI * hz * (i as f64 - mid) / fs).cos())
        .sum()
}

/// Measures the short filter followed by `fault`.
fn faulty(
    from: u32,
    to: u32,
    kind: Subtype,
    fault: impl Fn(Vec<f64>) -> Vec<f64>,
) -> Result<Value> {
    filtered(short_filter, from, to, kind, fault)
}

fn filtered(
    filter: impl Fn(&[f64], u32, u32) -> Vec<f64>,
    from: u32,
    to: u32,
    kind: Subtype,
    fault: impl Fn(Vec<f64>) -> Vec<f64>,
) -> Result<Value> {
    let converter = |i: &Path, o: &Path, rate: u32, _: &mut Work| {
        let (x, _) = PcmStream::open(i)?.read_all()?;
        write_wav(o, &[fault(filter(&x[0], from, to))], rate, kind)
    };
    measure_pair(&converter, from, to, &NoControl)
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn near(got: &Value, want: f64, within: f64, what: &str) {
    let got = num(got);
    assert!((got - want).abs() <= within, "{what}: {got}, not {want}");
}

/// Every point of the pass band and the stop band against the filter's own formula.
fn agrees_with_formula(from: u32, to: u32) {
    let r = faulty(from, to, Subtype::Float64, |y| y).unwrap();
    let k1 = num(&r["gain_db"]);
    near(&r["gain_db"], 0.0, 0.05, "gain");
    let want = |hz: f64| 20.0 * formula(from, to, hz).abs().max(1e-20).log10() - k1;
    let pass = r["pass_band"]["points"].as_array().unwrap();
    assert!(pass.len() > 60, "{} tones", pass.len());
    for p in pass {
        near(
            &p[1],
            want(num(&p[0])),
            1e-5,
            &format!("pass band at {}", p[0]),
        );
    }
    let stop = r["stop_band"]["points"].as_array().unwrap();
    assert!(stop.len() > 20, "{} points", stop.len());
    for s in stop {
        assert!(num(&s["floor_db"]) < -140.0, "{s}");
        let w = want(num(&s["hz"]));
        if w > -110.0 {
            near(&s["level_db"], w, 0.01, &format!("stop band {s}"));
        } else {
            assert!(num(&s["level_db"]) < -109.0, "{s}");
        }
    }
    for name in ["images", "aliases"] {
        let w = &r[name]["worst"];
        if !w.is_null() {
            near(
                &w["level_db"],
                want(num(&w["before_folding_hz"])),
                0.001,
                name,
            );
        }
    }
    // a linear-phase filter that is centred: no delay at any frequency
    near(&r["group_delay"]["at_1_khz_us"], 0.0, 0.001, "delay");
    near(&r["group_delay"]["variation_us"], 0.0, 0.001, "delay");
    assert!(
        num(&r["group_delay"]["error_us"]) < 0.01,
        "{}",
        r["group_delay"]["error_us"]
    );
    near(&r["impulse"]["peak_us"], 0.0, 0.0, "peak");
    assert_eq!(r["polarity_inverted"], false);
    assert_eq!(r["samples_too_many"], 0);
    assert!(num(&r["proof"]["largest_error_db"]) < -140.0);
}

#[test]
fn a_known_filter_reads_as_its_formula_44100_to_48000() {
    agrees_with_formula(44_100, 48_000);
}

#[test]
fn a_known_filter_reads_as_its_formula_96000_to_44100() {
    agrees_with_formula(96_000, 44_100);
}

#[test]
fn a_known_filter_reads_as_its_formula_at_whole_ratios() {
    agrees_with_formula(48_000, 96_000);
    agrees_with_formula(88_200, 44_100);
}

#[test]
fn a_whole_ratio_down_has_no_images_and_up_no_aliases() {
    let down = faulty(88_200, 44_100, Subtype::Float64, |y| y).unwrap();
    assert!(down["images"]["worst"].is_null() && down["aliases"]["worst"].is_object());
    let up = faulty(44_100, 88_200, Subtype::Float64, |y| y).unwrap();
    assert!(up["images"]["worst"].is_object() && up["aliases"]["worst"].is_null());
}

#[test]
fn delay_level_and_polarity_are_found() {
    let r = faulty(44_100, 48_000, Subtype::Float64, |y| {
        let mut z = vec![0.0; 480];
        z.extend(y[..y.len() - 480].iter().map(|v| v * -0.5));
        z
    })
    .unwrap();
    near(&r["group_delay"]["at_1_khz_us"], 10_000.0, 0.001, "delay");
    near(&r["group_delay"]["variation_us"], 0.0, 0.001, "variation");
    near(&r["impulse"]["peak_us"], 10_000.0, 0.001, "peak");
    near(&r["gain_db"], -6.0206, 0.05, "gain");
    assert_eq!(r["polarity_inverted"], true);
}

/// A first-order all-pass has a group delay that is known at every frequency.
#[test]
fn a_group_delay_that_varies_is_found() {
    let c = 0.5;
    let r = faulty(48_000, 44_100, Subtype::Float64, |y| {
        let (mut x1, mut y1) = (0.0, 0.0);
        y.iter()
            .map(|&x| {
                let out = c * x + x1 - c * y1;
                (x1, y1) = (x, out);
                out
            })
            .collect()
    })
    .unwrap();
    let points = r["group_delay"]["points"].as_array().unwrap();
    assert!(points.len() > 30);
    for p in points {
        let w = 2.0 * PI * num(&p[0]) / 44_100.0;
        let want = (1.0 - c * c) / (1.0 + c * c + 2.0 * c * w.cos()) * 1e6 / 44_100.0;
        near(&p[1], want, 0.002, &format!("group delay at {}", p[0]));
    }
    assert!(num(&r["group_delay"]["variation_us"]) > 10.0);
}

/// Multiplying the output by `1 + 2 e cos(2 pi 300 t)` puts an image 300 Hz to both sides of each tone, at the level `e`.
#[test]
fn a_small_image_is_found_where_it_was_put() {
    let clean = filtered(long_filter, 44_100, 48_000, Subtype::Float64, |y| y).unwrap();
    let r = filtered(long_filter, 44_100, 48_000, Subtype::Float64, |mut y| {
        for (m, v) in y.iter_mut().enumerate() {
            *v *= 1.0 + 2e-6 * (2.0 * PI * (m % 160) as f64 / 160.0).cos();
        }
        y
    })
    .unwrap();
    // the image of the lowest tones: nothing but the planted fault is there
    let sum = |r: &Value| r["images"]["sum_for_each_tone"][2]["level_db"].clone();
    near(&sum(&r), -120.0 + 3.0103, 0.1, "two images at -120 dB");
    assert!(num(&sum(&clean)) < -140.0, "{}", sum(&clean));
}

#[test]
fn a_16_bit_output_raises_the_floor_and_says_so() {
    let r = filtered(long_filter, 44_100, 48_000, Subtype::Pcm16, |y| y).unwrap();
    assert_eq!(r["output_format"]["bits"], 16);
    // rounding noise of 1/12 step squared, over the bins of the window (61 x 160 samples), relative to the tone; a tone
    // that repeats 2 or 4 times in the window has it in a half or a quarter of the bins, 3 or 6 dB higher
    let per_bin = 10.0 * (2f64.powi(-30) / 12.0 / (0.125 * 4880.0)).log10();
    for s in r["stop_band"]["points"].as_array().unwrap() {
        // the points are images of tones at 44100 Hz less this; the filter leaves tones up to 20 kHz as they are. Of a tone
        // that it takes down to a few steps the rounding error is no longer noise.
        let above = num(&s["floor_db"]) - per_bin;
        assert!(
            num(&s["hz"]) < 24_100.0 || (-1.0..7.0).contains(&above),
            "{above} dB: {s}"
        );
        assert_eq!(s["at_floor"], true, "{s}");
    }
    // the filter has no image at this level: the strongest of about 10000 bins of noise is not called one
    for w in ["worst", "worst_in_band"].map(|k| &r["images"][k]) {
        assert_eq!(w["at_floor"], true, "{w}");
    }
    near(&r["impulse"]["floor_db"], -90.3, 1.0, "impulse");
    near(&r["noise_and_distortion_db"], -92.0, 1.5, "all noise");
}

/// The filter takes tones above half the output rate below half a step, and rounding makes silence of them. That does not
/// show an attenuation of more than the 90.3 dB from the tone to half a step.
#[test]
fn an_alias_that_was_rounded_to_silence_is_not_called_absent() {
    let r = filtered(long_filter, 96_000, 44_100, Subtype::Pcm16, |y| y).unwrap();
    let stop = &r["stop_band"];
    // up to 48 kHz the points are aliases; from 73.9 kHz on they are images of tones in the pass band
    let points = stop["points"].as_array().unwrap();
    let aliases = points
        .iter()
        .filter(|s| (23_000.0..48_000.0).contains(&num(&s["hz"])));
    assert!(aliases.clone().count() > 20);
    for s in aliases {
        near(&s["floor_db"], -90.309, 0.01, "half a step");
        assert_eq!(s["at_floor"], true, "{s}");
    }
    assert!(num(&stop["down_100_db_from_hz"]) > 73_000.0, "{stop}");
    assert!(num(&stop["down_60_db_from_hz"]) < 23_000.0, "{stop}");
}

#[test]
fn a_converter_that_does_not_convert_is_an_error_never_a_figure() {
    let fails = |fault: &dyn Fn(Vec<f64>) -> Vec<f64>, words: &str| {
        let e = faulty(48_000, 44_100, Subtype::Float64, fault).unwrap_err();
        assert!(e.to_string().contains(words), "{words}: {e}");
    };
    fails(&|y| vec![0.0; y.len()], "the impulse is not in the output");
    fails(&|y| y[..y.len() / 2].to_vec(), "ends before the last tone");
    fails(&|y| y[..1000].to_vec(), "ends before the impulse response");
    fails(
        &|mut y| {
            y[40_000..].fill(0.0);
            y
        },
        "the 1 kHz tone is not in the output",
    );
    let same_rate = |i: &Path, o: &Path, _: u32, _: &mut Work| {
        std::fs::copy(i, o)?;
        Ok(())
    };
    let e = measure_pair(&same_rate, 48_000, 44_100, &NoControl).unwrap_err();
    assert!(e.to_string().contains("wrote 48000 Hz"), "{e}");
    let nothing = |_: &Path, _: &Path, _: u32, _: &mut Work| Ok(());
    let e = measure_pair(&nothing, 48_000, 44_100, &NoControl).unwrap_err();
    assert!(e.to_string().contains("wrote no output file"), "{e}");
}

#[test]
fn unusual_rates_work_and_impossible_ones_are_refused() {
    let r = run(None, &[(11_025, 8_000), (8_000, 44_100)], &NoControl).unwrap();
    assert_eq!(r["errors"].as_array().unwrap().len(), 0, "{}", r["errors"]);
    let r = run(None, &[(44_100, 44_101)], &NoControl).unwrap();
    assert!(r["errors"][0]["error"]
        .as_str()
        .unwrap()
        .contains("common divisor"));
    let e = run(
        Some("conv {input} {output}"),
        &[(44_100, 48_000)],
        &NoControl,
    )
    .unwrap_err();
    assert!(e.to_string().contains("{rate}"), "{e}");
}

#[test]
fn the_built_in_converter_is_clean() {
    let r = run(None, &[(44_100, 48_000), (48_000, 44_100)], &NoControl).unwrap();
    assert_eq!(r["class"], "D");
    for p in r["pairs"].as_array().unwrap() {
        near(&p["pass_band"]["lowest_db"], 0.0, 1e-4, "pass band");
        let from = num(&p["stop_band"]["down_100_db_from_hz"]);
        assert!(from < 22_600.0, "{from}");
        for name in ["images", "aliases"] {
            let w = &p[name]["worst_in_band"];
            assert!(w.is_null() || num(&w["level_db"]) < -140.0, "{name}: {w}");
        }
    }
    let text = table(&r);
    assert!(
        text.contains("44100 Hz to 48000 Hz") && text.contains("group delay"),
        "{text}"
    );
}

/// The command line runs a real program with the three placeholders and ends with status 1 when a pair is not measured.
#[cfg(all(unix, feature = "cli"))]
#[test]
fn a_command_is_measured() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n).to_str().unwrap().to_string();
    let x = audioproof::resampler::stimulus(44_100, 48_000).unwrap();
    let y = short_filter(&x, 44_100, 48_000);
    write_wav(Path::new(&path("48000")), &[y], 48_000, Subtype::Pcm24).unwrap();
    std::fs::write(
        path("conv"),
        "test -s \"$1\" && cp \"$(dirname \"$0\")/$3\" \"$2\"\n",
    )
    .unwrap();
    let go = |pairs: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args([
                "resampler",
                "--pairs",
                pairs,
                "-o",
                &path("r.json"),
                "--command",
            ])
            .arg(format!(
                "sh '{}' {{input}} {{output}} {{rate}}",
                path("conv")
            ))
            .output()
            .unwrap();
        let r: Value = serde_json::from_slice(&std::fs::read(path("r.json")).unwrap()).unwrap();
        (o.status.code(), String::from_utf8(o.stdout).unwrap(), r)
    };
    let (code, text, r) = go("44100:48000");
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(r["pairs"][0]["output_format"]["bits"], 24);
    assert!(text.contains("images"), "{text}");
    let (code, text, r) = go("44100:88200");
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("NOT MEASURED"), "{text}");
    assert!(r["pairs"].as_array().unwrap().is_empty());
}

/// The long filter on every channel, then `fault` on the channels together.
fn stereo_converter(
    kind: Subtype,
    fault: impl Fn(Vec<Vec<f64>>) -> Vec<Vec<f64>>,
) -> impl Fn(&Path, &Path, u32, &mut Work) -> Result<()> {
    move |i, o, rate, _| {
        let (x, from) = PcmStream::open(i)?.read_all()?;
        let y = x.iter().map(|c| long_filter(c, from, rate)).collect();
        write_wav(o, &fault(y), rate, kind)
    }
}

fn measured(kind: Subtype, fault: impl Fn(Vec<Vec<f64>>) -> Vec<Vec<f64>>) -> Value {
    measure_pair(&stereo_converter(kind, fault), 44_100, 48_000, &NoControl).unwrap()
}

/// A fault that leaves one channel alone, so that only a fault of two channels shows.
fn two(y: Vec<Vec<f64>>, f: impl Fn(&[f64], &[f64]) -> [Vec<f64>; 2]) -> Vec<Vec<f64>> {
    match y.as_slice() {
        [l, r] => f(l, r).to_vec(),
        _ => y,
    }
}

fn faults_of(r: &Value) -> String {
    r["channels"]["faults"].to_string()
}

#[test]
fn a_good_converter_of_two_channels_passes() {
    let r = measured(Subtype::Float64, |y| y);
    let c = &r["channels"];
    assert_eq!(c["tested"], true, "{c}");
    assert_eq!(c["order"], "as_given");
    assert_eq!(faults_of(&r), "[]");
    near(&c["delay_difference_us"], 0.0, 1e-3, "delay");
    for row in c["crosstalk"]["rows"].as_array().unwrap() {
        for side in ["right_to_left_db", "left_to_right_db"] {
            // nothing but what the dither of the quiet channel holds at that frequency
            assert!(row[side].as_f64().unwrap_or(-400.0) < -120.0, "{row}");
        }
    }
}

#[test]
fn swapped_mixed_and_copied_channels_are_faults() {
    let swapped = measured(Subtype::Float64, |mut y| {
        y.reverse();
        y
    });
    assert_eq!(swapped["channels"]["order"], "swapped");
    assert!(faults_of(&swapped).contains("swapped"));
    let mixed = measured(Subtype::Float64, |y| {
        two(y, |l, r| {
            let sum: Vec<f64> = l.iter().zip(r).map(|(a, b)| (a + b) / 2.0).collect();
            [sum.clone(), sum]
        })
    });
    assert_eq!(mixed["channels"]["order"], "mixed");
    assert!(faults_of(&mixed).contains("both inputs"));
    let copied = measured(Subtype::Float64, |y| {
        two(y, |l, _| [l.to_vec(), l.to_vec()])
    });
    assert_eq!(copied["channels"]["order"], "mixed");
    assert!(faults_of(&copied).contains("the right output the left input"));
}

/// 1 % of the right channel in the left one is -40 dB, and the channels are still in order.
#[test]
fn crosstalk_and_a_late_channel_are_read() {
    let r = measured(Subtype::Float64, |y| {
        two(y, |l, r| {
            [
                l.iter().zip(r).map(|(a, b)| a + 0.01 * b).collect(),
                r.to_vec(),
            ]
        })
    });
    let x = &r["channels"]["crosstalk"];
    assert_eq!(x["level_dbfs"], -20.0);
    let rows = x["rows"].as_array().unwrap();
    let hz: Vec<f64> = rows.iter().map(|r| r["hz"].as_f64().unwrap()).collect();
    assert_eq!((hz[0], hz[hz.len() - 1]), (20.0, 19_845.0));
    assert!(hz.contains(&997.0) && hz.windows(2).all(|w| w[1] <= 2.0 * w[0]));
    for row in rows {
        near(&row["right_to_left_db"], -40.0, 0.05, "crosstalk");
        assert!(
            row["left_to_right_db"].as_f64().unwrap_or(-400.0) < -120.0,
            "{row}"
        );
    }
    let late = measured(Subtype::Float64, |y| {
        two(y, |l, r| {
            let mut late = vec![0.0];
            late.extend_from_slice(&r[..r.len() - 1]);
            [l.to_vec(), late]
        })
    });
    near(
        &late["channels"]["delay_difference_us"],
        1e6 / 48_000.0,
        0.01,
        "delay",
    );
    assert!(faults_of(&late).contains("later"));
}

#[test]
fn a_converter_of_one_channel_is_not_tested_for_channels() {
    let r = faulty(44_100, 48_000, Subtype::Float64, |y| y).unwrap();
    let c = &r["channels"];
    assert_eq!(c["tested"], false, "{c}");
    assert!(c["why"].as_str().unwrap().contains("wrote 1"), "{c}");
    assert!(c.get("order").is_none() && c.get("faults").is_none());
}

/// The waveform of the second tone peaks at 1.41 of full scale, +2.98 dBFS.
#[test]
fn what_happens_above_full_scale_is_told_apart() {
    let each = |y: Vec<Vec<f64>>, f: &dyn Fn(f64) -> f64| -> Vec<Vec<f64>> {
        y.iter()
            .map(|c| c.iter().map(|&v| f(v)).collect())
            .collect()
    };
    let over = 20.0 * 1.41f64.log10();
    let kept = measured(Subtype::Float64, |y| y);
    let i = &kept["full_scale"]["inter_sample"];
    assert_eq!(i["result"], "above_full_scale", "{i}");
    near(&i["expected_peak_dbfs"], over, 0.02, "true peak");
    assert_eq!(kept["full_scale"]["sine"]["result"], "intact");
    // the part that is read holds no whole number of periods, and that must not count as distortion
    for key in ["sine", "inter_sample", "overload"] {
        let f = &kept["full_scale"][key];
        assert!(num(&f["thdn_db"]) < -120.0, "{key}: {f}");
    }

    let clipped = measured(Subtype::Float64, |y| each(y, &|v| v.clamp(-1.0, 1.0)));
    let i = &clipped["full_scale"]["inter_sample"];
    assert_eq!(i["result"], "clips", "{i}");
    near(&i["peak_dbfs"], 0.0, 1e-4, "peak of a clean clip");
    near(&i["expected_peak_dbfs"], over, 0.02, "true peak");

    let wrapped = measured(Subtype::Float64, |y| {
        each(y, &|v| (v + 1.0).rem_euclid(2.0) - 1.0)
    });
    assert_eq!(wrapped["full_scale"]["inter_sample"]["result"], "wraps");

    let low = measured(Subtype::Float64, |y| each(y, &|v| 0.7 * v));
    let i = &low["full_scale"]["inter_sample"];
    assert_eq!(i["result"], "keeps_headroom", "{i}");
    near(&i["gain_db"], 20.0 * 0.7f64.log10(), 0.01, "gain");

    // the overload signal of 6.6.8: a clean clip stays under the -14 dB it names, a wrap does not
    let i = &clipped["full_scale"]["overload"];
    assert_eq!(i["result"], "clips", "{i}");
    assert_eq!(i["above_rollover_limit"], false, "{i}");
    // a sine of amplitude a cut at 1: its power, and its part at the tone
    let a = 10f64.powf(3.0 / 20.0);
    let t = (1.0 / a).asin();
    let power = 2.0 / PI * (a * a / 2.0 * (t - t.sin() * t.cos()) + PI / 2.0 - t);
    let tone = 2.0 / PI * (a * t + t.cos());
    let thdn = 10.0 * ((power - tone * tone / 2.0) / power).log10();
    near(&i["thdn_db"], thdn, 0.02, "THD+N of a clipped sine");
    let i = &wrapped["full_scale"]["overload"];
    assert_eq!(
        (&i["result"], &i["above_rollover_limit"]),
        (&"wraps".into(), &true.into()),
        "{i}"
    );

    // a tone at a quarter of 96 kHz cannot be in an output of 44.1 kHz
    let down = measure_pair(
        &stereo_converter(Subtype::Float64, |y| y),
        96_000,
        44_100,
        &NoControl,
    )
    .unwrap();
    assert_eq!(down["full_scale"]["inter_sample"]["tested"], false);
}

/// A converter that brings every file to the same peak does not wrap: its output keeps the sign.
#[test]
fn a_converter_that_sets_the_level_itself_does_not_wrap() {
    let r = measured(Subtype::Float64, |y| {
        let top = y.iter().flatten().fold(0.0f64, |m, v| m.max(v.abs()));
        y.iter()
            .map(|c| c.iter().map(|v| v / top).collect())
            .collect()
    });
    for key in ["sine", "inter_sample", "overload"] {
        let f = &r["full_scale"][key];
        assert_eq!(f["tested"], true, "{f}");
        assert_ne!(f["result"], "wraps", "{key}: {f}");
        assert!(num(&f["largest_difference"]) > 0.9, "{key}: {f}");
    }
}

/// The program that the next test starts as a converter: `KIND INPUT OUTPUT RATE` after its own name.
#[test]
fn child_converter() {
    let args: Vec<String> = std::env::args().collect();
    let Some(at) = args.iter().position(|a| a == "child_converter") else {
        return;
    };
    let [kind, input, output, rate] = &args[at + 1..] else {
        return;
    };
    let fault = |mut y: Vec<Vec<f64>>| {
        match kind.as_str() {
            "swaps" => y.reverse(),
            "wraps" => y
                .iter_mut()
                .flatten()
                .for_each(|v| *v = (*v + 1.0).rem_euclid(2.0) - 1.0),
            _ => {}
        }
        y
    };
    stereo_converter(Subtype::Float64, fault)(
        Path::new(input),
        Path::new(output),
        rate.parse().unwrap(),
        &mut Work::new(None).unwrap(),
    )
    .unwrap();
}

/// A fault fails the run, and the pair is still measured.
#[cfg(feature = "cli")]
#[test]
fn a_fault_of_a_measured_pair_fails_the_command() {
    use std::process::Command;
    let me = std::env::current_exe().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let json = dir.path().join("r.json");
    let go = |kind: &str| {
        let o = Command::new(env!("CARGO_BIN_EXE_audioproof"))
            .args(["resampler", "--pairs", "44100:48000", "-o"])
            .arg(&json)
            .arg("--command")
            .arg(format!(
                "'{}' --exact child_converter {kind} {{input}} {{output}} {{rate}}",
                me.display()
            ))
            .output()
            .unwrap();
        let r: Value = serde_json::from_slice(&std::fs::read(&json).unwrap()).unwrap();
        (o.status.code(), String::from_utf8(o.stdout).unwrap(), r)
    };
    let (code, text, r) = go("good");
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("in order, with the same gain and delay"),
        "{text}"
    );
    assert!(
        text.contains("3 dB above    goes above full scale")
            && text.contains("inter-sample  goes above full scale"),
        "{text}"
    );
    assert_eq!(r["errors"].as_array().unwrap().len(), 0);
    for (kind, says) in [("swaps", "channels are swapped"), ("wraps", "wraps round")] {
        let (code, text, r) = go(kind);
        assert_eq!(code, Some(1), "{kind}: {text}");
        assert!(
            text.contains("FAIL") && !text.contains("NOT MEASURED"),
            "{text}"
        );
        assert_eq!(r["pairs"].as_array().unwrap().len(), 1, "{kind}");
        let e = &r["errors"][0];
        assert_eq!(e["measured"], true, "{e}");
        assert!(e["error"].as_str().unwrap().contains(says), "{e}");
    }
}

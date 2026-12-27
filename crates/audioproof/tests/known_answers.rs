//! Every figure of the report against an answer that is known before the measurement.
//!
//! The signals are calculated here, with plain arithmetic, and so are the answers: nothing but the analyser under test comes from
//! the crate, neither a signal, a level nor a random number. The recorded results in `analyse.rs` show that the Rust version reads
//! what the Python version read; these tests show that both read the truth. `docs/known-answers.md` lists them.

use audioproof::analyse as an;
use audioproof::control::{Control, NoControl};
use audioproof::device::{Device, DeviceClass, DsdOut, ReferenceDevice, Work};
use audioproof::error::Result;
use audioproof::measure::measure_device;
use serde_json::Value;
use std::f64::consts::PI;

/// Sample rate and record length of most tests: 1.35 Hz from one spectral line to the next.
const FS: f64 = 176_400.0;
const N: usize = 1 << 17;
const AUDIO: (f64, f64) = (20.0, 20_000.0);
/// For sums of sines with whole periods. No window, noise or rounding hides an error of this size.
const EXACT: f64 = 1e-4;

/// A sine that has a whole number of periods, `line`, in `N` samples.
#[derive(Clone, Copy)]
struct Line {
    line: usize,
    amp: f64,
    phase: f64,
}

fn line_at(hz: f64, amp: f64) -> Line {
    Line {
        line: (hz * N as f64 / FS).round() as usize,
        amp,
        phase: 0.7 + hz,
    }
}

fn hz(l: usize) -> f64 {
    l as f64 * FS / N as f64
}

fn sines(lines: &[Line], len: usize) -> Vec<f64> {
    (0..len)
        .map(|k| {
            let one = |l: &Line| {
                l.amp * (2.0 * PI * ((l.line * k) % N) as f64 / N as f64 + l.phase).sin()
            };
            lines.iter().map(one).sum()
        })
        .collect()
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Decibels of an amplitude ratio.
fn db(a: f64) -> f64 {
    20.0 * a.log10()
}

/// The amplitude of one sine with the power of all of these.
fn together(amps: &[f64]) -> f64 {
    amps.iter().map(|a| a * a).sum::<f64>().sqrt()
}

fn near(what: &str, got: f64, want: f64, within: f64) {
    assert!(
        (got - want).abs() <= within,
        "{what}: reads {got}, is {want}, allowed {within}"
    );
}

fn figure(what: &str, r: &Value, key: &str, want: f64, within: f64) {
    let got = r[key]
        .as_f64()
        .unwrap_or_else(|| panic!("{what}: no {key} in {r}"));
    near(&format!("{what}, {key}"), got, want, within);
}

/// White noise with this rms, from a generator of its own (xorshift64*).
fn white(rms: f64, len: usize) -> Vec<f64> {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    (0..len)
        .map(|_| {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            let u = (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64;
            12f64.sqrt() * rms * (u - 0.5)
        })
        .collect()
}

/// The A-weighting of IEC 61672-1 from its four pole frequencies.
fn a_weighting(f: f64) -> f64 {
    let curve = |f: f64| {
        let q = f * f;
        12194.217f64.powi(2) * q * q
            / ((q + 20.598997f64.powi(2))
                * ((q + 107.65265f64.powi(2)) * (q + 737.86223f64.powi(2))).sqrt()
                * (q + 12194.217f64.powi(2)))
    };
    db(curve(f) / curve(1000.0))
}

/// The table of the standard has one decimal, for the exact third-octave frequencies.
#[test]
fn a_weighting_is_the_curve_of_the_standard() {
    let table = [
        -70.4, -63.4, -56.7, -50.5, -44.7, -39.4, -34.6, -30.2, -26.2, -22.5, -19.1, -16.1, -13.4,
        -10.9, -8.6, -6.6, -4.8, -3.2, -1.9, -0.8, 0.0, 0.6, 1.0, 1.2, 1.3, 1.2, 1.0, 0.5, -0.1,
        -1.1, -2.5, -4.3, -6.6, -9.3,
    ];
    for (i, want) in table.iter().enumerate() {
        let f = 10f64.powf(1.0 + i as f64 / 10.0);
        near(&format!("table, {f} Hz"), an::a_weight_db(f), *want, 0.06);
        near(
            &format!("poles, {f} Hz"),
            an::a_weight_db(f),
            a_weighting(f),
            0.01,
        );
    }
}

/// A tone, three harmonics, a line that is no harmonic, and loud lines just outside the audio band that must not count.
#[test]
fn thd_thdn_sinad_and_noise() {
    let tone = line_at(1000.0, amp(-6.0));
    let harmonic = |h: usize, level: f64| Line {
        line: tone.line * h,
        amp: tone.amp * amp(level),
        phase: h as f64,
    };
    for down in [-60.0, -100.0, -140.0] {
        let (h2, h3, h5) = (
            harmonic(2, down),
            harmonic(3, down - 6.0),
            harmonic(5, down - 14.0),
        );
        let other = line_at(7300.0, tone.amp * amp(down - 3.0));
        let outside = [
            line_at(20_050.0, tone.amp * 0.1),
            line_at(5.0, tone.amp * 0.1),
        ];
        let x = sines(&[tone, h2, h3, h5, other, outside[0], outside[1]], N);
        let r = an::tone_metrics(&x, FS, hz(tone.line), N, AUDIO, 9, None);
        let what = format!("harmonics at {down} dB");
        let thd = together(&[h2.amp, h3.amp, h5.amp]) / tone.amp;
        let thdn = together(&[h2.amp, h3.amp, h5.amp, other.amp]) / tone.amp;
        figure(&what, &r, "fundamental_dbfs", -6.0, EXACT);
        figure(&what, &r, "thd_db", db(thd), EXACT);
        figure(&what, &r, "thd_percent", 100.0 * thd, 1e-4 * thd);
        figure(&what, &r, "thdn_db", db(thdn), EXACT);
        figure(&what, &r, "thdn_percent", 100.0 * thdn, 1e-4 * thdn);
        figure(&what, &r, "sinad_db", -db(thdn), EXACT);
        figure(&what, &r, "noise_dbfs", db(other.amp), EXACT);
        figure(&what, &r["largest_harmonic"], "order", 2.0, 0.0);
        figure(&what, &r["largest_harmonic"], "db", down, EXACT);
        let weighted: Vec<f64> = [h2, h3, h5, other]
            .iter()
            .map(|l| l.amp * amp(a_weighting(hz(l.line))))
            .collect();
        figure(
            &what,
            &r,
            "thdn_a_db",
            db(together(&weighted) / (tone.amp * amp(a_weighting(hz(tone.line))))),
            0.01,
        );
    }
}

/// White noise under a tone: THD+N is the noise in the audio band, a formula of its rms.
#[test]
fn thdn_of_white_noise() {
    let tone = line_at(1000.0, 0.5);
    let rms = 1e-5;
    let x: Vec<f64> = sines(&[tone], N)
        .iter()
        .zip(white(rms, N))
        .map(|(a, b)| a + b)
        .collect();
    let r = an::tone_metrics(&x, FS, hz(tone.line), N, AUDIO, 9, None);
    // the 21 lines round the tone are left out
    let width = AUDIO.1 - AUDIO.0 - 21.0 * FS / N as f64;
    let noise = rms * (width / (FS / 2.0)).sqrt();
    let want = db(noise / (0.5 / 2f64.sqrt()));
    figure("white noise", &r, "thdn_db", want, 0.25);
}

/// All harmonics of an 11 kHz tone lie above the audio band: no THD there, and the wide-band figure has them.
#[test]
fn harmonics_above_the_audio_band() {
    let tone = line_at(11_000.0, 0.5);
    let up = |h: usize, level: f64| Line {
        line: tone.line * h,
        amp: 0.5 * amp(level),
        phase: 0.3,
    };
    let x = sines(&[tone, up(2, -80.0), up(3, -90.0)], N);
    let r = an::tone_metrics(&x, FS, hz(tone.line), N, AUDIO, 9, Some(80_000.0));
    assert!(r["thd_db"].is_null(), "{r}");
    let want = db(together(&[amp(-80.0), amp(-90.0)]));
    figure("11 kHz", &r, "thd_wide_db", want, EXACT);
    figure("11 kHz", &r, "thd_wide_bound_db", want, EXACT);
}

/// The range is the distance from 0 dB SACD (half of full scale) to the noise beside a tone 60 dB lower, less what that tone lost.
#[test]
fn dynamic_range() {
    for (lost, floor) in [(0.0, -110.0), (0.0, -150.0), (3.0, -110.0)] {
        let tone = line_at(1000.0, 0.5 * amp(-60.0 - lost));
        let noise = [
            line_at(300.0, amp(floor)),
            line_at(6000.0, amp(floor - 4.0)),
        ];
        let x = sines(&[tone, noise[0], noise[1]], 3 * N);
        let r = an::dynamic_range_windows(&x, FS, hz(tone.line), N, 3, AUDIO);
        let what = format!("noise {floor} dBFS, tone lost {lost} dB");
        let sum = together(&[noise[0].amp, noise[1].amp]);
        let weighted = together(&noise.map(|l| l.amp * amp(a_weighting(hz(l.line)))));
        figure(&what, &r, "noise_dbfs", db(sum), EXACT);
        figure(&what, &r, "dr_db", db(0.5 / sum) - lost, EXACT);
        figure(&what, &r, "noise_a_dbfs", db(weighted), 0.01);
        figure(&what, &r, "dr_a_db", db(0.5 / weighted) - lost, 0.01);
        figure(&what, &r, "dr_spread_db", 0.0, EXACT);
    }
}

/// White noise has the same density everywhere, so each band has the part of its power that its width gives it.
#[test]
fn noise_in_bands_weighted_and_as_a_density() {
    let rms = 1e-6;
    let n = 1 << 16;
    let x = white(rms, 1 << 21);
    let bands = [AUDIO, (20_000.0, 40_000.0), (40_000.0, 80_000.0)];
    let (r, _, _) = an::noise_floor(&x, FS, n, 63, &bands);
    // dBFS: against the rms of a sine that peaks at 1
    let density = db(rms * 2f64.sqrt()) - 10.0 * (FS / 2.0).log10();
    let of_width = |hz: f64| density + 10.0 * hz.log10();
    figure("white", &r["bands"], "20-20000", of_width(19_980.0), 0.05);
    figure(
        "white",
        &r["bands"],
        "20000-40000",
        of_width(20_000.0),
        0.05,
    );
    figure(
        "white",
        &r["bands"],
        "40000-80000",
        of_width(40_000.0),
        0.05,
    );
    figure("white", &r, "unweighted_dbfs", of_width(19_980.0), 0.05);
    let weight: f64 = (20..20_000)
        .map(|f| amp(a_weighting(f as f64 + 0.5)).powi(2))
        .sum();
    figure("white", &r, "a_weighted_dbfs", of_width(weight), 0.05);
    figure("white", &r, "density_1k_dbfs_hz", density, 0.4);
    figure("white", &r, "density_20k_dbfs_hz", density, 0.2);
}

/// One line at 57 kHz: its third octave is the loudest, and its band has its power. `analyse.rs` has the densities.
#[test]
fn ultrasonic_bands_and_peak() {
    let up = [line_at(57_000.0, amp(-50.0)), line_at(30_000.0, amp(-70.0))];
    let x = sines(&up, 2 * N);
    let r = an::ultrasonic_peak(&x, FS, N, 3, 20_000.0, None, &an::ULTRASONIC_BANDS);
    figure("lines", &r["integrated_dbfs"], "20000-40000", -70.0, EXACT);
    figure("lines", &r["integrated_dbfs"], "40000-96000", -50.0, EXACT);
    let centre = 20_000.0 * 2f64.powf(1.5);
    let width = centre * (2f64.powf(1.0 / 6.0) - 2f64.powf(-1.0 / 6.0));
    figure("lines", &r, "peak_hz", centre, 1e-6);
    let want = -50.0 - 10.0 * width.log10();
    figure("lines", &r, "peak_density_dbfs_hz", want, 0.01);
}

/// y = x + b x^2 + c x^3. For tones A1 and A2 the square makes b A1 A2 at the sum and the difference, the cube 3/4 c A1^2 A2 at
/// f2 +- 2 f1, and the cube changes the level of the tones as well.
#[test]
fn intermodulation_smpte() {
    let (a1, a2) = (0.4, 0.1);
    let (f1, f2) = (line_at(60.0, a1), line_at(7000.0, a2));
    for (b, c) in [(1e-3, 0.0), (0.0, 1e-3), (3e-6, 2e-6)] {
        let y: Vec<f64> = sines(&[f1, f2], N)
            .iter()
            .map(|x| x + b * x * x + c * x * x * x)
            .collect();
        let r = an::imd_smpte(&y, FS, N, hz(f1.line), hz(f2.line), 4);
        let second = b * a1 * a2;
        let third = 0.75 * c * a1 * a1 * a2;
        let tone = a2 * (1.0 + 0.75 * c * a2 * a2 + 1.5 * c * a1 * a1);
        let sum = together(&[second, second, third, third]) / tone;
        let what = format!("b {b}, c {c}");
        figure(&what, &r, "imd_db", db(sum), EXACT);
        figure(&what, &r, "imd_percent", 100.0 * sum, 1e-4 * sum);
        let straight = 2.0 * (second + third) / tone;
        figure(&what, &r, "imd_db_amplitude_sum", db(straight), EXACT);
    }
}

/// The same for two equal tones A: b A^2 at the difference and 3/4 c A^3 at 2 f1 - f2 and 2 f2 - f1.
#[test]
fn intermodulation_ccif() {
    let a = 0.25;
    let (f1, f2) = (line_at(19_000.0, a), line_at(20_000.0, a));
    for (b, c) in [(1e-3, 0.0), (0.0, 1e-3), (3e-6, 2e-6)] {
        let y: Vec<f64> = sines(&[f1, f2], N)
            .iter()
            .map(|x| x + b * x * x + c * x * x * x)
            .collect();
        let r = an::imd_ccif(&y, FS, N, hz(f1.line), hz(f2.line));
        let third = 0.75 * c * a * a * a;
        let tone = a * (1.0 + 2.25 * c * a * a);
        let products = together(&[b * a * a, third, third]);
        let what = format!("b {b}, c {c}");
        let imd = products / together(&[tone, tone]);
        figure(&what, &r, "imd_db", db(imd), EXACT);
        figure(&what, &r, "imd_percent", 100.0 * imd, 1e-4 * imd);
        // the IEC way refers to the sum of the two amplitudes
        figure(&what, &r, "imd_db_iec", db(products / (2.0 * tone)), EXACT);
    }
}

/// Eight tones, one of them 2 dB low, and two lines between them.
#[test]
fn multitone() {
    let mut tones: Vec<Line> = (1..=8)
        .map(|i| line_at(2000.0 * i as f64, amp(-30.0)))
        .collect();
    tones[4].amp = amp(-32.0);
    let between = [
        line_at(5100.0, amp(-120.0)),
        line_at(9700.0, amp(-126.0)),
        line_at(24_000.0, amp(-60.0)),
    ];
    let mut all = tones.clone();
    all.extend(between);
    let at: Vec<usize> = tones.iter().map(|l| l.line).collect();
    let r = an::multitone_metrics(&sines(&all, 2 * N), FS, N, &at, 2, None, 20_000.0);
    // lines 2 to 20 kHz without the eight tones
    let count = (20_000.0 * N as f64 / FS).floor() - 1.0 - 8.0;
    let mean = together(&[between[0].amp, between[1].amp]) / count.sqrt();
    let tone_mean = together(&tones.iter().map(|l| l.amp).collect::<Vec<_>>()) / 8f64.sqrt();
    for part in ["headline", "avg1"] {
        let r = &r[part];
        figure(part, r, "tone_min_dbfs", -32.0, EXACT);
        figure(part, r, "tone_mean_dbfs", db(tone_mean), EXACT);
        figure(part, r, "residual_max_dbfs", -120.0, EXACT);
        figure(part, r, "residual_mean_dbfs", db(mean), EXACT);
        figure(part, r, "distortion_free_range_db", 88.0, EXACT);
    }
}

/// Jitter puts lines beside the carrier at odd multiples of 1/192 of the rate. Two are there, and two are found.
#[test]
fn jitter_sidebands() {
    let fs = 44_100.0;
    let n = 1 << 17;
    let carrier = amp(-3.0);
    let side = |order: f64, level: f64, k: usize| {
        carrier * amp(level) * (2.0 * PI * (0.25 + order / 192.0) * k as f64 + 0.4).sin()
    };
    let read = |on: f64| {
        let x: Vec<f64> = (0..2 * n)
            .map(|k| {
                carrier * (PI / 2.0 * (k % 4) as f64 + 0.2).sin()
                    + on * (side(3.0, -110.0, k) + side(-5.0, -120.0, k))
            })
            .collect();
        an::jtest_metrics(&x, fs, n, 3, 24, None, 6.0, -3.0)
    };
    let r = read(1.0);
    figure("two sidebands", &r, "carrier_dbfs", -3.0, EXACT);
    figure("two sidebands", &r, "sidebands_detected", 2.0, 0.0);
    figure("two sidebands", &r, "largest_sideband_order", 3.0, 0.0);
    figure("two sidebands", &r, "largest_sideband_db", -110.0, 0.001);
    let r = read(0.0);
    figure("no sideband", &r, "sidebands_detected", 0.0, 0.0);
    assert!(r["largest_sideband_db"].is_null(), "{r}");
}

/// A staircase whose lowest step comes out 0.5 dB low.
#[test]
fn linearity() {
    let tone = line_at(1000.0, 1.0);
    let mut x = vec![];
    let mut marks = vec![];
    for (level, error) in [(-20.0, 0.0), (-60.0, 0.0), (-120.0, -0.5)] {
        marks.push((level, x.len(), x.len() + N));
        x.extend(sines(&[tone], N).iter().map(|v| v * amp(level + error)));
    }
    let r = an::linearity(&x, &marks, FS, hz(tone.line), N, 0.0);
    for (row, want) in r.as_array().unwrap().iter().zip([0.0, 0.0, -0.5]) {
        figure("staircase", row, "error_db", want, EXACT);
    }
}

#[test]
fn between_the_channels() {
    let tone = line_at(1000.0, 0.5);
    let other = |level: f64, degrees: f64| {
        let l = Line {
            amp: tone.amp * amp(level),
            phase: tone.phase + degrees.to_radians(),
            ..tone
        };
        sines(&[l], N)
    };
    let left = sines(&[tone], N);
    let f0 = hz(tone.line);
    near(
        "crosstalk",
        an::crosstalk(&left, &other(-93.0, 90.0), FS, f0, N),
        -93.0,
        EXACT,
    );
    let r = an::channel_match(&left, &other(-0.3, 2.5), FS, f0, N);
    figure("right channel", &r, "gain_diff_db", -0.3, 1e-6);
    figure("right channel", &r, "phase_diff_deg", 2.5, 1e-6);
}

#[test]
fn offset_gain_and_polarity() {
    let tone = line_at(1000.0, 0.5);
    let x: Vec<f64> = sines(&[tone], N).iter().map(|v| v + 1e-3).collect();
    let r = an::dc_offset(&x);
    figure("offset", &r, "dc", 1e-3, 1e-12);
    figure("offset", &r, "dc_dbfs", -60.0, 1e-6);
    // whole periods in the part that is read, 0.5 s to 1.9 s
    let y: Vec<f64> = (0..96_000)
        .map(|k| 0.5 * amp(-0.25) * (2.0 * PI * (k % 48) as f64 / 48.0).sin())
        .collect();
    let g = an::gain_error_db(&y, 48_000.0, db(0.5), 0.5);
    near("gain error", g, -0.25, EXACT);
    let pulse = [0.0, 0.1, 0.5, 0.1, -0.2];
    assert_eq!(an::polarity(&pulse, &pulse), "normal");
    assert_eq!(an::polarity(&pulse.map(|v| -v), &pulse), "inverted");
}

/// An impulse with echoes at known places. The one at -70 dB is below the -60 dB down to which ringing is counted.
#[test]
fn ringing() {
    let mut h = vec![0.0; 4096];
    h[2000] = 0.5;
    h[1995] = 0.5 * amp(-20.0);
    h[2012] = -0.5 * amp(-50.0);
    h[2030] = 0.5 * amp(-70.0);
    let r = an::impulse_metrics(&h, 48_000.0, -60.0);
    figure("echoes", &r, "peak_index", 2000.0, 0.0);
    figure("echoes", &r, "pre_ringing_samples", 5.0, 0.0);
    figure("echoes", &r, "post_ringing_samples", 12.0, 0.0);
    figure("echoes", &r, "pre_ringing_ms", 5.0 / 48.0, 1e-12);
    figure("echoes", &r, "post_ringing_ms", 12.0 / 48.0, 1e-12);
    let all = 1.0 + 1e-2 + 1e-5 + 1e-7;
    figure("echoes", &r, "pre_energy_fraction", 1e-2 / all, 1e-9);
    let kind = |before: f64, after: f64| {
        let mut h = vec![0.0; 4096];
        (h[1990], h[2000], h[2010]) = (before, 1.0, after);
        an::impulse_metrics(&h, 48_000.0, -60.0)["filter_type"].clone()
    };
    assert_eq!(kind(0.1, 0.1), "linear phase");
    assert_eq!(kind(0.0, 0.1), "minimum phase");
}

/// Two equal echoes make the response 1 + 2 a cos(2 pi f d / fs): its ripple and its level at every frequency are formulas.
#[test]
fn ripple_and_level_of_a_response() {
    let (fs, a, d) = (352_800.0, 0.01, 50);
    let mut h = vec![0.0; 4096];
    (h[2000 - d], h[2000], h[2000 + d]) = (a, 1.0, a);
    let (f, mag, _) = an::response_from_impulse(&h, fs, 1 << 17);
    let r = an::response_metrics(&f, &mag, 1000.0, AUDIO);
    let level = |f: f64| db(1.0 + 2.0 * a * (2.0 * PI * f * d as f64 / fs).cos());
    let ripple = db((1.0 + 2.0 * a) / (1.0 - 2.0 * a));
    figure("two echoes", &r, "ripple_pp_db", ripple, EXACT);
    for f in [20.0, 1000.0, 10_000.0, 15_000.0, 20_000.0] {
        let want = level(f) - level(1000.0);
        figure("two echoes", &r["at_hz"], &format!("{f}"), want, EXACT);
    }
}

/// A one-pole low-pass: |H|^2 = (1 - p)^2 / (1 - 2 p cos w + p^2), solved for the frequency at which it is down by so much.
#[test]
fn corner_frequencies() {
    let fs = 352_800.0;
    let n = 1 << 17;
    let p = (-2.0 * PI * 20_000.0 / fs).exp();
    let h: Vec<f64> = (0..4096).map(|k| (1.0 - p) * p.powi(k)).collect();
    let (f, mag, _) = an::response_from_impulse(&h, fs, n);
    let r = an::response_metrics(&f, &mag, 1000.0, AUDIO);
    let below = |f: f64| 1.0 - 2.0 * p * (2.0 * PI * f / fs).cos() + p * p;
    for (down, key) in [
        (0.1, "minus_0p1_db_hz"),
        (1.0, "minus_1p0_db_hz"),
        (3.0, "minus_3p0_db_hz"),
    ] {
        let d = below(1000.0) * 10f64.powf(down / 10.0);
        let want = ((1.0 + p * p - d) / (2.0 * p)).acos() * fs / (2.0 * PI);
        // the first line beyond the corner is given: up to one line, 2.7 Hz, too high
        let step = fs / n as f64;
        figure("one pole", &r, key, want + step / 2.0, step / 2.0 + 0.01);
    }
}

/// An echo a, d samples late, has the group delay d a (a + cos w) / (1 + 2 a cos w + a^2) samples, with w = 2 pi f d / fs.
#[test]
fn group_delay() {
    let (fs, a, d) = (352_800.0, 0.2, 30);
    let mut h = vec![0.0; 4096];
    (h[1000], h[1000 + d]) = (1.0, a);
    let (f, got) = an::group_delay_us(&h, fs, 1 << 14);
    for (f, got) in f.iter().zip(got).filter(|(f, _)| **f <= 20_000.0) {
        let c = (2.0 * PI * f * d as f64 / fs).cos();
        let want = d as f64 * a * (a + c) / (1.0 + 2.0 * a * c + a * a) / fs * 1e6;
        near(&format!("group delay at {f} Hz"), got, want, 1e-6);
    }
}

/// A system of second order overshoots by exp(-pi z / sqrt(1 - z^2)). One of first order comes within 1 % after ln 100 time
/// constants, and its step is held to begin at 1 %, after -ln 0.99 of them.
#[test]
fn overshoot_and_settling() {
    let fs = 352_800.0;
    let z = 0.5f64;
    let root = (1.0 - z * z).sqrt();
    let s: Vec<f64> = (0..8192)
        .map(|k| {
            let w = 2.0 * PI * 1000.0 * k as f64 / fs;
            1.0 - (-z * w).exp() * ((root * w).cos() + z / root * (root * w).sin())
        })
        .collect();
    let r = an::step_metrics(&s, fs);
    let want = 100.0 * (-PI * z / root).exp();
    figure("second order", &r, "overshoot_percent", want, 0.01);
    figure("second order", &r, "final", 1.0, 1e-9);
    let tau_ms = 0.2;
    let s: Vec<f64> = (0..8192)
        .map(|k| 1.0 - (-(k as f64) * 1000.0 / fs / tau_ms).exp())
        .collect();
    let r = an::step_metrics(&s, fs);
    let two_samples = 2.0 * 1000.0 / fs;
    figure("first order", &r, "overshoot_percent", 0.0, 1e-9);
    figure(
        "first order",
        &r,
        "settle_1pct_ms",
        tau_ms * 99f64.ln(),
        two_samples,
    );
}

/// A line at 3.7 kHz and one at 31 kHz, neither a harmonic.
#[test]
fn unwanted_tones() {
    let tone = line_at(15_000.0, 0.5);
    let (low, high) = (
        line_at(3700.0, 0.5 * amp(-95.0)),
        line_at(31_000.0, 0.5 * amp(-80.0)),
    );
    let x = sines(&[tone, low, high], N);
    let r = an::spur_report(&x, FS, hz(tone.line), N, -100.0);
    figure("in the audio band", &r["audio_band"], "db", -95.0, EXACT);
    figure(
        "in the audio band",
        &r["audio_band"],
        "hz",
        hz(low.line),
        1e-6,
    );
    figure("above it", &r["above_audio"], "db", -80.0, EXACT);
    figure("above it", &r["above_audio"], "hz", hz(high.line), 1e-6);
    figure("both", &r, "count_above", 2.0, 0.0);
    // this one reads a single line of the spectrum: the middle of the window's main lobe has 0.380 of the power of a tone
    let r = an::alias_images(&x, FS, hz(tone.line), N);
    figure("highest line", &r, "image_db", -80.0 - 4.2027, EXACT);
    figure("highest line", &r, "image_hz", hz(high.line), 1e-6);
}

/// A decoder that adds a tone at 3 kHz for 30 ms after a burst.
struct SlowToRecover(ReferenceDevice);

const TROUBLE_S: f64 = 0.03;

impl Device for SlowToRecover {
    fn name(&self) -> &str {
        "slow to recover"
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
        let (mut y, fs) = self.0.dsd_to_pcm(d, tag, w, c)?;
        if tag == "overload" {
            // the burst of this test signal ends after 1.05 s
            let at = |s: f64| (s * fs as f64) as usize;
            for ch in &mut y {
                let after = &mut ch[at(1.05)..at(1.05 + TROUBLE_S)];
                for (k, v) in after.iter_mut().enumerate() {
                    *v += 0.01 * (2.0 * PI * 3000.0 * k as f64 / fs as f64).sin();
                }
            }
        }
        Ok((y, fs))
    }
}

/// The time is read in steps of 5 ms through a filter that reaches 5.8 ms to both sides, so up to 11 ms too long.
#[test]
fn recovery_from_an_overload() {
    let dev = SlowToRecover(ReferenceDevice::new_class_a(2_822_400, 352_800));
    let only = ["overload".to_string()];
    let r = measure_device(&dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    let ms = r["metrics"]["overload_recovery"]["recovery_ms"]
        .as_f64()
        .unwrap_or_else(|| panic!("{r}"));
    let true_ms = TROUBLE_S * 1000.0;
    assert!((true_ms - 0.5..true_ms + 11.0).contains(&ms), "{ms} ms");
}

/// A decoder that switches its output off while its input is silent (the records of the noise test), and is the reference
/// decoder otherwise.
struct MutesOnSilence(ReferenceDevice);

impl Device for MutesOnSilence {
    fn name(&self) -> &str {
        "mutes on silence"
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
        let (mut y, fs) = self.0.dsd_to_pcm(d, tag, w, c)?;
        if tag.starts_with("noise") {
            y.iter_mut().for_each(|ch| ch.fill(0.0));
        }
        Ok((y, fs))
    }
}

/// A converter that switches its output off has no noise to read: that is not a lower noise than any other.
#[test]
fn a_muted_output_is_not_better() {
    let only = ["levels".to_string(), "noise".to_string()];
    let run =
        |dev: &dyn Device| measure_device(dev, "tiny", 88_200, Some(&only), &NoControl).unwrap();
    let reference = || ReferenceDevice::new_class_a(2_822_400, 352_800);
    let (plain, muted) = (run(&reference()), run(&MutesOnSilence(reference())));
    // alias tones are not measured here, so that one row is accepted
    let accept = ["alias_tones.worst_image_db".to_string()];
    let rows = audioproof::gate::compare(&plain, &muted, 1.0, &accept).unwrap();
    println!(
        "{}",
        audioproof::gate::format_table(&rows, "plain", "muted")
    );
    for r in rows
        .iter()
        .filter(|r| r["key"].as_str().unwrap().starts_with("noise."))
    {
        assert_ne!(r["verdict"], "better", "{r}");
    }
    assert!(
        !audioproof::gate::passed(&rows),
        "a muting converter passes the gate"
    );
}

//! Known answers from -170 to -200 dB: a tone at 0 dB SACD with one small fault, through the reference decoder and the analyser.
//!
//! The signals are calculated here. First with many bits at the DSD rate, so that nothing but the meter is tested. Then through the
//! reference modulator, whose noise and what the decoder lets through of it are the limit. `docs/known-answers.md` has the figures.

use audioproof::analyse as an;
use audioproof::control::NoControl;
use audioproof::decode::{decode, decode_stream_f64_with, decode_stream_with, StopBand};
use audioproof::modulator::{encode_stream_by, Modulator};
use std::f64::consts::PI;

/// The rate the decoder writes, and the length of the record.
const OUT: u32 = 352_800;
const N: usize = 1 << 18;
/// The spectral lines of the tone, 1 kHz, and of a line above the audio band, 21 kHz.
const TONE: usize = 743;
const ABOVE: usize = 15_603;
const DEPTHS: [f64; 4] = [-170.0, -180.0, -190.0, -200.0];
const DSD256: u32 = 11_289_600;

/// A fault, in dB re the tone.
#[derive(Clone, Copy, Debug)]
enum Fault {
    None,
    /// The third harmonic, and as much at 21 kHz.
    Lines(f64),
    /// White noise with this power between 20 Hz and 20 kHz.
    Noise(f64),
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

/// `n` samples at `rate` of the tone and its fault. The phase is a fraction of whole numbers, so it has no rounding that grows.
fn signal(rate: u32, n: usize, fault: Fault) -> Vec<f64> {
    let amp = |db: f64| 0.5 * 10f64.powf(db / 20.0);
    let mut x = match fault {
        Fault::Noise(db) => {
            let part = (f64::from(rate) / 2.0) / (20_000.0 - 20.0);
            white(amp(db) * (part / 2.0).sqrt(), n)
        }
        _ => vec![0.0; n],
    };
    let mut add = |line: usize, amp: f64| {
        // `line` periods in N samples at the rate OUT
        let period = N * rate as usize;
        for (k, v) in x.iter_mut().enumerate() {
            let phase = (line * k * OUT as usize) % period;
            *v += amp * (2.0 * PI * phase as f64 / period as f64).sin();
        }
    };
    if let Fault::Lines(db) = fault {
        add(3 * TONE, amp(db));
        add(ABOVE, amp(db));
    }
    add(TONE, 0.5);
    x
}

/// What is read from a decoded record, in dB re the tone.
#[derive(Debug)]
struct Reading {
    thd: f64,
    thdn: f64,
    above: f64,
}

fn read(y: &[f64]) -> Reading {
    let y = &y[y.len() - N - 3000..y.len() - 3000];
    let (fs, line) = (f64::from(OUT), f64::from(OUT) / N as f64);
    let m = an::tone_metrics(y, fs, TONE as f64 * line, N, (20.0, 20_000.0), 3, None);
    let p = an::power_spectrum(y, N, an::Win::Bh7);
    Reading {
        thd: m["thd_db"].as_f64().unwrap(),
        thdn: m["thdn_db"].as_f64().unwrap(),
        above: an::db(an::lobe_power(&p, ABOVE, 10) / an::lobe_power(&p, TONE, 10)),
    }
}

fn near(what: &str, got: f64, want: f64, within: f64) {
    assert!(
        (got - want).abs() <= within,
        "{what}: reads {got}, is {want}, allowed {within}"
    );
}

/// The sum of two powers in dB.
fn sum(a: f64, b: f64) -> f64 {
    10.0 * (10f64.powf(a / 10.0) + 10f64.powf(b / 10.0)).log10()
}

/// Without a modulator: every fault is read as it is, and without one there is nothing down to -300 dB.
fn the_meter_reads(rate: u32) {
    for stop in [StopBand::Db160, StopBand::Db220] {
        the_meter_reads_with(rate, stop);
    }
}

fn the_meter_reads_with(rate: u32, stop: StopBand) {
    let meter = |fault: Fault| {
        let n = 272_000 * (rate / OUT) as usize;
        let x = std::iter::once(signal(rate, n, fault));
        let y = decode_stream_f64_with(x, n, rate, OUT, 20_000.0, stop).unwrap();
        let r = read(&y.flatten().collect::<Vec<_>>());
        println!("{rate} Hz, {} dB, {fault:?}: {r:.2?}", stop.db());
        r
    };
    let clean = meter(Fault::None);
    assert!(clean.thdn < -300.0, "{clean:?}");
    for db in DEPTHS {
        let r = meter(Fault::Lines(db));
        near("third harmonic", r.thd, db, 0.01);
        // the line at 21 kHz does not count in the audio band
        near("THD+N of the harmonic", r.thdn, db, 0.01);
        near("line at 21 kHz", r.above, db, 0.01);
        // one record of noise: the chance part is 0.1 dB
        near("THD+N of noise", meter(Fault::Noise(db)).thdn, db, 0.1);
    }
}

#[test]
fn the_meter_reads_minus_200_db_at_dsd64() {
    the_meter_reads(2_822_400);
}

#[test]
fn the_meter_reads_minus_200_db_at_dsd128() {
    the_meter_reads(5_644_800);
}

#[test]
fn the_meter_reads_minus_200_db_at_dsd256() {
    the_meter_reads(DSD256);
}

const LOOK_AHEAD: Modulator = Modulator::LookAhead;
const USUAL: Modulator = Modulator::Usual;

/// The signal through the reference modulator at `rate`. `run` changes the last digits of the input, so that the modulator takes
/// another course.
fn modulated(m: Modulator, rate: u32, fault: Fault, run: usize) -> Vec<i8> {
    let x = signal(88_200, 70_000, fault);
    let scale = 1.0 + run as f64 * 1e-12;
    let source =
        || -> Box<dyn Iterator<Item = Vec<f64>> + '_> { Box::new(std::iter::once(x.clone())) };
    let mut bits = vec![];
    let n = x.len();
    let info = encode_stream_by(
        m, &source, n, 88_200, rate, None, scale, &mut bits, &NoControl,
    );
    assert_eq!(info.unwrap().overload_samples, 0);
    bits
}

fn one_bit(fault: Fault) -> Vec<i8> {
    modulated(USUAL, DSD256, fault, 0)
}

fn decoded(bits: &[i8], rate: u32, stop_band: StopBand) -> Reading {
    let pieces = bits.chunks(1 << 20).map(<[i8]>::to_vec);
    let y = decode_stream_with(pieces, bits.len(), rate, OUT, 20_000.0, stop_band).unwrap();
    read(&y.flatten().collect::<Vec<_>>())
}

/// The largest error in dB of the third harmonic, of the line at 21 kHz and of the THD+N of noise, over four runs of the modulator.
fn worst_errors(m: Modulator, rate: u32, db: f64, stop_bands: &[StopBand]) -> Vec<[f64; 3]> {
    let runs: Vec<Vec<[f64; 3]>> = std::thread::scope(|s| {
        let one = |run: usize| {
            let lines = modulated(m, rate, Fault::Lines(db), run);
            let noise = modulated(m, rate, Fault::Noise(db), run);
            let errors = |stop: &StopBand| {
                let r = decoded(&lines, rate, *stop);
                let n = decoded(&noise, rate, *stop);
                [r.thd - db, r.above - db, n.thdn - db]
            };
            stop_bands.iter().map(errors).collect::<Vec<_>>()
        };
        let all: Vec<_> = (0..4).map(|run| s.spawn(move || one(run))).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let worst = |stop: usize| {
        [0, 1, 2].map(|k| {
            let each = runs.iter().map(|r| r[stop][k]);
            each.fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a })
        })
    };
    (0..stop_bands.len()).map(worst).collect()
}

/// Runs of the modulator in the test below.
const RUNS: usize = 9;

/// The depths of the table in `docs/known-answers.md` with a stop band of 220 dB: the harmonic, the line at 21 kHz and the noise.
///
/// The noise of the modulator adds to a line or takes from it, with a standard deviation of up to 0.19 dB at these depths, and the last
/// digits of the input decide which, so every processor and mathematics library draws other runs. One run in 40 is more than 0.5 dB
/// off, so the largest error of a few runs says little. The median of nine has a standard deviation of 0.08 dB: that one has to be
/// within 0.5 dB, and every run within 1 dB.
fn one_bit_is_read_down_to(m: Modulator, rate: u32, depths: [f64; 3]) {
    let names = ["third harmonic", "line at 21 kHz", "THD+N of noise"];
    for (k, (name, db)) in names.into_iter().zip(depths).enumerate() {
        let one = |run: usize| {
            let fault = if k == 2 { Fault::Noise } else { Fault::Lines };
            let r = decoded(&modulated(m, rate, fault(db), run), rate, StopBand::Db220);
            [r.thd, r.above, r.thdn][k] - db
        };
        // three at a time, for the memory at DSD512
        let mut e: Vec<f64> = std::thread::scope(|s| {
            let part = |t: usize| (t..RUNS).step_by(3).map(one).collect::<Vec<_>>();
            let all = [0, 1, 2].map(|t| s.spawn(move || part(t)));
            all.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        e.sort_by(f64::total_cmp);
        println!("{rate} Hz, {name} at {db} dB: {e:+.2?} dB");
        near(name, db + e[RUNS / 2], db, 0.5);
        for e in [e[0], e[RUNS - 1]] {
            near(name, db + e, db, 1.0);
        }
    }
}

#[test]
fn one_bit_at_dsd128_with_220_db() {
    one_bit_is_read_down_to(USUAL, 5_644_800, [-170.0, -160.0, -160.0]);
}

#[test]
fn one_bit_at_dsd256_with_220_db() {
    one_bit_is_read_down_to(USUAL, DSD256, [-200.0, -200.0, -180.0]);
}

#[test]
fn one_bit_at_dsd512_with_220_db() {
    one_bit_is_read_down_to(USUAL, 22_579_200, [-180.0, -200.0, -180.0]);
}

#[test]
fn one_bit_at_dsd64_from_the_modulator_that_looks_ahead() {
    one_bit_is_read_down_to(LOOK_AHEAD, 2_822_400, [-170.0, -150.0, -160.0]);
}

/// The table of `docs/known-answers.md`, one rate: how far down a one-bit stream is read.
fn ladder(m: Modulator, rate: u32) {
    for db in (13..=21).map(|k| -10.0 * f64::from(k)) {
        let e = worst_errors(m, rate, db, &[StopBand::Db160, StopBand::Db220]);
        println!("{rate} {db}: 160 dB {:+.2?}, 220 dB {:+.2?}", e[0], e[1]);
    }
    for stop in [StopBand::Db160, StopBand::Db220] {
        let own =
            [0, 1, 2, 3].map(|k| decoded(&modulated(m, rate, Fault::None, k), rate, stop).thdn);
        println!("{rate} without a fault, {} dB: {own:.2?}", stop.db());
    }
}

#[test]
#[ignore = "minutes: prints the table of the documentation"]
fn ladder_dsd64() {
    ladder(USUAL, 2_822_400);
}

#[test]
#[ignore = "minutes: prints the table of the documentation"]
fn ladder_dsd64_look_ahead() {
    ladder(LOOK_AHEAD, 2_822_400);
}

#[test]
#[ignore = "minutes: prints the table of the documentation"]
fn ladder_dsd128() {
    ladder(USUAL, 5_644_800);
}

#[test]
#[ignore = "minutes: prints the table of the documentation"]
fn ladder_dsd256() {
    ladder(USUAL, DSD256);
}

#[test]
#[ignore = "minutes: prints the table of the documentation"]
fn ladder_dsd512() {
    ladder(USUAL, 22_579_200);
}

#[test]
#[ignore = "minutes: prints the table of the documentation"]
fn ladder_dsd1024() {
    ladder(USUAL, 45_158_400);
}

/// One bit at DSD256: lines are read as long as they stand well above the noise in their own place, and noise adds to that of the chain.
#[test]
fn one_bit_at_dsd256_reads_a_fault_above_its_own_floor() {
    let chain = |fault: Fault| {
        let r = read(&decode(&one_bit(fault), DSD256, OUT, 20_000.0).unwrap());
        println!("{fault:?}: {r:.2?}");
        r
    };
    let own = chain(Fault::None).thdn;
    let r = chain(Fault::Lines(-170.0));
    near("third harmonic", r.thd, -170.0, 0.5);
    near("line at 21 kHz", r.above, -170.0, 0.5);
    near("THD+N", r.thdn, sum(-170.0, own), 0.5);
    let r = chain(Fault::Lines(-180.0));
    near("line at 21 kHz", r.above, -180.0, 0.5);
    for db in [-170.0, -180.0] {
        near("noise", chain(Fault::Noise(db)).thdn, sum(db, own), 0.5);
    }
}

/// A limit of the meter, not of the modulator: at DSD256 the noise above the audio band that the decoder's stop band of 160 dB lets
/// through is louder than what the modulator leaves in the band. A stop band of 220 dB reads the same bits more than 10 dB lower.
#[test]
fn the_stop_band_of_the_decoder_is_the_floor_at_dsd256() {
    let bits = one_bit(Fault::None);
    let usual = decoded(&bits, DSD256, StopBand::Db160);
    let same = read(&decode(&bits, DSD256, OUT, 20_000.0).unwrap());
    assert_eq!(usual.thdn, same.thdn, "160 dB is what is used unless asked");
    let deep = decoded(&bits, DSD256, StopBand::Db220);
    println!("160 dB: {usual:.2?}, 220 dB: {deep:.2?}");
    assert!(deep.thdn < usual.thdn - 10.0, "{usual:?} {deep:?}");
    // what the decoder alone adds with 160 dB is measured in `decoder_alone.rs`
    near("THD+N", usual.thdn, sum(deep.thdn, -178.1), 0.5);
}

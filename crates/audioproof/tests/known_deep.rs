//! Known answers from -170 to -200 dB: a tone at 0 dB SACD with one small fault, through the reference decoder and the analyser.
//!
//! The signals are calculated here. First with many bits at the DSD rate, so that nothing but the meter is tested. Then through the
//! reference modulator, whose noise and what the decoder lets through of it are the limit. `docs/known-answers.md` has the figures.

use audioproof::analyse as an;
use audioproof::decode::{decimator, decode, decode_stream_f64, keep_edge, stage_plan};
use audioproof::modulator::encode;
use dsd_signal::resample::Decimate;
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
    let meter = |fault: Fault| {
        let n = 272_000 * (rate / OUT) as usize;
        let x = signal(rate, n, fault);
        let y = decode_stream_f64(std::iter::once(x), n, rate, OUT, 20_000.0).unwrap();
        let r = read(&y.flatten().collect::<Vec<_>>());
        println!("{rate} Hz, {fault:?}: {r:.2?}");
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

/// The signal through the reference modulator at DSD256.
fn one_bit(fault: Fault) -> Vec<i8> {
    let x = signal(88_200, 70_000, fault);
    encode(&x, 88_200, DSD256, None, 1.0).unwrap().0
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
    let usual = read(&decode(&bits, DSD256, OUT, 20_000.0).unwrap());
    let samples: Vec<f64> = bits.iter().map(|b| f64::from(*b)).collect();
    let mut len = samples.len();
    let mut it: Box<dyn Iterator<Item = Vec<f64>>> = Box::new(std::iter::once(samples));
    let mut fs = DSD256;
    for q in stage_plan(DSD256, OUT).unwrap() {
        let (taps, out) = decimator(fs, q, keep_edge(OUT, 20_000.0), 220.0).unwrap();
        it = Box::new(Decimate::new(it, len, taps, q as usize));
        (fs, len) = (out, len.div_ceil(q as usize));
    }
    let deep = read(&it.flatten().collect::<Vec<_>>());
    println!("160 dB: {usual:.2?}, 220 dB: {deep:.2?}");
    assert!(deep.thdn < usual.thdn - 10.0, "{usual:?} {deep:?}");
}

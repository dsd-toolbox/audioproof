//! Test signals of EBU Tech 3341 (2023), cases 1 to 5 and 15 to 19, and of EBU Tech 3342 (2023), cases 1 to 4, with the readings and
//! tolerances given there. Calculated from their description. `tests/loudness.rs` and `examples/compare_tools.rs` use them.
//!
//! Left out: case 6 has five channels, 7 and 8 are recordings, 9 to 14 are for the momentary and short-term loudness, which audioproof
//! does not give, and 20 to 23 depend on the filter of whoever makes them.

use std::f64::consts::PI;

pub enum Signal {
    /// A 1000 Hz sine: the level of its peak in dBFS, and seconds, one part after the other.
    Tones(&'static [(f64, f64)]),
    /// A sine with this many samples to a period, its amplitude and its phase in degrees.
    Peak(usize, f64, f64),
}
use Signal::{Peak, Tones};

pub struct Case {
    pub name: &'static str,
    /// The figure in the results of `content::analyse`.
    pub key: &'static str,
    pub answer: f64,
    /// How far below and above the answer a meter may read.
    #[allow(dead_code)] // the example has limits of its own
    pub allowed: (f64, f64),
    signal: Signal,
}

const fn case(
    name: &'static str,
    key: &'static str,
    answer: f64,
    allowed: (f64, f64),
    signal: Signal,
) -> Case {
    Case {
        name,
        key,
        answer,
        allowed,
        signal,
    }
}

const I: &str = "integrated_lufs";
const LRA: &str = "loudness_range_lu";
const TP: &str = "true_peak_dbtp";
const TENTH: (f64, f64) = (0.1, 0.1);
const ONE: (f64, f64) = (1.0, 1.0);
const PEAK: (f64, f64) = (0.4, 0.2);

pub const CASES: [Case; 14] = [
    case("Tech 3341, 1", I, -23.0, TENTH, Tones(&[(-23.0, 20.0)])),
    case("Tech 3341, 2", I, -33.0, TENTH, Tones(&[(-33.0, 20.0)])),
    case(
        "Tech 3341, 3",
        I,
        -23.0,
        TENTH,
        Tones(&[(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)]),
    ),
    case(
        "Tech 3341, 4",
        I,
        -23.0,
        TENTH,
        Tones(&[
            (-72.0, 10.0),
            (-36.0, 10.0),
            (-23.0, 60.0),
            (-36.0, 10.0),
            (-72.0, 10.0),
        ]),
    ),
    case(
        "Tech 3341, 5",
        I,
        -23.0,
        TENTH,
        Tones(&[(-26.0, 20.0), (-20.0, 20.1), (-26.0, 20.0)]),
    ),
    case(
        "Tech 3342, 1",
        LRA,
        10.0,
        ONE,
        Tones(&[(-20.0, 20.0), (-30.0, 20.0)]),
    ),
    case(
        "Tech 3342, 2",
        LRA,
        5.0,
        ONE,
        Tones(&[(-20.0, 20.0), (-15.0, 20.0)]),
    ),
    case(
        "Tech 3342, 3",
        LRA,
        20.0,
        ONE,
        Tones(&[(-40.0, 20.0), (-20.0, 20.0)]),
    ),
    case(
        "Tech 3342, 4",
        LRA,
        15.0,
        ONE,
        Tones(&[
            (-50.0, 20.0),
            (-35.0, 20.0),
            (-20.0, 20.0),
            (-35.0, 20.0),
            (-50.0, 20.0),
        ]),
    ),
    case("Tech 3341, 15", TP, -6.0, PEAK, Peak(4, 0.5, 0.0)),
    case("Tech 3341, 16", TP, -6.0, PEAK, Peak(4, 0.5, 45.0)),
    case("Tech 3341, 17", TP, -6.0, PEAK, Peak(6, 0.5, 60.0)),
    case("Tech 3341, 18", TP, -6.0, PEAK, Peak(8, 0.5, 67.5)),
    case("Tech 3341, 19", TP, 3.0, PEAK, Peak(4, 1.41, 45.0)),
];

impl Case {
    /// One channel; the signal has the same in both.
    pub fn samples(&self, fs: u32) -> Vec<f64> {
        let rate = fs as f64;
        match self.signal {
            Tones(parts) => {
                let mut x = vec![];
                for &(level, seconds) in parts {
                    let a = 10f64.powf(level / 20.0);
                    // the sine goes on through the change of level
                    let end = x.len() + (seconds * rate).round() as usize;
                    x.extend(
                        (x.len()..end).map(|k| {
                            a * (2.0 * PI * ((1000 * k) % fs as usize) as f64 / rate).sin()
                        }),
                    );
                }
                x
            }
            Peak(period, a, degrees) => {
                let (n, fade) = (fs as usize, fs as usize / 100);
                (0..n)
                    .map(|k| {
                        let turn = (k % period) as f64 / period as f64 + degrees / 360.0;
                        let edge = k.min(n - 1 - k).min(fade) as f64 / fade as f64;
                        a * edge * (2.0 * PI * turn).sin()
                    })
                    .collect()
            }
        }
    }
}

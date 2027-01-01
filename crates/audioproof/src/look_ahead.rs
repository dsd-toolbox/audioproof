//! A one-bit modulator loop that looks ahead: it follows several bit streams at a time and keeps the one with the least error.
//!
//! [`crate::modulator::dsm_run`] takes for each sample the bit that is nearest to the input of the quantiser. That bit can lead to
//! a larger error some samples later, and the noise transfer function has to be gentle enough to survive that. Here each of
//! [`WIDTH`] streams is tried with both bits, and the [`WIDTH`] results with the smallest sum of squared errors go on (the M
//! algorithm). The error stays smaller, so a steeper noise transfer function is stable, and that one leaves less noise in the audio
//! band.
//!
//! Two streams whose newest bits are the same have nearly the same future. Only the better one goes on, or all of them would soon be
//! copies of one.

/// The order of the noise transfer function.
pub(crate) const ORDER: usize = 8;
/// The streams that are followed.
pub(crate) const WIDTH: usize = 16;
/// The newest bits in which two streams have to differ.
const DIFFER: usize = 12;
/// Samples before the newest one at which a bit is final, and bits that become final at a time.
const DEPTH: usize = 2048;
const BLOCK: usize = 2048;
const RING: usize = DEPTH + BLOCK;

/// One stream that is followed.
#[derive(Clone, Copy, Default)]
struct Path {
    /// The sum of squared errors, less that of the best stream at the last block.
    cost: f64,
    /// The newest bits, the last one lowest.
    recent: u32,
    /// The loop filter (transposed direct form II). The first element is what it adds to the next input sample.
    z: [f64; ORDER],
}

/// A stream with one more bit.
#[derive(Clone, Copy, Default)]
struct Branch {
    cost: f64,
    e: f64,
    recent: u32,
    from: u32,
}

impl Branch {
    fn key(&self) -> usize {
        self.recent as usize % (1 << DIFFER)
    }
}

pub(crate) struct LookAhead {
    a: [f64; ORDER],
    /// b - a.
    d: [f64; ORDER],
    paths: [Path; WIDTH],
    /// How many of them there are, and which one is the best.
    live: usize,
    best: usize,
    /// For each value of the newest bits, the last sample (counted from 1) at which a branch with them was taken.
    seen: Vec<usize>,
    /// For the last [`RING`] samples and each stream: the stream it came from, times two, and its bit.
    trace: Vec<[u8; WIDTH]>,
    /// Samples taken, and bits given out.
    taken: usize,
    given: usize,
    limit: f64,
    /// The largest quantiser input of the best stream, and the samples at which it was above the limit.
    pub max_w: f64,
    pub over: u64,
}

impl LookAhead {
    /// `b` and `a` are the noise transfer function in z^-1, both starting with 1. A quantiser input above `limit` is an overload.
    pub fn new(b: &[f64], a: &[f64], limit: f64) -> Self {
        LookAhead {
            a: std::array::from_fn(|k| a[k + 1]),
            d: std::array::from_fn(|k| b[k + 1] - a[k + 1]),
            paths: [Path::default(); WIDTH],
            live: 1,
            best: 0,
            seen: vec![0; 1 << DIFFER],
            trace: vec![[0; WIDTH]; RING],
            taken: 0,
            given: 0,
            limit,
            max_w: 0.0,
            over: 0,
        }
    }

    /// Take `u`, the input at the rate of the output, and add the bits that are final to `out`.
    pub fn push(&mut self, u: &[f64], out: &mut Vec<i8>) {
        for &v in u {
            self.step(v);
            if self.taken - self.given == RING {
                self.give(BLOCK, out);
            }
        }
    }

    /// Add the last bits to `out`.
    pub fn finish(&mut self, out: &mut Vec<i8>) {
        self.give(self.taken - self.given, out);
    }

    fn step(&mut self, u: f64) {
        self.taken += 1;
        let mut next = [Branch::default(); WIDTH];
        let mut n = 0;
        // the place in `next` with the largest cost, once all are taken
        let mut worst = 0;
        // the bit that is nearest to the quantiser's input first: most of the others are too far off then
        for near in [true, false] {
            for (from, p) in self.paths[..self.live].iter().enumerate() {
                let w = u + p.z[0];
                let bit = (w >= 0.0) == near;
                let e = if bit { 1.0 } else { -1.0 } - w;
                let cost = p.cost + e * e;
                if n == WIDTH && cost >= next[worst].cost {
                    continue;
                }
                let new = Branch {
                    cost,
                    e,
                    recent: (p.recent << 1) | u32::from(bit),
                    from: from as u32,
                };
                // its place: that of its twin, a new one, or that of the worst one
                let at = if self.seen[new.key()] == self.taken {
                    let twin = (0..n).find(|&i| next[i].key() == new.key()).unwrap_or(0);
                    if next[twin].cost <= cost {
                        continue;
                    }
                    twin
                } else if n < WIDTH {
                    n += 1;
                    n - 1
                } else {
                    self.seen[next[worst].key()] = 0;
                    worst
                };
                self.seen[new.key()] = self.taken;
                next[at] = new;
                if n == WIDTH {
                    worst = 0;
                    for i in 1..WIDTH {
                        if next[i].cost > next[worst].cost {
                            worst = i;
                        }
                    }
                }
            }
        }
        self.best = 0;
        for i in 1..n {
            if next[i].cost < next[self.best].cost {
                self.best = i;
            }
        }
        let w = (u + self.paths[next[self.best].from as usize].z[0]).abs();
        self.max_w = self.max_w.max(w);
        self.over += u64::from(w > self.limit);
        let row = &mut self.trace[(self.taken - 1) % RING];
        let old = self.paths;
        for ((new, br), t) in self.paths.iter_mut().zip(&next[..n]).zip(row) {
            let p = &old[br.from as usize];
            let s = p.z[0];
            for k in 0..ORDER {
                let above = if k + 1 < ORDER { p.z[k + 1] } else { 0.0 };
                new.z[k] = above + self.d[k] * br.e - self.a[k] * s;
            }
            new.cost = br.cost;
            new.recent = br.recent;
            *t = (br.from as u8) << 1 | (br.recent & 1) as u8;
        }
        self.live = n;
    }

    /// The oldest `n` bits of the best stream are final: give them out, and let no stream win that does not share them.
    fn give(&mut self, n: usize, out: &mut Vec<i8>) {
        let end = self.given + n;
        // the place that stream `j` had after sample `end`
        let back = |mut j: usize| {
            for t in (end..self.taken).rev() {
                j = usize::from(self.trace[t % RING][j] >> 1);
            }
            j
        };
        let mut j = back(self.best);
        let shared: [bool; WIDTH] = std::array::from_fn(|i| i < self.live && back(i) == j);
        let first = out.len();
        out.resize(first + n, 0);
        for t in (self.given..end).rev() {
            let v = self.trace[t % RING][j];
            out[first + t - self.given] = if v & 1 == 1 { 1 } else { -1 };
            j = usize::from(v >> 1);
        }
        let least = self.paths[self.best].cost;
        for (p, shared) in self.paths.iter_mut().zip(shared) {
            // a stream that does not share them keeps its place, which the trace names
            p.cost = if shared {
                p.cost - least
            } else {
                f64::INFINITY
            };
        }
        self.given = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modulator::{design_ntf, dsm_run, DsmState};

    const LEN: usize = 60_000;

    fn design() -> (Vec<f64>, Vec<f64>) {
        design_ntf(ORDER, 1.5, 2_822_400.0, 20_000.0)
    }

    fn input(n: usize) -> Vec<f64> {
        (0..n)
            .map(|k| 0.5 * (0.0022 * k as f64 + 1.0).sin())
            .collect()
    }

    /// The sum of squared errors of these bits, from the definition of the loop: e = v - w, w = u + s.
    fn cost(u: &[f64], v: &[i8], b: &[f64], a: &[f64]) -> f64 {
        let (mut e, mut s) = (vec![0.0; u.len()], vec![0.0; u.len()]);
        for n in 0..u.len() {
            for k in 1..=ORDER.min(n) {
                s[n] += (b[k] - a[k]) * e[n - k] - a[k] * s[n - k];
            }
            e[n] = f64::from(v[n]) - u[n] - s[n];
        }
        e.iter().map(|e| e * e).sum()
    }

    fn look_ahead(u: &[f64], b: &[f64], a: &[f64]) -> Vec<i8> {
        let (mut l, mut v) = (LookAhead::new(b, a, 2.5), vec![]);
        for piece in u.chunks(7919) {
            l.push(piece, &mut v);
        }
        l.finish(&mut v);
        assert_eq!((v.len(), l.over), (u.len(), 0));
        v
    }

    /// Four samples have 16 streams, which are all followed: the answer is the best of them.
    #[test]
    fn a_short_input_gets_the_best_bits_there_are() {
        let (b, a) = design();
        for start in 0..500 {
            let u = &input(504)[start..start + 4];
            let all = (0..16).map(|m| [0, 1, 2, 3].map(|k| if m >> k & 1 == 1 { 1 } else { -1 }));
            let least = all.map(|v| cost(u, &v, &b, &a)).fold(f64::MAX, f64::min);
            let got = cost(u, &look_ahead(u, &b, &a), &b, &a);
            assert!((got - least).abs() < 1e-12, "{start}: {got}, not {least}");
        }
    }

    #[test]
    #[ignore = "prints the time of one sample"]
    fn speed() {
        let ((b, a), u) = (design(), input(1 << 22));
        let t = std::time::Instant::now();
        look_ahead(&u, &b, &a);
        println!("{} ns", t.elapsed().as_nanos() as f64 / u.len() as f64);
    }

    /// The bits given out are one stream: put together from two, its error would grow without end.
    #[test]
    fn a_long_input_has_less_error_than_in_the_usual_loop() {
        let (b, a) = design();
        let u = input(LEN);
        let mut usual = vec![0; LEN];
        dsm_run(
            &u,
            &mut usual,
            &b,
            &a,
            &mut DsmState::new(ORDER),
            2.0,
            &mut 0.0,
        );
        let [usual, ahead] = [usual, look_ahead(&u, &b, &a)].map(|v| cost(&u, &v, &b, &a));
        println!(
            "mean squared error: {} and {}",
            usual / LEN as f64,
            ahead / LEN as f64
        );
        assert!(ahead < 0.98 * usual, "{ahead}, {usual}");
    }
}

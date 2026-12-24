//! numpy's `default_rng(seed)`: `SeedSequence` + PCG64 (XSL-RR 128/64) and `random()` doubles, bit for
//! bit, so the dithered silence of the tests is the same signal as Python's.

const INIT_A: u32 = 0x43b0d7e5;
const MULT_A: u32 = 0x931e8875;
const INIT_B: u32 = 0x8b51f9dd;
const MULT_B: u32 = 0x58f38ded;
const MIX_L: u32 = 0xca01f9dd;
const MIX_R: u32 = 0x4973f715;
const MULT: u128 = 0x2360ED051FC65DA44385DF649FCCF645;

fn hashmix(v: u32, c: &mut u32) -> u32 {
    let mut v = v ^ *c;
    *c = c.wrapping_mul(MULT_A);
    v = v.wrapping_mul(*c);
    v ^ (v >> 16)
}

fn mix(x: u32, y: u32) -> u32 {
    let r = MIX_L.wrapping_mul(x).wrapping_sub(MIX_R.wrapping_mul(y));
    r ^ (r >> 16)
}

/// `SeedSequence(seed).generate_state(4, uint64)`.
fn seed_state(seed: u64) -> [u64; 4] {
    let mut ent = vec![seed as u32];
    if seed >> 32 != 0 {
        ent.push((seed >> 32) as u32);
    }
    let mut c = INIT_A;
    let mut pool = [0u32; 4];
    for (i, p) in pool.iter_mut().enumerate() {
        *p = hashmix(ent.get(i).copied().unwrap_or(0), &mut c);
    }
    for s in 0..4 {
        for d in 0..4 {
            if s != d {
                let h = hashmix(pool[s], &mut c);
                pool[d] = mix(pool[d], h);
            }
        }
    }
    let mut c = INIT_B;
    let mut w = [0u32; 8];
    for (i, o) in w.iter_mut().enumerate() {
        let mut v = pool[i % 4] ^ c;
        c = c.wrapping_mul(MULT_B);
        v = v.wrapping_mul(c);
        *o = v ^ (v >> 16);
    }
    let mut out = [0u64; 4];
    for i in 0..4 {
        out[i] = w[2 * i] as u64 | (w[2 * i + 1] as u64) << 32;
    }
    out
}

pub struct Pcg64 {
    state: u128,
    inc: u128,
}

impl Pcg64 {
    pub fn seed(seed: u64) -> Self {
        let v = seed_state(seed);
        let init = (v[0] as u128) << 64 | v[1] as u128;
        let seq = (v[2] as u128) << 64 | v[3] as u128;
        let mut r = Pcg64 {
            state: 0,
            inc: (seq << 1) | 1,
        };
        r.step();
        r.state = r.state.wrapping_add(init);
        r.step();
        r
    }
    fn step(&mut self) {
        self.state = self.state.wrapping_mul(MULT).wrapping_add(self.inc);
    }
    pub fn next_u64(&mut self) -> u64 {
        self.step();
        let s = self.state;
        ((s >> 64) as u64 ^ s as u64).rotate_right((s >> 122) as u32)
    }
    /// `Generator.random()`: a double in [0, 1).
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9007199254740992.0)
    }
}

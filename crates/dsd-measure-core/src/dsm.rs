//! Delta-sigma core: the same operations, in the same order, as `csrc/dsm.c`.
//! No fused multiply-add (nothing calls `mul_add`), so the output is bit-identical.
use crate::error::{Error, Result};
use crate::progress::Progress;

/// Modulator state, in/out so a long signal can be processed in pieces.
#[derive(Clone, Debug)]
pub struct State {
    /// Last `order` errors, newest first.
    pub ebuf: Vec<f64>,
    /// Last `order` values of s = (NTF-1)*e, newest first.
    pub sbuf: Vec<f64>,
    /// Largest |w| seen so far.
    pub wmax: f64,
    /// Samples with |w| > limit so far.
    pub over: u64,
}

impl State {
    pub fn new(order: usize) -> Self {
        State { ebuf: vec![0.0; order], sbuf: vec![0.0; order], wmax: 0.0, over: 0 }
    }
}

/// Run `u` through the NTF `b`/`a` (monic, `a[0] = b[0] = 1`, length `order + 1`), writing +1/-1 to `v`.
pub fn run(u: &[f64], v: &mut [i8], b: &[f64], a: &[f64], limit: f64, st: &mut State) -> Result<()> {
    let order = a.len().saturating_sub(1);
    if order == 0 || b.len() != a.len() || st.ebuf.len() != order || st.sbuf.len() != order {
        return Err(Error::Argument("NTF coefficients and state must have the same order, at least 1".into()));
    }
    if u.len() != v.len() {
        return Err(Error::Argument("input and output lengths differ".into()));
    }
    let mut wm = st.wmax;
    let mut over = 0u64;
    for i in 0..u.len() {
        let mut acc = 0.0f64;
        for k in 1..=order {
            acc += (b[k] - a[k]) * st.ebuf[k - 1] - a[k] * st.sbuf[k - 1];
        }
        let s = acc;
        let w = u[i] + s;
        let q = if w >= 0.0 { 1.0 } else { -1.0 };
        let e = q - w;
        if w > limit || w < -limit {
            over += 1;
        }
        if w > wm {
            wm = w;
        }
        if -w > wm {
            wm = -w;
        }
        for k in (1..order).rev() {
            st.ebuf[k] = st.ebuf[k - 1];
            st.sbuf[k] = st.sbuf[k - 1];
        }
        st.ebuf[0] = e;
        st.sbuf[0] = s;
        v[i] = q as i8;
    }
    st.wmax = wm;
    st.over += over;
    Ok(())
}

/// As [`run`], in pieces of at most [`Progress::MAX_STEP`] samples with a progress report and a
/// cancellation check between pieces. The bits do not depend on where the pieces are cut.
pub fn run_with_progress(
    u: &[f64], v: &mut [i8], b: &[f64], a: &[f64], limit: f64, st: &mut State, p: &mut Progress,
) -> Result<()> {
    let total = u.len() as u64;
    let mut done = 0usize;
    while done < u.len() {
        p.step(done as u64, total, "modulate")?;
        let end = (done + Progress::MAX_STEP).min(u.len());
        run(&u[done..end], &mut v[done..end], b, a, limit, st)?;
        done = end;
    }
    p.step(total, total, "modulate")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::CancelToken;

    fn fnv(v: &[i8]) -> u64 {
        let mut h = 0xcbf29ce484222325u64;
        for &x in v {
            h ^= x as u8 as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    fn input(n: usize) -> Vec<f64> {
        (0..n).map(|i| 0.5 * (((i * 37) % 101) as f64 / 50.0 - 1.0)).collect()
    }

    const B: [f64; 4] = [1.0, -2.0, 1.5, -0.5];
    const A: [f64; 4] = [1.0, -0.4, 0.1, -0.01];

    // Golden values from csrc/dsm.c (gcc -O2 -ffp-contract=off), 100000 samples, limit 1.5.
    #[test]
    fn matches_the_c_core() {
        let u = input(100_000);
        let mut v = vec![0i8; u.len()];
        let mut st = State::new(3);
        run(&u, &mut v, &B, &A, 1.5, &mut st).unwrap();
        assert_eq!(fnv(&v), 0x937b5e3ea87b7271);
        assert_eq!(st.over, 10395);
        assert_eq!(st.wmax.to_bits(), 0x4001_3d98_fefa_bfcf); // 0x1.13d98fefabfcfp+1
    }

    #[test]
    fn pieces_give_the_same_bits() {
        let u = input(100_000);
        let mut v1 = vec![0i8; u.len()];
        let mut v2 = vec![0i8; u.len()];
        let mut s1 = State::new(3);
        let mut s2 = State::new(3);
        run(&u, &mut v1, &B, &A, 1.5, &mut s1).unwrap();
        for (cu, cv) in u.chunks(777).zip(v2.chunks_mut(777)) {
            run(cu, cv, &B, &A, 1.5, &mut s2).unwrap();
        }
        assert_eq!(v1, v2);
        assert_eq!(s1.over, s2.over);
        assert_eq!(s1.wmax.to_bits(), s2.wmax.to_bits());
    }

    #[test]
    fn cancel_is_honoured() {
        let u = input(10);
        let mut v = vec![0i8; 10];
        let t = CancelToken::new();
        t.cancel();
        let mut p = Progress::with_token(t);
        let r = run_with_progress(&u, &mut v, &B, &A, 1.5, &mut State::new(3), &mut p);
        assert!(matches!(r, Err(Error::Cancelled)));
    }

    #[test]
    fn bad_order_is_a_typed_error() {
        let mut v = [0i8; 1];
        assert!(matches!(run(&[0.0], &mut v, &[1.0], &[1.0], 1.0, &mut State::new(0)), Err(Error::Argument(_))));
    }
}

//! Small dense least squares (`numpy.linalg.lstsq` for full-rank problems).

/// Least-squares solution of `basis * coef = y` by Householder QR; `basis` is row-major `m x n`
/// with `m >= n` and full column rank (numpy uses an SVD, which also handles rank deficiency;
/// this does not). rel 1e-12 against numpy on well-conditioned problems.
pub fn lstsq(basis: &[f64], m: usize, n: usize, y: &[f64]) -> Vec<f64> {
    assert!(basis.len() == m * n && y.len() == m && m >= n);
    let mut a = basis.to_vec();
    let mut b = y.to_vec();
    for k in 0..n {
        let mut norm = 0.0;
        for i in k..m {
            norm += a[i * n + k] * a[i * n + k];
        }
        let norm = norm.sqrt();
        if norm == 0.0 {
            continue;
        }
        let alpha = if a[k * n + k] > 0.0 { -norm } else { norm };
        let mut v: Vec<f64> = (k..m).map(|i| a[i * n + k]).collect();
        v[0] -= alpha;
        let vn: f64 = v.iter().map(|t| t * t).sum();
        if vn == 0.0 {
            continue;
        }
        for j in k..n {
            let d: f64 = (k..m).map(|i| v[i - k] * a[i * n + j]).sum();
            let f = 2.0 * d / vn;
            for i in k..m {
                a[i * n + j] -= f * v[i - k];
            }
        }
        let d: f64 = (k..m).map(|i| v[i - k] * b[i]).sum();
        let f = 2.0 * d / vn;
        for i in k..m {
            b[i] -= f * v[i - k];
        }
    }
    let mut c = vec![0.0; n];
    for k in (0..n).rev() {
        let mut s = b[k];
        for j in k + 1..n {
            s -= a[k * n + j] * c[j];
        }
        c[k] = s / a[k * n + k];
    }
    c
}

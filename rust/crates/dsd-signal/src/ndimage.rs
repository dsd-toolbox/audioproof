//! `scipy.ndimage` pieces.

/// `scipy.ndimage.median_filter(x, size=size, mode="nearest")` for 1-D input and odd `size`.
/// Exactly scipy's result (the median of an odd count is an element).
pub fn median_filter_nearest(x: &[f64], size: usize) -> Vec<f64> {
    assert!(size % 2 == 1, "odd sizes only");
    let n = x.len() as i64;
    let half = (size / 2) as i64;
    let mut win = vec![0.0; size];
    (0..n)
        .map(|i| {
            for (j, w) in win.iter_mut().enumerate() {
                let k = (i + j as i64 - half).clamp(0, n - 1);
                *w = x[k as usize];
            }
            win.sort_by(|a, b| a.partial_cmp(b).unwrap());
            win[size / 2]
        })
        .collect()
}

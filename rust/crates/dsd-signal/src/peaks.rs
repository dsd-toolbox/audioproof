//! Peak finding (`scipy.signal.find_peaks`, the `height` option only).

/// `scipy.signal.find_peaks(x, height=height)[0]`: indices of local maxima (the middle of a flat
/// top, rounded down) whose value is at least `height`. Exactly scipy's result.
pub fn find_peaks_height(x: &[f64], height: f64) -> Vec<usize> {
    let mut peaks = vec![];
    let n = x.len();
    if n < 3 {
        return peaks;
    }
    let mut i = 1;
    let i_max = n - 1;
    while i < i_max {
        if x[i - 1] < x[i] {
            let mut ahead = i + 1;
            while ahead < i_max && x[ahead] == x[i] {
                ahead += 1;
            }
            if x[ahead] < x[i] {
                let (left, right) = (i, ahead - 1);
                peaks.push((left + right) / 2);
                i = ahead;
            }
        }
        i += 1;
    }
    peaks.retain(|&p| x[p] >= height);
    peaks
}

//! How a prediction is judged: its Spearman rank correlation with the
//! target, and the mean result of acting on it after a round trip.

fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0; values.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i;
        while j + 1 < order.len() && values[order[j + 1]] == values[order[i]] {
            j += 1;
        }
        let rank = (i + j) as f64 / 2.0;
        for k in i..=j {
            ranks[order[k]] = rank;
        }
        i = j + 1;
    }
    ranks
}

/// Spearman correlation of `a` and `b`; `0` when either is constant.
#[must_use]
pub fn spearman(a: &[f64], b: &[f64]) -> f64 {
    let (ra, rb) = (ranks(a), ranks(b));
    let n = ra.len() as f64;
    let (ma, mb) = (ra.iter().sum::<f64>() / n, rb.iter().sum::<f64>() / n);
    let cov: f64 = ra.iter().zip(&rb).map(|(x, y)| (x - ma) * (y - mb)).sum();
    let va: f64 = ra.iter().map(|x| (x - ma).powi(2)).sum();
    let vb: f64 = rb.iter().map(|y| (y - mb).powi(2)).sum();
    if va == 0.0 || vb == 0.0 {
        0.0
    } else {
        cov / (va * vb).sqrt()
    }
}

/// Acting on the top `share` of `|signal|`: the count and the mean of
/// `sign(signal) * y - cost`, bps.
#[must_use]
pub fn acted(signal: &[f64], y: &[f64], share: f64, cost: f64) -> (usize, f64) {
    let mut sizes: Vec<f64> = signal.iter().map(|s| s.abs()).collect();
    sizes.sort_by(f64::total_cmp);
    let cut = sizes[((1.0 - share) * sizes.len() as f64) as usize % sizes.len().max(1)];
    let taken: Vec<f64> = signal
        .iter()
        .zip(y)
        .filter(|(s, _)| s.abs() >= cut && **s != 0.0)
        .map(|(s, y)| s.signum() * y - cost)
        .collect();
    let mean = if taken.is_empty() {
        0.0
    } else {
        taken.iter().sum::<f64>() / taken.len() as f64
    };
    (taken.len(), mean)
}

#[cfg(test)]
mod spec {
    use super::{acted, spearman};

    #[test]
    fn ranks_and_results() {
        assert!((spearman(&[1.0, 2.0, 3.0], &[10.0, 20.0, 30.0]) - 1.0).abs() < 1e-12);
        assert!((spearman(&[1.0, 2.0, 3.0], &[3.0, 2.0, 1.0]) + 1.0).abs() < 1e-12);
        let (n, mean) = acted(&[1.0, -2.0, 0.1, 0.2], &[5.0, -10.0, 1.0, 1.0], 0.5, 1.0);
        assert_eq!(n, 2);
        assert!((mean - 6.5).abs() < 1e-12);
    }
}

//! The line a channel leans along.
//!
//! Definition: over `n` mids `m_0..m_{n-1}`, one per step, `b` is the
//! least-squares slope of `m_i` on `i`, in price per step. Moving every
//! mid along that slope to the newest step, `m'_i = m_i + b x (n - 1 - i)`,
//! straightens the window: the high and low of `m'` are the channel's
//! edges where the line stands now. The window leans when the line moved
//! more than the straightened width over it, `|b| x (n - 1) > max m' -
//! min m'`: the low edge at the end is above the high edge at the start,
//! or the reverse. Otherwise it is flat and read as it is (`b = 0`).
//! The rule has no parameter: the width it compares against is the
//! channel's own.
//! Units: prices in quote per base, the slope in quote per base per step.
//! Source: the linear regression channel, a least-squares trend line with
//! parallel bands (Raff, 1996, "Trading the Regression Channel").
use crate::Direction;

/// A window read along its line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Straightened {
    /// The mids moved along the line to the newest step; the mids as they
    /// are when the window is flat.
    pub mids: Vec<f64>,
    /// Price per step; zero when the window is flat.
    pub slope: f64,
}

impl Straightened {
    /// The side the window leans to; `None` when flat.
    pub fn lean(&self) -> Option<Direction> {
        if self.slope > 0.0 {
            Some(Direction::Up)
        } else if self.slope < 0.0 {
            Some(Direction::Down)
        } else {
            None
        }
    }
}

/// Least-squares slope of `mids` on their index; zero for fewer than two.
fn slope(mids: &[f64]) -> f64 {
    let n = mids.len() as f64;
    if mids.len() < 2 {
        return 0.0;
    }
    let mean_i = (n - 1.0) / 2.0;
    let mean_m = mids.iter().sum::<f64>() / n;
    let (mut cov, mut var) = (0.0, 0.0);
    for (i, mid) in mids.iter().enumerate() {
        let di = i as f64 - mean_i;
        cov += di * (mid - mean_m);
        var += di * di;
    }
    cov / var
}

fn range(mids: &[f64]) -> f64 {
    let low = mids.iter().copied().fold(f64::INFINITY, f64::min);
    let high = mids.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    high - low
}

/// `mids` read along their line when they lean, as they are otherwise.
pub(crate) fn straighten(mids: &[f64]) -> Straightened {
    let b = slope(mids);
    let last = mids.len().saturating_sub(1);
    let moved: Vec<f64> = mids
        .iter()
        .enumerate()
        .map(|(i, mid)| mid + b * (last - i) as f64)
        .collect();
    if b.is_finite() && (b * last as f64).abs() > range(&moved) {
        Straightened {
            mids: moved,
            slope: b,
        }
    } else {
        Straightened {
            mids: mids.to_vec(),
            slope: 0.0,
        }
    }
}

#[cfg(test)]
mod spec {
    use super::*;

    #[test]
    fn a_straight_rise_with_small_swings_leans_and_straightens_to_the_swings() {
        let mids: Vec<f64> = (0..100)
            .map(|i| 100.0 + i as f64 + if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        let line = straighten(&mids);
        assert_eq!(line.lean(), Some(Direction::Up));
        assert!((line.slope - 1.0).abs() < 0.01);
        assert!(range(&line.mids) < 1.1, "{}", range(&line.mids));
        // Moved to the newest step: the swings stand around the last mid.
        assert!((line.mids[99] - mids[99]).abs() < 1e-9);
    }

    #[test]
    fn swings_wider_than_their_drift_are_flat_and_read_as_they_are() {
        let mids: Vec<f64> = (0..100)
            .map(|i| 100.0 + 0.01 * i as f64 + if i % 10 < 5 { 3.0 } else { -3.0 })
            .collect();
        let line = straighten(&mids);
        assert_eq!((line.lean(), line.slope), (None, 0.0));
        assert_eq!(line.mids, mids);
    }

    #[test]
    fn a_fall_leans_down() {
        let mids: Vec<f64> = (0..50).map(|i| 200.0 - 2.0 * i as f64).collect();
        assert_eq!(straighten(&mids).lean(), Some(Direction::Down));
    }
}

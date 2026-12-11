//! Hurst persistence on one-minute bars, new in V2.
//!
//! Definition: whether the recent one-minute closes behave as a persistent
//! or as a mean-reverting path, applied to the move they made.
//! Formula: with `x = ln(close)`, the mean squared increment at lag `k` is
//! `m(k) = mean((x[t + k] - x[t])^2)` for `k = 1, 2, 4, ...` up to
//! `max_lag`; `H` is the least-squares slope of `0.5 x ln m(k)` on `ln k`,
//! clamped to `[0, 1]`. The reading is `v = sign(x_last - x_first) x (2H -
//! 1)`: with `H > 0.5` the move votes for itself, with `H < 0.5` against.
//! Units: prices in, a ratio in `[-1, 1]` out; closes are ordered oldest to
//! newest and the last `bars` are used.
//! Source: the generalized Hurst exponent at `q = 2`, Di Matteo, Aste and
//! Dacorogna (2005), "Long-Term Memories of Developed and Emerging Markets",
//! Journal of Banking and Finance 29(4); Hurst (1951) for the exponent.
//! Hypothesis: a persistent path continues its move and an anti-persistent
//! one gives it back.
//! Honest status: experimental. On two hours of one-minute bars the estimate
//! is noisy and biased by microstructure; because the increments are not
//! demeaned, a steady drift reads as persistence, which is intended here.
//! Validation: none yet. The scale, the bars and the lags are hypothesis
//! parameters from `piece_hurst`.
use v2_operation_settings::{HurstPieceSettings, OperationSnapshot};

use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "hurst",
    family: EvidenceFamily::Regime,
    role: HorizonRole::Thesis,
};

/// The scaling exponent of positive `closes` over lags `1, 2, 4, ...` up
/// to `max_lag`; `None` without movement at some lag or with too few
/// closes to see the longest lag twice.
pub fn hurst_exponent(closes: &[f64], max_lag: usize) -> Option<f64> {
    if closes.len() <= max_lag.checked_mul(2)? {
        return None;
    }
    let logs: Vec<f64> = closes.iter().map(|close| close.ln()).collect();
    let (mut n, mut sum_x, mut sum_y, mut sum_xx, mut sum_xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut lag = 1;
    while lag <= max_lag {
        let squares = logs.windows(lag + 1).map(|w| (w[lag] - w[0]).powi(2));
        let mean = squares.sum::<f64>() / (logs.len() - lag) as f64;
        if !(mean.is_finite() && mean > 0.0) {
            return None;
        }
        let (x, y) = ((lag as f64).ln(), mean.ln() / 2.0);
        n += 1.0;
        sum_x += x;
        sum_y += y;
        sum_xx += x * x;
        sum_xy += x * y;
        lag *= 2;
    }
    let spread = n * sum_xx - sum_x * sum_x;
    (spread > 0.0).then(|| ((n * sum_xy - sum_x * sum_y) / spread).clamp(0.0, 1.0))
}

/// The signed measurement: positive votes up.
fn signed(closes: Vec<f64>, keys: &HurstPieceSettings) -> Measured<f64> {
    let Some(start) = closes.len().checked_sub(keys.bars) else {
        return Measured::WarmingUp;
    };
    let recent = &closes[start..];
    if !recent.iter().all(|close| close.is_finite() && *close > 0.0) {
        return Measured::Invalid;
    }
    let (Some(first), Some(last)) = (recent.first(), recent.last()) else {
        return Measured::WarmingUp;
    };
    let net = (last / first).ln();
    match hurst_exponent(recent, keys.max_lag) {
        Some(hurst) if net != 0.0 => Measured::Ready(net.signum() * (2.0 * hurst - 1.0)),
        _ => Measured::Ready(0.0),
    }
}

/// Freezes one reading as the `hurst` piece.
pub fn hurst_piece(
    reading: Frozen<Vec<f64>>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.hurst.scale(),
        reading.then(|closes| signed(closes, &settings.pieces.hurst)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    /// Closes whose log follows `step(t)` summed from 100.
    fn path(bars: usize, step: impl Fn(usize) -> f64) -> Vec<f64> {
        let mut log = 100.0_f64.ln();
        (0..bars)
            .map(|t| {
                log += step(t);
                log.exp()
            })
            .collect()
    }

    /// A deterministic stream of signs with no memory.
    fn coin(t: usize) -> f64 {
        // SplitMix64 finalizer of the step index.
        let mut z = (t as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        if (z ^ (z >> 31)) & 1 == 0 { 1.0 } else { -1.0 }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let rising = path(120, |_| 0.0002);
        let falling = rising.iter().map(|close| 10_000.0 / close).collect();
        holds(hurst_piece, rising, falling);
    }

    #[test]
    fn a_steady_drift_is_fully_persistent_and_votes_for_its_move() {
        let rising = path(120, |_| 0.0002);
        near(hurst_exponent(&rising, 16).unwrap(), 1.0);
        near(strength(hurst_piece, rising), 1.0);
    }

    #[test]
    fn a_memoryless_walk_sits_near_one_half_and_is_no_signal() {
        let walk = path(1_024, |t| 0.0002 * coin(t));
        let hurst = hurst_exponent(&walk, 16).unwrap();
        assert!((hurst - 0.5).abs() < 0.1, "{hurst}");
    }

    #[test]
    fn a_path_that_gives_back_every_move_votes_against_its_move() {
        // Alternating steps with a small drift so the net move is up.
        let choppy = path(120, |t| if t % 2 == 0 { 0.0011 } else { -0.001 });
        let hurst = hurst_exponent(&choppy, 16).unwrap();
        assert!(hurst < 0.3, "{hurst}");
        assert!(strength(hurst_piece, choppy) < -0.4);
    }

    #[test]
    fn too_few_bars_warm_up_a_flat_path_is_no_signal_and_a_bad_price_is_invalid() {
        let short = path(119, |_| 0.0002);
        assert_eq!(reason(hurst_piece, short), Some(Abstention::WarmingUp));
        let flat = vec![100.0; 120];
        assert_eq!(reason(hurst_piece, flat), Some(Abstention::NoSignal));
        let mut broken = path(120, |_| 0.0002);
        broken[60] = 0.0;
        assert_eq!(reason(hurst_piece, broken), Some(Abstention::InputInvalid));
    }
}

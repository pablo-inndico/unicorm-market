//! Cumulative volume delta over one to five minutes, new in V2.
//!
//! Definition: the net aggressor notional of the last completed one-minute
//! buckets, as a share of everything traded in them.
//! Formula: over the last `minutes` buckets, `v = sum(buy - sell) /
//! sum(buy + sell)`. Buckets are ordered oldest to newest and only completed
//! minutes are passed; warming up with fewer than `minutes`.
//! Units: quote amounts in, ratio in `[-1, 1]` out.
//! Source: Chordia and Subrahmanyam (2004), "Order Imbalance and Individual
//! Stock Returns: Theory and Evidence", Journal of Financial Economics 72(3):
//! order imbalance over an interval predicts the next interval's return.
//! Hypothesis: net aggressive buying sustained over minutes marks the side
//! that is paying to trade and the price follows it at the thesis horizon.
//! Difference from `trade_imbalance`: that piece reads the last seconds as a
//! risk check; this one reads whole minutes as a thesis.
//! Validation: none yet; experimental. The scale and the window are
//! hypothesis parameters from `piece_cvd`.
use crate::units::QuoteAmount;
use v2_operation_settings::{CvdPieceSettings, OperationSnapshot};

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "cvd",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Thesis,
};

/// Aggressor notional of one completed minute, in quote units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MinuteDelta {
    pub buy_quote: QuoteAmount,
    pub sell_quote: QuoteAmount,
}

/// The signed measurement: positive votes up.
fn signed(buckets: Vec<MinuteDelta>, keys: &CvdPieceSettings) -> Measured<f64> {
    let Some(start) = buckets.len().checked_sub(keys.minutes) else {
        return Measured::WarmingUp;
    };
    let (mut buy, mut sell) = (0.0, 0.0);
    for bucket in &buckets[start..] {
        if !(bucket.buy_quote >= 0.0 && bucket.sell_quote >= 0.0) {
            return Measured::Invalid;
        }
        buy += bucket.buy_quote;
        sell += bucket.sell_quote;
    }
    measure::imbalance(buy, sell)
}

/// Freezes one reading as the `cvd` piece.
pub fn cvd_piece(
    reading: Frozen<Vec<MinuteDelta>>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.cvd.scale(),
        reading.then(|buckets| signed(buckets, &settings.pieces.cvd)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn minute(buy_quote: f64, sell_quote: f64) -> MinuteDelta {
        MinuteDelta {
            buy_quote,
            sell_quote,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let buying = vec![
            minute(700.0, 300.0),
            minute(600.0, 400.0),
            minute(650.0, 350.0),
        ];
        let selling = buying
            .iter()
            .map(|m| minute(m.sell_quote, m.buy_quote))
            .collect();
        holds(cvd_piece, buying, selling);
    }

    #[test]
    fn the_net_share_of_the_last_three_minutes_is_the_strength() {
        // An older minute of pure selling is outside the window.
        let buckets = vec![
            minute(0.0, 9_000.0),
            minute(700.0, 300.0),
            minute(600.0, 400.0),
            minute(650.0, 350.0),
        ];
        // (1950 - 1050) / 3000 = 0.3 over a saturation of 0.5
        near(strength(cvd_piece, buckets), 0.6);
    }

    #[test]
    fn too_few_minutes_warm_up_and_two_sided_minutes_are_no_signal() {
        let short = vec![minute(700.0, 300.0); 2];
        assert_eq!(reason(cvd_piece, short), Some(Abstention::WarmingUp));
        let even = vec![minute(520.0, 480.0); 3];
        assert_eq!(reason(cvd_piece, even), Some(Abstention::NoSignal));
        let quiet = vec![minute(0.0, 0.0); 3];
        assert_eq!(reason(cvd_piece, quiet), Some(Abstention::NoSignal));
    }

    #[test]
    fn a_negative_or_non_finite_amount_is_invalid_input() {
        for bad in [minute(-1.0, 5.0), minute(f64::NAN, 5.0)] {
            let buckets = vec![minute(7.0, 3.0), bad, minute(7.0, 3.0)];
            assert_eq!(reason(cvd_piece, buckets), Some(Abstention::InputInvalid));
        }
    }
}

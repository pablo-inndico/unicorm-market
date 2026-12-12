//! Signed-flow persistence, ported from V1 (a "bounded proxy" there).
//!
//! Definition: how one-sided the recent blend of aggressor flow and resting
//! depth has been, signed by the most recent sample.
//! Formula, as in V1: per sample `s = clamp(w x flow + (1 - w) x depth, -1,
//! 1)` with `flow = (buy - sell) / (buy + sell)` and `depth = (bid - ask) /
//! (bid + ask)`; over the last `window` samples (at least `min_samples`),
//! `mean = sum(s) / n`. The reading is `|mean|` with the sign of the newest
//! sample, not of the mean.
//! Units: base quantities in, ratio in `[-1, 1]` out. Samples are ordered
//! oldest to newest.
//! Source: V1 proxy. Persistence of signed order flow is documented by Lillo
//! and Farmer (2004), "The Long Memory of the Efficient Market", Studies in
//! Nonlinear Dynamics and Econometrics 8(3); this formula is not theirs.
//! Honest status: the 0.75/0.25 blend, the window of 8 and the sign taken
//! from the newest sample are V1 choices without a derivation; a newest
//! sample against the mean votes against the mean. V1 also scaled a
//! reliability by the share of aligned samples; reliability is the
//! scoreboard's to measure and is not carried here. Nothing is validated.
use crate::units::BaseQuantity;
use v2_operation_settings::{FlowPersistencePieceSettings, OperationSnapshot};

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "flow_persistence",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Risk,
};

/// Aggressor quantities and resting depth of one event, in base units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowSample {
    pub buy_base: BaseQuantity,
    pub sell_base: BaseQuantity,
    pub bid_depth_base: BaseQuantity,
    pub ask_depth_base: BaseQuantity,
}

/// The signed measurement: positive votes up.
fn signed(samples: Vec<FlowSample>, keys: &FlowPersistencePieceSettings) -> Measured<f64> {
    let recent = &samples[samples.len().saturating_sub(keys.window)..];
    if recent.len() < keys.min_samples {
        return Measured::WarmingUp;
    }
    let (mut sum, mut newest) = (0.0, 0.0);
    for sample in recent {
        let flow = measure::imbalance(sample.buy_base, sample.sell_base);
        let depth = measure::imbalance(sample.bid_depth_base, sample.ask_depth_base);
        let (Measured::Ready(flow), Measured::Ready(depth)) = (flow, depth) else {
            return Measured::Invalid;
        };
        newest = (keys.flow_weight * flow + (1.0 - keys.flow_weight) * depth).clamp(-1.0, 1.0);
        sum += newest;
    }
    let mean = sum / recent.len() as f64;
    if newest == 0.0 {
        return Measured::Ready(0.0);
    }
    Measured::Ready(newest.signum() * mean.abs())
}

/// Freezes one reading as the `flow_persistence` piece.
pub fn flow_persistence_piece(
    reading: Frozen<Vec<FlowSample>>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.flow_persistence.scale(),
        reading.then(|samples| signed(samples, &settings.pieces.flow_persistence)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::Abstention;
    use crate::pieces::invariants::{holds, reason, strength};

    use crate::pieces::invariants::near;

    fn sample(buy_base: f64, sell_base: f64) -> FlowSample {
        FlowSample {
            buy_base,
            sell_base,
            bid_depth_base: 5.0,
            ask_depth_base: 5.0,
        }
    }

    fn mirrored(samples: &[FlowSample]) -> Vec<FlowSample> {
        samples
            .iter()
            .map(|s| sample(s.sell_base, s.buy_base))
            .collect()
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        let buying = vec![sample(3.0, 1.0); 4];
        holds(flow_persistence_piece, buying.clone(), mirrored(&buying));
    }

    #[test]
    fn the_mean_blend_of_the_window_is_the_strength() {
        // flow 0.5, balanced depth: s = 0.75 x 0.5 = 0.375 in every sample.
        near(
            strength(flow_persistence_piece, vec![sample(3.0, 1.0); 3]),
            0.375,
        );
        // Only the last eight samples count.
        let mut long = vec![sample(0.0, 9.0); 5];
        long.extend(vec![sample(3.0, 1.0); 8]);
        near(strength(flow_persistence_piece, long), 0.375);
    }

    #[test]
    fn the_newest_sample_gives_the_side_even_against_the_mean() {
        // s = 0.75, 0.75, -0.3: mean 0.4, newest negative.
        let turning = vec![sample(4.0, 0.0), sample(4.0, 0.0), sample(3.0, 7.0)];
        near(strength(flow_persistence_piece, turning), -0.4);
    }

    #[test]
    fn too_few_samples_warm_up_and_mixed_flow_is_no_signal() {
        let few = vec![sample(3.0, 1.0); 2];
        assert_eq!(
            reason(flow_persistence_piece, few),
            Some(Abstention::WarmingUp)
        );
        let mixed = vec![sample(4.0, 0.0), sample(0.0, 4.0), sample(11.0, 9.0)];
        assert_eq!(
            reason(flow_persistence_piece, mixed),
            Some(Abstention::NoSignal)
        );
        let broken = vec![sample(3.0, 1.0), sample(-3.0, 1.0), sample(3.0, 1.0)];
        assert_eq!(
            reason(flow_persistence_piece, broken),
            Some(Abstention::InputInvalid)
        );
    }
}

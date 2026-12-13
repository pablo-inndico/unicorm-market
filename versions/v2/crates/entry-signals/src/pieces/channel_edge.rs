//! The rebound from an edge of the local channel as a directional piece.
//!
//! Definition: at an edge band of an intact channel in a calm moment, a
//! vote toward the far edge (`ChannelReading::edge_vote`).
//! Formula: `v = +(1 - 1 / touches_low)` at the low edge,
//! `v = -(1 - 1 / touches_high)` at the high edge, `0` elsewhere, and `0`
//! for a squeezed, broken, absent or hot channel.
//! Unit: share in `[-1, 1]`.
//! Source: `entry-signals::channel`; range-bound reversion from
//! inventory-driven liquidity provision.
//! Hypothesis: an edge touched more often is more likely to hold once more.
//! It is a Thesis vote of the Structure family: fusion needs another
//! family on the same side, so flow pressing out of the channel blocks it.
//! Validation: OpenSpec `channel-aware-entry`, against the clock control.
use v2_operation_settings::OperationSnapshot;

use super::measure;
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::ChannelReading;
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "channel_edge",
    family: EvidenceFamily::Structure,
    role: HorizonRole::Thesis,
};

/// A channel reading with the mid it is voted at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelAt {
    pub reading: ChannelReading,
    pub mid: f64,
}

fn signed(at: ChannelAt) -> Measured<f64> {
    measure::finite(at.reading.edge_vote(at.mid))
}

/// Freezes one channel reading as the `channel_edge` piece.
pub fn channel_edge_piece(
    reading: Frozen<ChannelAt>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    DirectionPiece::new(
        IDENTITY,
        settings.pieces.channel_edge.scale(),
        reading.then(signed),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::pieces::invariants::{holds, near, reason, strength};
    use crate::{Abstention, Channel, ChannelState, Edges, Hot};

    fn intact(hot: Hot) -> ChannelReading {
        let edges = Edges {
            low: 50_000.0,
            high: 50_100.0,
        };
        let channel = Channel {
            edges,
            width_bps: 20.0,
            band_bps: 3.0,
            low_touches: 4,
            high_touches: 4,
            lean: None,
            slope: 0.0,
        };
        ChannelReading {
            state: ChannelState::Intact(channel),
            outer: edges,
            outer_lean: None,
            hot,
        }
    }

    fn at(mid: f64, hot: Hot) -> ChannelAt {
        ChannelAt {
            reading: intact(hot),
            mid,
        }
    }

    #[test]
    fn it_keeps_the_piece_invariants() {
        holds(
            channel_edge_piece,
            at(50_001.0, Hot::Calm),
            at(50_099.0, Hot::Calm),
        );
    }

    #[test]
    fn four_touches_vote_three_quarters_toward_the_far_edge() {
        near(strength(channel_edge_piece, at(50_001.0, Hot::Calm)), 0.75);
        near(strength(channel_edge_piece, at(50_099.0, Hot::Calm)), -0.75);
    }

    #[test]
    fn the_middle_of_the_channel_and_a_hot_moment_do_not_vote() {
        let middle = reason(channel_edge_piece, at(50_050.0, Hot::Calm));
        assert_eq!(middle, Some(Abstention::NoSignal));
        let hot = reason(channel_edge_piece, at(50_001.0, Hot::Burst));
        assert_eq!(hot, Some(Abstention::NoSignal));
    }
}

//! The live picture of one measurement: what the fusion, the state of
//! the move and the raw microstructure readings said at the instant, in
//! one place. MEASUREMENT ONLY: statistics of the present, no history.
use v2_entry_signals::units::{BasisPoints, Ratio};
use v2_entry_signals::{Agreement, Evidence, MoveLabel, MoveReading, MoveState};

use v2_operation_settings::OperationSnapshot;

use crate::{Call, DecisionInput, Measurement, NoCall};

/// Raw readings of the instant that are not votes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Picture {
    /// Spot minus perpetual: the divergence of the two markets.
    pub basis_bps: Option<BasisPoints>,
    /// `(buy - sell) / (buy + sell)` of the liquidated notional.
    pub liquidation_imbalance: Option<Ratio>,
    /// Traded volume of the thesis window over the level of the day.
    pub volume_ratio: Option<Ratio>,
}

impl Picture {
    pub(crate) fn of(input: &DecisionInput) -> Self {
        let finite = |value: &f64| value.is_finite();
        let imbalance = input.liquidated.ready().and_then(|forced| {
            let total = forced.buy_quote + forced.sell_quote;
            (total > 0.0).then(|| (forced.buy_quote - forced.sell_quote) / total)
        });
        Self {
            basis_bps: input.basis_bps.ready().copied().filter(finite),
            liquidation_imbalance: imbalance.filter(finite),
            volume_ratio: input.volume_ratio,
        }
    }
}

/// The readings the state of the move is told from: the thesis net and
/// the signed strength of each short piece that voted at `now_us`.
pub(crate) fn move_reading(
    evidence: &[Evidence],
    agreement: &Agreement,
    now_us: u64,
) -> MoveReading {
    let voted = |name: &str| {
        let read = evidence.iter().find(|read| read.piece() == name)?;
        read.vote_at(now_us)?;
        Some(read.signed_strength_at(now_us))
    };
    MoveReading {
        thesis: agreement.thesis_net(),
        trend: voted("trend"),
        shock: voted("shock"),
        withdrawal: voted("liquidity_persistence"),
        flow: voted("flow_persistence"),
        excitation: voted("hawkes"),
    }
}

/// The call after the state of the move: a named side is refused when
/// the move reverts and `move_state.veto` is on. The state never names a
/// side and never changes one.
pub(crate) fn vetoed(call: Call, state: &MoveState, settings: &OperationSnapshot) -> Call {
    let reverts = state.label() == MoveLabel::Reverts;
    let sided = matches!(call, Call::Side { .. });
    if settings.direction.move_state.veto && reverts && sided {
        Call::NoTrade(NoCall::MoveReverts)
    } else {
        call
    }
}

impl Measurement {
    /// How the slow votes were split, also when no side was named.
    #[must_use]
    pub const fn agreement(&self) -> Agreement {
        self.agreement
    }
    /// What the short readings are doing to the move of the thesis.
    #[must_use]
    pub const fn move_state(&self) -> MoveState {
        self.move_state
    }
    /// The raw readings of the instant.
    #[must_use]
    pub const fn picture(&self) -> Picture {
        self.picture
    }
}

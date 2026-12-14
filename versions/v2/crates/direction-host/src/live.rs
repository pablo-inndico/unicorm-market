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
    /// Log return of the midpoint over the last `ladder.risk_slow_us`,
    /// in basis points: positive approaches the ceiling, negative the
    /// floor.
    pub approach_bps: Option<BasisPoints>,
    /// That return minus the one of the window before: with the sign of
    /// `approach_bps` the approach accelerates, against it it slows.
    pub approach_change_bps: Option<BasisPoints>,
    /// Place of the price in the range of `location.window_us`, `0` low and
    /// `1` high (`direction-host::location`).
    pub range_position: Option<Ratio>,
    /// Signed run of that window in usual moves of its length.
    pub run_sigmas: Option<Ratio>,
    /// The usual move of that window, in bps.
    pub usual_move_bps: Option<BasisPoints>,
    /// The last risk window's return over its usual size
    /// (`direction-host::exhaustion`).
    pub stretch: Option<Ratio>,
    /// The scale of the context windows (`direction-host::context_scale`).
    pub context_scale: Option<Ratio>,
    /// The nearest significant floor and ceiling (`direction-host::level_map`).
    pub levels: crate::LevelMap,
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
            approach_bps: input.approach.map(|(last, _)| last),
            approach_change_bps: input.approach.map(|(last, before)| last - before),
            range_position: input.place.position,
            run_sigmas: input.place.run,
            usual_move_bps: input.place.usual_bps,
            stretch: input.stretch,
            context_scale: Some(input.context_scale).filter(finite),
            levels: crate::LevelMap::default(),
        }
    }

    /// The picture with the level map of `input` under `settings`.
    pub(crate) fn with_levels(
        mut self,
        input: &DecisionInput,
        settings: &OperationSnapshot,
    ) -> Self {
        if let Some(mid) = input.midpoint() {
            self.levels = crate::LevelMap::of(input.bands(), mid, &settings.direction.level_map);
        }
        self
    }
}

impl crate::RollingState {
    /// Log returns of the midpoint, in basis points, over the last
    /// `window_us` and over the window before it.
    pub(crate) fn approach(&self, now_us: u64, window_us: u64) -> Option<(f64, f64)> {
        let mids = self.grid.series(now_us, window_us.checked_mul(2)?, 2)?;
        let [first, middle, last] = [mids[0].book?.mid, mids[1].book?.mid, mids[2].book?.mid];
        let change = |from: f64, to: f64| (to / from).ln() * 10_000.0;
        let pair = (change(middle, last), change(first, middle));
        (pair.0.is_finite() && pair.1.is_finite()).then_some(pair)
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
        trend: voted("trend@thesis"),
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

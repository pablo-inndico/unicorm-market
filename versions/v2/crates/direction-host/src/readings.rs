//! The frozen readings of one decision.
//!
//! `Readings::freeze` copies out of the rolling state everything the
//! pieces need, once, at the decision instant. The copy owns its data,
//! has no setters and does not change when the state moves on, so a
//! decision is a function of this value and the settings alone. A window
//! the state does not cover yet is `WarmingUp`; nothing is guessed.
use v2_entry_signals::pieces::{
    AbsorptionWindow, AggressorWindows, DepthChange, FlowMove, FlowSample, Frozen, KalmanTrend,
    LiquidationOrder, Measured, MinuteDelta, OiMove, SensitivityWindow, ShockReading,
};
use v2_entry_signals::{DepletionReading, MarketContext, OfiReading, SweepReading};
use v2_operation_settings::OperationSnapshot;

use crate::state::RollingState;
use crate::windows;

/// What the window-parametrised pieces read on one rung of the ladder.
#[derive(Clone, Debug, PartialEq)]
pub struct RungReadings {
    pub(crate) trend: Frozen<MarketContext>,
    pub(crate) deltas: Frozen<Vec<MinuteDelta>>,
    pub(crate) closes: Frozen<Vec<f64>>,
    pub(crate) flow: Frozen<Vec<FlowSample>>,
    pub(crate) kalman: Frozen<KalmanTrend>,
    pub(crate) oi: Frozen<OiMove>,
}

/// Every reading of one decision instant.
#[derive(Clone, Debug, PartialEq)]
pub struct Readings {
    pub(crate) ofi: Frozen<OfiReading>,
    pub(crate) depletion: Frozen<DepletionReading>,
    pub(crate) sweep: Frozen<Option<SweepReading>>,
    pub(crate) depth_imbalance: Frozen<f64>,
    pub(crate) flow_move: Frozen<FlowMove>,
    pub(crate) absorption: Frozen<AbsorptionWindow>,
    pub(crate) sensitivity: Frozen<SensitivityWindow>,
    pub(crate) depth_step: Frozen<DepthChange>,
    pub(crate) depth_risk: Frozen<DepthChange>,
    pub(crate) shock: Frozen<ShockReading>,
    pub(crate) context: Frozen<MarketContext>,
    pub(crate) deltas: Frozen<Vec<MinuteDelta>>,
    pub(crate) closes: Frozen<Vec<f64>>,
    pub(crate) flow: Frozen<Vec<FlowSample>>,
    pub(crate) kalman: Frozen<KalmanTrend>,
    pub(crate) oi: Frozen<OiMove>,
    pub(crate) hawkes: Frozen<AggressorWindows>,
    pub(crate) liquidation: Frozen<LiquidationOrder>,
    /// Thesis, then the three context rungs, shortest first.
    pub(crate) rungs: [RungReadings; 4],
}

/// A reading whose window is not covered yet.
pub(crate) fn warming<T>(now_us: u64) -> Frozen<T> {
    Frozen::new(Measured::WarmingUp, now_us)
}

/// `value` when there is one, warming up otherwise.
pub(crate) fn ready<T>(value: Option<T>, now_us: u64) -> Frozen<T> {
    Frozen::new(value.map_or(Measured::WarmingUp, Measured::Ready), now_us)
}

impl Readings {
    /// Readings in which nothing is known yet.
    #[must_use]
    pub fn warming(now_us: u64) -> Self {
        let rung = || RungReadings {
            trend: warming(now_us),
            deltas: warming(now_us),
            closes: warming(now_us),
            flow: warming(now_us),
            kalman: warming(now_us),
            oi: warming(now_us),
        };
        Self {
            ofi: warming(now_us),
            depletion: warming(now_us),
            sweep: warming(now_us),
            depth_imbalance: warming(now_us),
            flow_move: warming(now_us),
            absorption: warming(now_us),
            sensitivity: warming(now_us),
            depth_step: warming(now_us),
            depth_risk: warming(now_us),
            shock: warming(now_us),
            context: warming(now_us),
            deltas: warming(now_us),
            closes: warming(now_us),
            flow: warming(now_us),
            kalman: warming(now_us),
            oi: warming(now_us),
            hawkes: warming(now_us),
            liquidation: warming(now_us),
            rungs: [rung(), rung(), rung(), rung()],
        }
    }

    /// Freezes `state` at `now_us`, exchange time, under `settings`. The
    /// state is not changed.
    #[must_use]
    pub fn freeze(state: &RollingState, now_us: u64, settings: &OperationSnapshot) -> Self {
        let ladder = &settings.direction.ladder;
        let grid = &state.grid;
        let over = |window_us| grid.span(now_us, window_us);
        let risk = over(ladder.risk_fast_us);
        let slow = over(ladder.timing_slow_us);
        let fast = over(ladder.timing_fast_us);
        let shock = grid
            .series(now_us, ladder.timing_slow_us.saturating_mul(2), 2)
            .and_then(|ends| windows::shock(&ends[0], &ends[1], &ends[2]));
        let live = state.grid.now(now_us);
        let depth_imbalance = live.book.and_then(|book| {
            let total = book.bid_depth_base + book.ask_depth_base;
            (total > 0.0).then(|| (book.bid_depth_base - book.ask_depth_base) / total)
        });
        Self {
            ofi: ready(state.last_ofi, now_us),
            depletion: ready(state.depletion.reading(), now_us),
            sweep: Frozen::new(
                Measured::Ready(state.sweeps.clone().reading(now_us)),
                now_us,
            ),
            depth_imbalance: ready(depth_imbalance, now_us),
            flow_move: ready(risk.and_then(|(a, b)| windows::flow_move(&a, &b)), now_us),
            sensitivity: ready(risk.and_then(|(a, b)| windows::sensitivity(&a, &b)), now_us),
            depth_risk: ready(
                risk.and_then(|(a, b)| windows::depth_change(&a, &b)),
                now_us,
            ),
            absorption: ready(slow.and_then(|(a, b)| windows::absorption(&a, &b)), now_us),
            depth_step: ready(
                fast.and_then(|(a, b)| windows::depth_change(&a, &b)),
                now_us,
            ),
            shock: ready(shock, now_us),
            ..Self::warming(now_us)
        }
    }
}

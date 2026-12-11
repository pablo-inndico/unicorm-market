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
use v2_entry_signals::{DepletionReading, MarketContext, OfiReading, SweepReading, trend};
use v2_operation_settings::OperationSnapshot;

use crate::grid::{Grid, Sample};
use crate::rungs::rungs;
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
        Self::blank(now_us, false)
    }

    /// Readings that say the same of every measurement: warming up, or
    /// invalid when `invalid`.
    fn blank(now_us: u64, invalid: bool) -> Self {
        fn of<T>(now_us: u64, invalid: bool) -> Frozen<T> {
            let measured = if invalid {
                Measured::Invalid
            } else {
                Measured::WarmingUp
            };
            Frozen::new(measured, now_us)
        }
        let rung = || RungReadings {
            trend: of(now_us, invalid),
            deltas: of(now_us, invalid),
            closes: of(now_us, invalid),
            flow: of(now_us, invalid),
            kalman: of(now_us, invalid),
            oi: of(now_us, invalid),
        };
        Self {
            ofi: of(now_us, invalid),
            depletion: of(now_us, invalid),
            sweep: of(now_us, invalid),
            depth_imbalance: of(now_us, invalid),
            flow_move: of(now_us, invalid),
            absorption: of(now_us, invalid),
            sensitivity: of(now_us, invalid),
            depth_step: of(now_us, invalid),
            depth_risk: of(now_us, invalid),
            shock: of(now_us, invalid),
            context: of(now_us, invalid),
            deltas: of(now_us, invalid),
            closes: of(now_us, invalid),
            flow: of(now_us, invalid),
            kalman: of(now_us, invalid),
            oi: of(now_us, invalid),
            hawkes: of(now_us, invalid),
            liquidation: of(now_us, invalid),
            rungs: [rung(), rung(), rung(), rung()],
        }
    }

    /// Freezes `state` at `now_us`, exchange time, under `settings`. The
    /// state is not changed. A state built under other settings sized its
    /// windows differently, so every reading of it is invalid.
    #[must_use]
    pub fn freeze(state: &RollingState, now_us: u64, settings: &OperationSnapshot) -> Self {
        if state.settings_fingerprint != settings.fingerprint() {
            return Self::blank(now_us, true);
        }
        let ladder = &settings.direction.ladder;
        let grid = &state.grid;
        let over = |window_us| grid.span(now_us, window_us);
        let risk = over(ladder.risk_fast_us);
        let slow = over(ladder.timing_slow_us);
        let fast = over(ladder.timing_fast_us);
        let shock = grid
            .series(now_us, ladder.timing_slow_us.saturating_mul(2), 2)
            .and_then(|ends| windows::shock(&ends[0], &ends[1], &ends[2]));
        let (cvd, persistence) = (&settings.pieces.cvd, &settings.pieces.flow_persistence);
        let minutes = u64::try_from(cvd.minutes).unwrap_or(u64::MAX);
        let steps = u64::try_from(persistence.window).unwrap_or(u64::MAX);
        let minute_closes: Vec<f64> = state.bars.completed().map(|bar| bar.close).collect();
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
            context: ready(
                live.book
                    .map(|book| state.bars.context(now_us, book.mid, &settings.context)),
                now_us,
            ),
            deltas: ready(
                pairs(
                    grid,
                    now_us,
                    minutes.saturating_mul(MINUTE_US),
                    cvd.minutes,
                    |a, b| Some(windows::delta(a, b)),
                ),
                now_us,
            ),
            closes: ready(
                Some(minute_closes).filter(|closes| !closes.is_empty()),
                now_us,
            ),
            flow: ready(
                pairs(
                    grid,
                    now_us,
                    steps.saturating_mul(grid.step_us()),
                    persistence.window,
                    windows::flow_sample,
                ),
                now_us,
            ),
            oi: state.events.oi_move().map_or_else(
                || warming(now_us),
                |(observed, at_us)| Frozen::new(Measured::Ready(observed), at_us),
            ),
            hawkes: ready(
                state.events.aggressors(now_us, ladder.context_short_us),
                now_us,
            ),
            liquidation: state.events.liquidation.map_or_else(
                || warming(now_us),
                |(order, at_us)| Frozen::new(Measured::Ready(order), at_us),
            ),
            kalman: ready(state.filters.timing(), now_us),
            rungs: {
                let mut index = 0;
                rungs(&settings.direction.ladder).map(|rung| {
                    let kalman = ready(state.filters.rung(index), now_us);
                    index += 1;
                    RungReadings {
                        kalman,
                        ..RungReadings::freeze(state, now_us, rung.window_us, settings)
                    }
                })
            },
            ..Self::warming(now_us)
        }
    }
}

impl RungReadings {
    /// The readings of the rung whose window is `window_us`.
    fn freeze(
        state: &RollingState,
        now_us: u64,
        window_us: u64,
        settings: &OperationSnapshot,
    ) -> Self {
        let (grid, keys) = (&state.grid, &settings.pieces);
        let coverage = settings.direction.host.min_coverage;
        let bars = state
            .bars
            .window(now_us, window_us / MINUTE_US + 1, coverage);
        let closes: Option<Vec<f64>> = bars.map(|bars| bars.iter().map(|bar| bar.close).collect());
        let trend = closes.map(|closes| MarketContext {
            trend_1h: trend(&closes),
            ..MarketContext::default()
        });
        let mids = grid
            .series(now_us, window_us, keys.hurst.bars.saturating_sub(1))
            .and_then(|series| series.iter().map(|sample| Some(sample.book?.mid)).collect());
        Self {
            trend: ready(trend, now_us),
            deltas: ready(
                pairs(grid, now_us, window_us, keys.cvd.minutes, |a, b| {
                    Some(windows::delta(a, b))
                }),
                now_us,
            ),
            closes: ready(mids, now_us),
            flow: ready(
                pairs(
                    grid,
                    now_us,
                    window_us,
                    keys.flow_persistence.window,
                    windows::flow_sample,
                ),
                now_us,
            ),
            kalman: warming(now_us),
            oi: ready(
                grid.span(now_us, window_us)
                    .and_then(|(a, b)| windows::oi_move(&a, &b)),
                now_us,
            ),
        }
    }
}

/// One minute of the exchange clock, in microseconds.
const MINUTE_US: u64 = 60_000_000;

/// The window of `window_us` ending at `now_us` cut in `parts` equal
/// parts, each read by `read` from the samples at its two ends; `None`
/// while the window is not covered or a part cannot be read.
pub(crate) fn pairs<T>(
    grid: &Grid,
    now_us: u64,
    window_us: u64,
    parts: usize,
    read: impl Fn(&Sample, &Sample) -> Option<T>,
) -> Option<Vec<T>> {
    let series = grid.series(now_us, window_us, parts)?;
    series
        .windows(2)
        .map(|ends| read(&ends[0], &ends[1]))
        .collect()
}

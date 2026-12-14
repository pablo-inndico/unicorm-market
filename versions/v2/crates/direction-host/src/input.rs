//! The frozen input of one decision: everything the pieces, the zone map
//! and the fusion read, taken once from the accepted snapshots and never
//! changed afterwards. It has no setters and exposes no mutable reference.
use v2_entry_signals::pieces::{BookFlow, Frozen, LiquidatedNotional};
use v2_entry_signals::{DecisionInstant, PriceBand};
use v2_operation_settings::OperationSnapshot;
use v2_runtime_core::{BookValidity, EvidenceSnapshot, MarketStateSnapshot, book_validity_at};

use crate::edge;
use crate::persistence::spread_over;
use crate::readings::Readings;
use crate::state::RollingState;

/// One decision instant on the exchange clock with its readings.
#[derive(Clone, Debug, PartialEq)]
pub struct DecisionInput {
    instant: DecisionInstant,
    book: BookValidity,
    midpoint: Option<f64>,
    bands: Vec<PriceBand>,
    pub(crate) trade_imbalance: Frozen<f64>,
    pub(crate) book_flow: Frozen<BookFlow>,
    pub(crate) liquidated: Frozen<LiquidatedNotional>,
    pub(crate) basis_bps: Frozen<f64>,
    /// The basis minus its running level (`direction-host::basis`).
    pub(crate) basis_shift: Frozen<f64>,
    /// The last risk window's return over its usual size
    /// (`direction-host::exhaustion`).
    pub(crate) stretch: Option<f64>,
    /// Place of the price in the recent range and the run of the window
    /// (`direction-host::location`).
    pub(crate) place: crate::location::Place,
    /// Sides a fresh rejection stands against, `(long, short)`
    /// (`direction-host::rejection`).
    pub(crate) rejected: (bool, bool),
    readings: Readings,
    /// Traded volume of the thesis window over the level of the day.
    pub(crate) volume_ratio: Option<f64>,
    /// Return of the midpoint over the last risk window and over the one
    /// before, in basis points.
    pub(crate) approach: Option<(f64, f64)>,
    /// History the rolling state had observed at the decision.
    pub(crate) observed_us: u64,
    /// The scale of the context windows at the decision
    /// (`direction-host::context_scale`); `1` when off.
    pub(crate) context_scale: f64,
    /// Each slow window with whether its move is spread over it.
    spread: Vec<(u64, bool)>,
    /// The sides the slow pieces voted for at the previous instant.
    pub(crate) held: crate::HeldVotes,
    /// The pressure on the band the price is visiting.
    pub(crate) pressure: Option<crate::plain::PressureRow>,
}

impl DecisionInput {
    /// Freezes the accepted `market` and `evidence` snapshots under
    /// `settings`. `received_at_us` is the local receive time of the event
    /// that prompted the decision; it is used only to tell a stale book.
    #[must_use]
    pub fn freeze(
        market: &MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
        received_at_us: u64,
        settings: &OperationSnapshot,
    ) -> Self {
        let keys = &settings.direction.host;
        let stale_after_us = settings.intake.book_stale_after_us;
        let book = book_validity_at(market, received_at_us, stale_after_us);
        let midpoint = (book == BookValidity::Valid)
            .then(|| edge::midpoint(market))
            .flatten();
        let bands = midpoint.map_or_else(Vec::new, |mid| {
            edge::price_bands(market, mid, keys.band_width_bps)
        });
        let read = [
            market.last_exchange_time_us,
            evidence.executed_flow.event_time_us,
            evidence.liquidity.event_time_us,
            evidence.forced_flow.event_time_us,
            evidence.spot_perpetual.event_time_us,
        ];
        let exchange_time_us = read.into_iter().fold(0, u64::max);
        Self {
            instant: DecisionInstant::new(exchange_time_us, settings.fingerprint()),
            book,
            midpoint,
            bands,
            trade_imbalance: edge::trade_imbalance(evidence),
            book_flow: edge::book_flow(evidence),
            liquidated: edge::liquidated_notional(evidence),
            basis_bps: edge::spot_perp_basis_bps(evidence),
            basis_shift: Frozen::new(v2_entry_signals::pieces::Measured::WarmingUp, 0),
            stretch: None,
            place: crate::location::Place::default(),
            rejected: (false, false),
            readings: Readings::warming(exchange_time_us),
            volume_ratio: None,
            approach: None,
            observed_us: 0,
            context_scale: 1.0,
            spread: Vec::new(),
            held: crate::HeldVotes::default(),
            pressure: None,
        }
    }

    /// As `freeze`, with the readings of the rolling `state` frozen at the
    /// same instant and the price bands of its memory.
    #[must_use]
    pub fn freeze_rolling(
        market: &MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
        state: &RollingState,
        received_at_us: u64,
        settings: &OperationSnapshot,
    ) -> Self {
        let frozen = Self::freeze(market, evidence, received_at_us, settings);
        frozen.with_rolling(market, state, settings)
    }

    /// Freeze at the admitted event time. Future evidence cannot enter an earlier decision.
    #[must_use]
    pub fn freeze_at_event(
        market: &MarketStateSnapshot,
        evidence: &EvidenceSnapshot,
        state: &RollingState,
        exchange: u64,
        received: u64,
        settings: &OperationSnapshot,
    ) -> Option<Self> {
        let mut frozen = Self::freeze(market, evidence, received, settings);
        if frozen.instant.exchange_time_us() > exchange {
            return None;
        }
        frozen.instant = DecisionInstant::new(exchange, settings.fingerprint());
        Some(frozen.with_rolling(market, state, settings))
    }

    fn with_rolling(
        self,
        market: &MarketStateSnapshot,
        state: &RollingState,
        settings: &OperationSnapshot,
    ) -> Self {
        let frozen = self;
        let now_us = frozen.instant.exchange_time_us();
        let context_scale = crate::context_scale(state, now_us, settings);
        let scaled = settings.with_context_scale(context_scale);
        Self {
            readings: Readings::freeze(state, now_us, &scaled),
            context_scale,
            observed_us: state.age_us(now_us),
            held: state.held().clone(),
            pressure: state.bands.pressure(now_us),
            basis_shift: state.basis.shift(
                frozen.basis_bps,
                now_us,
                settings.direction.basis.baseline_us,
            ),
            approach: state.approach(now_us, settings.direction.ladder.risk_slow_us),
            stretch: state.stretch(now_us, settings),
            place: state.place(now_us, settings),
            rejected: state.rejected(frozen.midpoint, now_us, settings),
            volume_ratio: state.volume_ratio(now_us, settings.direction.ladder.thesis_us),
            spread: crate::pieces::slow_windows(&scaled, state.age_us(now_us))
                .into_iter()
                .map(|window_us| {
                    let ladder = &settings.direction.ladder;
                    let spread = spread_over(state.grid(), now_us, window_us, ladder);
                    (window_us, spread)
                })
                .collect(),
            bands: frozen
                .midpoint
                .map_or_else(Vec::new, |_| state.bands.bands(market)),
            ..frozen
        }
    }

    /// Whether the move over the slow window of `window_us` is spread
    /// over it; `false` for a window nobody confirmed.
    pub(crate) fn spread(&self, window_us: u64) -> bool {
        let found = self.spread.iter().find(|(window, _)| *window == window_us);
        found.is_some_and(|(_, spread)| *spread)
    }

    /// The readings of the rolling state at the decision instant.
    #[must_use]
    pub const fn readings(&self) -> &Readings {
        &self.readings
    }

    /// The decision instant: exchange event time and settings fingerprint.
    #[must_use]
    pub const fn instant(&self) -> DecisionInstant {
        self.instant
    }

    /// The scale of the context windows at the decision; `1` when off.
    #[must_use]
    pub const fn context_scale(&self) -> f64 {
        self.context_scale
    }

    /// Validity of the book as of the receive time of the decision.
    #[must_use]
    pub const fn book(&self) -> BookValidity {
        self.book
    }

    /// Midpoint of the book, quote per base.
    #[must_use]
    pub const fn midpoint(&self) -> Option<f64> {
        self.midpoint
    }

    /// Displayed depth as price bands.
    #[must_use]
    pub fn bands(&self) -> &[PriceBand] {
        &self.bands
    }
}

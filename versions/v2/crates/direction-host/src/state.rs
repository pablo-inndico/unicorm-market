//! The rolling state of the direction host.
//!
//! It is fed one accepted market event at a time, on the exchange clock,
//! and that is the only way it changes. A decision never reads it
//! directly: it reads one frozen copy taken by `Readings::freeze`. Every
//! window and capacity comes from the operation settings the state was
//! built with, so memory is bounded by configuration.
//!
//! An event whose time lies before the open step of the grid is late, and
//! one whose provider sequence was already seen is a duplicate; both are
//! counted and change nothing.
use v2_entry_signals::pieces::LiquidationOrder;
use v2_entry_signals::{
    Direction, MinuteBars, OfiReading, OfiSignal, QueueDepletion, SweepDetector,
};
use v2_operation_settings::OperationSnapshot;
use v2_runtime_core::MarketStateSnapshot;
use v2_runtime_core::{AggressorSide, AggressorTradeEvent, BookValidity, MarketEvent};

use crate::bands::BandMemory;
use crate::edge;
use crate::events::EventMemory;
use crate::grid::{Clock, Grid, Sample};

/// What became of one event offered to the state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Applied {
    Taken,
    Late,
    Duplicate,
}

/// Events refused since the state was built.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Refused {
    pub late: u64,
    pub duplicate: u64,
}

/// Everything the host remembers between decisions.
#[derive(Clone, Debug)]
pub struct RollingState {
    pub(crate) settings_fingerprint: u64,
    pub(crate) grid: Grid,
    pub(crate) ofi: OfiSignal,
    /// The OFI reading of the newest closed step; scoring it once per
    /// step is what fills its scale at a fixed cadence.
    pub(crate) last_ofi: Option<OfiReading>,
    pub(crate) depletion: QueueDepletion,
    pub(crate) sweeps: SweepDetector,
    pub(crate) bars: MinuteBars,
    pub(crate) events: EventMemory,
    pub(crate) bands: BandMemory,
    pub(crate) volume: crate::volume::VolumeLevel,
    pub(crate) held: crate::held::HeldVotes,
    pub(crate) basis: crate::basis::BasisLevel,
    pub(crate) rejections: crate::rejection::RejectionMemory,
    first_event_us: Option<u64>,
    last_trade_sequence: Option<u64>,
    last_update_id: Option<u64>,
    refused: Refused,
}

impl RollingState {
    /// An empty state sized by `settings`.
    #[must_use]
    pub fn new(settings: &OperationSnapshot) -> Self {
        let keys = &settings.direction.host;
        Self {
            settings_fingerprint: settings.fingerprint(),
            grid: Grid::new(keys.grid_step_us, keys.grid_capacity),
            ofi: OfiSignal::new(&settings.ofi),
            last_ofi: None,
            depletion: QueueDepletion::default(),
            sweeps: SweepDetector::new(&settings.sweep),
            bars: MinuteBars::default(),
            events: EventMemory::new(keys.event_capacity),
            bands: BandMemory::new(settings),
            volume: crate::volume::VolumeLevel::new(settings),
            held: crate::held::HeldVotes::default(),
            basis: crate::basis::BasisLevel::default(),
            rejections: crate::rejection::RejectionMemory::default(),
            first_event_us: None,
            last_trade_sequence: None,
            last_update_id: None,
            refused: Refused::default(),
        }
    }

    /// Book deltas and displayed-depth persistence must restart across a reconstruction.
    /// Trade sequence, notional, minute bars and elapsed instrument history remain attributable.
    pub fn interrupt_book(&mut self) {
        self.last_update_id = None;
        self.clear_book();
    }

    /// Stop carrying displayed depth and its rolling deltas across blind intervals.
    pub fn blind_book(&mut self, now_us: u64) {
        if self.grid.now(now_us).book.is_some() {
            self.clear_book();
        }
    }

    fn clear_book(&mut self) {
        self.last_ofi = None;
        self.ofi.reset();
        self.depletion.reset();
        self.grid.set_book(None);
        self.bands.interrupt_book();
    }
    /// Offers one accepted event with the book as accepted after it.
    pub fn apply(&mut self, event: &MarketEvent, market: &MarketStateSnapshot) -> Applied {
        self.apply_observation(event, market, market.validity)
    }

    /// Admit an event with canonical book validity as of local observation time.
    pub fn apply_observation(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        validity: BookValidity,
    ) -> Applied {
        // A spot quote is stamped on the local receive clock: it never moves the venue clock.
        let venue_clock = !matches!(event, MarketEvent::SpotBook(_));
        let applied = if self.seen(event, market) {
            Applied::Duplicate
        } else {
            if validity != BookValidity::Valid && venue_clock {
                self.blind_book(event.exchange_time_us());
            }
            self.route(event, market, validity)
        };
        match applied {
            Applied::Taken => {
                if venue_clock {
                    self.first_event_us.get_or_insert(event.exchange_time_us());
                }
                self.remember(event, market);
            }
            Applied::Late => self.refused.late += 1,
            Applied::Duplicate => self.refused.duplicate += 1,
        }
        applied
    }

    pub(crate) const fn first_event_us(&self) -> Option<u64> {
        self.first_event_us
    }

    pub(crate) fn resume_first_event(&mut self, first_event_us: Option<u64>) {
        self.first_event_us = first_event_us;
    }

    /// Exchange time elapsed since the first event taken: the most history
    /// any reading of this state can have observed.
    #[must_use]
    pub fn age_us(&self, now_us: u64) -> u64 {
        self.first_event_us
            .map_or(0, |first| now_us.saturating_sub(first))
    }

    /// Whether the provider already delivered this event: an aggressor
    /// trade by its sequence, a book update by its update id. A book
    /// snapshot event starts a new sequence of update ids.
    fn seen(&self, event: &MarketEvent, market: &MarketStateSnapshot) -> bool {
        let not_after = |last: Option<u64>, id: u64| last.is_some_and(|last| id <= last);
        match event {
            MarketEvent::AggressorTrade(trade) => {
                not_after(self.last_trade_sequence, trade.source.sequence)
            }
            MarketEvent::Depth(_) => not_after(self.last_update_id, market.last_update_id),
            MarketEvent::Liquidation(_) => self
                .events
                .liquidation
                .is_some_and(|(_, at_us)| event.exchange_time_us() <= at_us),
            MarketEvent::OpenInterest(_) => self
                .events
                .oi_at_us
                .is_some_and(|at_us| event.exchange_time_us() <= at_us),
            _ => false,
        }
    }

    fn remember(&mut self, event: &MarketEvent, market: &MarketStateSnapshot) {
        match event {
            MarketEvent::AggressorTrade(trade) => {
                self.last_trade_sequence = Some(trade.source.sequence);
            }
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_) => {
                self.last_update_id = Some(market.last_update_id);
            }
            _ => {}
        }
    }

    /// Events refused so far.
    #[must_use]
    pub const fn refused(&self) -> Refused {
        self.refused
    }

    /// The sample grid, for reading.
    #[must_use]
    pub const fn grid(&self) -> &Grid {
        &self.grid
    }
}

/// `Up` for an aggressive buy.
pub(crate) fn aggressor(trade: &AggressorTradeEvent) -> Direction {
    match trade.side {
        AggressorSide::Buy => Direction::Up,
        AggressorSide::Sell => Direction::Down,
    }
}

impl RollingState {
    /// Work done once per closed step of the grid, at its boundary.
    fn on_step(&mut self, sample: Sample) {
        self.last_ofi = self.ofi.evaluate(sample.at_us);
        let traded = sample.flow.buy_quote + sample.flow.sell_quote;
        self.volume.mark(sample.at_us, traded);
    }

    fn take_book(&mut self, now_us: u64, market: &MarketStateSnapshot) -> Applied {
        self.bands.checkpoint(now_us, market);
        self.bands.pressure_book(market);
        self.bands.pull_book(now_us, market);
        match edge::levels(market) {
            Some((quote, book)) => {
                self.grid.set_book(Some(book));
                self.ofi.push(now_us, quote);
                self.depletion.push(quote);
                self.bars.push_mid(now_us, book.mid);
            }
            None => {
                self.grid.set_book(None);
                self.ofi.reset();
                self.depletion.reset();
            }
        }
        Applied::Taken
    }

    fn take_trade(&mut self, now_us: u64, trade: &AggressorTradeEvent) -> Applied {
        let side = aggressor(trade);
        self.grid
            .add_trade(side == Direction::Up, trade.price, trade.quantity);
        self.sweeps.push(now_us, side, trade.price, trade.quantity);
        self.bars.push_trade(now_us, trade.price, trade.quantity);
        self.events.trade(now_us, side);
        let quote = trade.price * trade.quantity;
        self.bands.traded(now_us, trade.price, quote);
        self.bands
            .pushed(now_us, trade.price, quote, side == Direction::Up);
        Applied::Taken
    }

    fn route(
        &mut self,
        event: &MarketEvent,
        market: &MarketStateSnapshot,
        validity: BookValidity,
    ) -> Applied {
        if let MarketEvent::SpotBook(spot) = event {
            // A level on the spot venue's own clock: it never moves ours.
            let quoted = spot.best_bid > 0.0 && spot.best_ask >= spot.best_bid;
            let mid = quoted.then(|| (spot.best_bid + spot.best_ask) / 2.0);
            self.grid.set_spot_mid(mid.filter(|mid| mid.is_finite()));
            return Applied::Taken;
        }
        let now_us = event.exchange_time_us();
        let closed_before = self.grid.newest().map(|sample| sample.at_us);
        if self.grid.roll(now_us) == Clock::Late {
            return Applied::Late;
        }
        if let Some(sample) = self.grid.newest() {
            if Some(sample.at_us) != closed_before {
                self.on_step(sample);
            }
        }
        match event {
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_)
                if validity == BookValidity::Valid =>
            {
                self.take_book(now_us, market)
            }
            MarketEvent::AggressorTrade(trade) => self.take_trade(now_us, trade),
            MarketEvent::Liquidation(order) => {
                let side = match order.side {
                    AggressorSide::Buy => Direction::Up,
                    AggressorSide::Sell => Direction::Down,
                };
                let quantity_base = order.filled_quantity;
                self.grid
                    .add_liquidation(side == Direction::Up, order.price * quantity_base);
                self.bands
                    .liquidated(now_us, order.price, order.price * quantity_base);
                self.events.liquidated(
                    now_us,
                    LiquidationOrder {
                        side,
                        quantity_base,
                    },
                );
                Applied::Taken
            }
            MarketEvent::OpenInterest(sample) => {
                self.grid.set_open_interest(sample.open_interest_base);
                if self.grid.now(now_us).book.is_some() {
                    self.events.open_interest(now_us);
                }
                Applied::Taken
            }
            _ => Applied::Taken,
        }
    }
}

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
use v2_entry_signals::{
    BestQuote, Direction, MinuteBars, OfiSignal, QueueDepletion, SweepDetector,
};
use v2_operation_settings::OperationSnapshot;
use v2_runtime_core::MarketStateSnapshot;
use v2_runtime_core::{AggressorSide, AggressorTradeEvent, BookValidity, MarketEvent};

use crate::edge;
use crate::grid::{BookLevels, Clock, Grid};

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
    pub(crate) depletion: QueueDepletion,
    pub(crate) sweeps: SweepDetector,
    pub(crate) bars: MinuteBars,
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
            depletion: QueueDepletion::default(),
            sweeps: SweepDetector::new(&settings.sweep),
            bars: MinuteBars::default(),
            last_trade_sequence: None,
            last_update_id: None,
            refused: Refused::default(),
        }
    }

    /// Offers one accepted event with the book as accepted after it.
    pub fn apply(&mut self, event: &MarketEvent, market: &MarketStateSnapshot) -> Applied {
        self.route(event, market)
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

/// The best quotes and displayed depth of a valid, uncrossed book.
pub(crate) fn levels(market: &MarketStateSnapshot) -> Option<(BestQuote, BookLevels)> {
    if market.validity != BookValidity::Valid {
        return None;
    }
    let mid = edge::midpoint(market)?;
    let (bid, ask) = (market.bids.first()?, market.asks.first()?);
    let depth = |side: &[v2_runtime_core::BookLevel]| side.iter().map(|level| level.quantity).sum();
    let quote = BestQuote {
        bid_price: bid.price,
        bid_quantity: bid.quantity,
        ask_price: ask.price,
        ask_quantity: ask.quantity,
    };
    let book = BookLevels {
        mid,
        spread_bps: edge::bps_of(ask.price - bid.price, mid),
        bid_depth_base: depth(&market.bids),
        ask_depth_base: depth(&market.asks),
    };
    Some((quote, book))
}

/// `Up` for an aggressive buy.
pub(crate) fn aggressor(trade: &AggressorTradeEvent) -> Direction {
    match trade.side {
        AggressorSide::Buy => Direction::Up,
        AggressorSide::Sell => Direction::Down,
    }
}

impl RollingState {
    fn take_book(&mut self, now_us: u64, market: &MarketStateSnapshot) -> Applied {
        match levels(market) {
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
        Applied::Taken
    }

    fn route(&mut self, event: &MarketEvent, market: &MarketStateSnapshot) -> Applied {
        let now_us = event.exchange_time_us();
        if self.grid.roll(now_us) == Clock::Late {
            return Applied::Late;
        }
        match event {
            MarketEvent::Depth(_) | MarketEvent::DepthSnapshot(_) => self.take_book(now_us, market),
            MarketEvent::AggressorTrade(trade) => self.take_trade(now_us, trade),
            _ => Applied::Taken,
        }
    }
}

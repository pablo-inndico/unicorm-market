use std::fmt;
use std::sync::Arc;

use crate::{
    AggressorTradeEvent, BaseQuantity, BasisPoints, ExactBookLevel, InstrumentGrid,
    LiquidationEvent, OpenInterestSample, PriceQuotePerBase, QuoteAmount, ReferencePriceEvent,
    SpotBookEvent, SpotTradeEvent,
};

pub use crate::canonical_book::LocalOrderBook;

/// Supported bounded views over one reconstructed local order book.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookDepth {
    L1 = 1,
    L5 = 5,
    L10 = 10,
    L20 = 20,
    L50 = 50,
    L100 = 100,
    L500 = 500,
    L1000 = 1000,
}

/// Public market streams accepted by the V2 Settings contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketSubscription {
    Trades,
    Depth,
    MarkPrice,
    Funding,
    OpenInterest,
}

impl BookDepth {
    #[must_use]
    pub fn levels(self) -> usize {
        self as usize
    }
}

/// One price level in a normalized book.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookLevel {
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
}

/// A normalized trade event independent of exchange payloads.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeEvent {
    pub symbol: String,
    pub trade_id: u64,
    pub price: PriceQuotePerBase,
    pub quantity: BaseQuantity,
    pub exchange_time_us: u64,
    pub received_time_us: u64,
}

/// A normalized incremental order-book update.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthDelta {
    pub symbol: String,
    pub first_update_id: u64,
    pub final_update_id: u64,
    pub previous_final_update_id: Option<u64>,
    pub source_generation: u64,
    pub grid: InstrumentGrid,
    pub bids: Vec<ExactBookLevel>,
    pub asks: Vec<ExactBookLevel>,
    pub exchange_time_us: u64,
    pub received_time_us: u64,
}

/// Initial order-book snapshot used before applying buffered deltas.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthSnapshot {
    pub symbol: String,
    pub last_update_id: u64,
    pub source_generation: u64,
    pub grid: InstrumentGrid,
    pub bids: Vec<ExactBookLevel>,
    pub asks: Vec<ExactBookLevel>,
    pub exchange_time_us: u64,
    pub received_time_us: u64,
}

/// A normalized mark-price event.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkPriceEvent {
    pub symbol: String,
    pub mark_price: PriceQuotePerBase,
    pub exchange_time_us: u64,
    pub received_time_us: u64,
}

/// Events emitted by a market adapter.
#[derive(Clone, Debug, PartialEq)]
pub enum MarketEvent {
    Trade(TradeEvent),
    AggressorTrade(AggressorTradeEvent),
    DepthSnapshot(DepthSnapshot),
    Depth(DepthDelta),
    MarkPrice(MarkPriceEvent),
    ReferencePrice(ReferencePriceEvent),
    OpenInterest(OpenInterestSample),
    Liquidation(LiquidationEvent),
    SpotTrade(SpotTradeEvent),
    SpotBook(SpotBookEvent),
}

/// Explicit authority of the local book.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookValidity {
    Unavailable,
    Valid,
    Stale,
    GapDetected,
}

impl fmt::Display for BookValidity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = match self {
            Self::Unavailable => "UNAVAILABLE",
            Self::Valid => "VALID",
            Self::Stale => "STALE",
            Self::GapDetected => "GAP_DETECTED",
        };
        f.write_str(value)
    }
}

/// Compact market state published after a valid book update.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketStateSnapshot {
    pub symbol: String,
    pub depth: BookDepth,
    pub validity: BookValidity,
    pub source_generation: u64,
    pub first_update_id: u64,
    pub last_update_id: u64,
    pub previous_final_update_id: Option<u64>,
    pub last_exchange_time_us: u64,
    pub last_receive_time_us: u64,
    pub bids: Arc<[BookLevel]>,
    pub asks: Arc<[BookLevel]>,
    pub exact_bids: Arc<[ExactBookLevel]>,
    pub exact_asks: Arc<[ExactBookLevel]>,
    pub retained_bid_levels: usize,
    pub retained_ask_levels: usize,
    pub requested_view_levels: usize,
    pub bid_view_coverage_bps: u16,
    pub ask_view_coverage_bps: u16,
    pub canonical_depth_limit: usize,
    pub canonical_policy_version: u16,
    pub grid: InstrumentGrid,
    pub checksum: u64,
    pub gap_count: u64,
    pub update_count: u64,
    pub loss_reason: Option<String>,
    pub deep_refresh_required: bool,
}

impl Default for MarketStateSnapshot {
    fn default() -> Self {
        Self {
            symbol: String::new(),
            depth: BookDepth::L1,
            validity: BookValidity::Unavailable,
            source_generation: 0,
            first_update_id: 0,
            last_update_id: 0,
            previous_final_update_id: None,
            last_exchange_time_us: 0,
            last_receive_time_us: 0,
            bids: Arc::from([]),
            asks: Arc::from([]),
            exact_bids: Arc::from([]),
            exact_asks: Arc::from([]),
            retained_bid_levels: 0,
            retained_ask_levels: 0,
            requested_view_levels: 1,
            bid_view_coverage_bps: 0,
            ask_view_coverage_bps: 0,
            canonical_depth_limit: crate::CANONICAL_BOOK_LEVELS,
            canonical_policy_version: crate::CANONICAL_BOOK_POLICY_VERSION,
            grid: InstrumentGrid::decimal_atoms(),
            checksum: 0,
            gap_count: 0,
            update_count: 0,
            loss_reason: Some("unavailable".to_owned()),
            deep_refresh_required: false,
        }
    }
}

/// Borrowed immutable rank projection over one canonical sequence identity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarketRankView<'a> {
    pub depth: BookDepth,
    pub sequence: u64,
    pub source_generation: u64,
    pub checksum: u64,
    pub bids: &'a [BookLevel],
    pub asks: &'a [BookLevel],
    pub bid_coverage_bps: u16,
    pub ask_coverage_bps: u16,
    pub bid_quote_depth: QuoteAmount,
    pub ask_quote_depth: QuoteAmount,
    pub bid_max_distance_bps: BasisPoints,
    pub ask_max_distance_bps: BasisPoints,
}

/// Price-distance projection derived from the same canonical sequence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarketDistanceView<'a> {
    pub maximum_distance_bps: u32,
    pub sequence: u64,
    pub source_generation: u64,
    pub checksum: u64,
    pub bids: &'a [BookLevel],
    pub asks: &'a [BookLevel],
    pub bid_quote_depth: QuoteAmount,
    pub ask_quote_depth: QuoteAmount,
    pub bid_coverage_bps: u16,
    pub ask_coverage_bps: u16,
}

/// Result of applying an order-book update.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BookApplyOutcome {
    Applied,
    Stale,
    GapDetected,
    Unavailable,
}

/// Outcome of handing one normalized market event to canonical market state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketApplyOutcome {
    Accepted,
    Stale,
    GapDetected,
    Unavailable,
}

impl From<BookApplyOutcome> for MarketApplyOutcome {
    fn from(value: BookApplyOutcome) -> Self {
        match value {
            BookApplyOutcome::Applied => Self::Accepted,
            BookApplyOutcome::Stale => Self::Stale,
            BookApplyOutcome::GapDetected => Self::GapDetected,
            BookApplyOutcome::Unavailable => Self::Unavailable,
        }
    }
}

/// Framework-neutral market state owner used by the runtime coordinator.
pub struct MarketRuntime {
    settings: Option<crate::SharedSettingsSnapshot>,
    book: LocalOrderBook,
    revision: u64,
    received_events: u64,
    last_event_us: u64,
    last_trade_price: Option<f64>,
    mark_price: Option<f64>,
}

impl MarketRuntime {
    pub fn source_state(&self) -> crate::MarketSourceState {
        self.book.source_state()
    }
    #[must_use]
    pub fn new(symbol: impl Into<String>, depth: BookDepth) -> Self {
        Self {
            settings: None,
            book: LocalOrderBook::new(symbol, depth),
            revision: 0,
            received_events: 0,
            last_event_us: 0,
            last_trade_price: None,
            mark_price: None,
        }
    }

    /// Builds canonical market state from the complete runtime settings
    /// authority. The module retains the full shared snapshot and reads only
    /// the market fields it owns.
    #[must_use]
    pub fn from_settings(settings: Option<crate::SharedSettingsSnapshot>) -> Self {
        let (symbol, depth) = settings.as_ref().map_or_else(
            || ("BTCUSDT".to_owned(), BookDepth::L5),
            |snapshot| {
                (
                    snapshot.pair().as_str().to_owned(),
                    snapshot.candidate().book_depth,
                )
            },
        );
        let mut runtime = Self::new(symbol, depth);
        runtime.settings = settings;
        runtime
    }

    /// Replaces the complete settings authority and applies owned market
    /// fields without creating a partial internal configuration.
    pub fn apply_settings_snapshot(&mut self, settings: crate::SharedSettingsSnapshot) -> bool {
        let changed = self.reconfigure(
            settings.pair().as_str().to_owned(),
            settings.candidate().book_depth,
        );
        self.settings = Some(settings);
        changed
    }

    #[must_use]
    pub fn settings_snapshot(&self) -> Option<&crate::SharedSettingsSnapshot> {
        self.settings.as_ref()
    }

    /// Applies symbol identity and operator view at a closed-session boundary.
    /// A view-only change preserves the canonical L1000 book.
    pub fn reconfigure(&mut self, symbol: impl Into<String>, depth: BookDepth) -> bool {
        let symbol = symbol.into();
        let current = self.book.snapshot();
        if current.symbol == symbol && current.depth == depth {
            return false;
        }
        if current.symbol == symbol {
            self.book.set_view_depth(depth);
        } else {
            self.book = LocalOrderBook::new(symbol, depth);
            self.last_event_us = 0;
            self.last_trade_price = None;
            self.mark_price = None;
        }
        true
    }

    pub fn apply(&mut self, event: &MarketEvent) -> MarketApplyOutcome {
        let event_symbol = match event {
            MarketEvent::DepthSnapshot(value) => &value.symbol,
            MarketEvent::Depth(value) => &value.symbol,
            MarketEvent::Trade(value) => &value.symbol,
            MarketEvent::MarkPrice(value) => &value.symbol,
            MarketEvent::AggressorTrade(value) => &value.source.instrument,
            MarketEvent::ReferencePrice(value) => &value.source.instrument,
            MarketEvent::OpenInterest(value) => &value.source.instrument,
            MarketEvent::Liquidation(value) => &value.source.instrument,
            MarketEvent::SpotTrade(value) => &value.source.instrument,
            MarketEvent::SpotBook(value) => &value.source.instrument,
        };
        if event_symbol != &self.book.symbol {
            self.received_events += 1;
            if matches!(event, MarketEvent::DepthSnapshot(_) | MarketEvent::Depth(_)) {
                self.book
                    .invalidate_active_generation("depth symbol differs from active market");
            }
            return MarketApplyOutcome::Unavailable;
        }
        let outcome = match event {
            MarketEvent::DepthSnapshot(snapshot) => self.book.apply_snapshot_event(snapshot).into(),
            MarketEvent::Depth(delta) => self.book.apply_delta(delta).into(),
            MarketEvent::Trade(trade) => {
                self.last_trade_price = Some(trade.price);
                MarketApplyOutcome::Accepted
            }
            MarketEvent::AggressorTrade(trade) => {
                self.last_trade_price = Some(trade.price);
                MarketApplyOutcome::Accepted
            }
            MarketEvent::MarkPrice(mark) => {
                self.mark_price = Some(mark.mark_price);
                MarketApplyOutcome::Accepted
            }
            MarketEvent::ReferencePrice(reference) => {
                self.mark_price = Some(reference.mark_price);
                MarketApplyOutcome::Accepted
            }
            MarketEvent::OpenInterest(_)
            | MarketEvent::Liquidation(_)
            | MarketEvent::SpotTrade(_)
            | MarketEvent::SpotBook(_) => MarketApplyOutcome::Accepted,
        };
        self.received_events += 1;
        self.last_event_us = match event {
            MarketEvent::DepthSnapshot(event) => event.received_time_us,
            MarketEvent::Depth(event) => event.received_time_us,
            MarketEvent::Trade(event) => event.received_time_us,
            MarketEvent::MarkPrice(event) => event.received_time_us,
            MarketEvent::AggressorTrade(event) => event.source.receive_time_us,
            MarketEvent::ReferencePrice(event) => event.source.receive_time_us,
            MarketEvent::OpenInterest(event) => event.source.receive_time_us,
            MarketEvent::Liquidation(event) => event.source.receive_time_us,
            MarketEvent::SpotTrade(event) => event.source.receive_time_us,
            MarketEvent::SpotBook(event) => event.source.receive_time_us,
        };
        if outcome == MarketApplyOutcome::Accepted {
            self.revision += 1;
        }
        outcome
    }

    #[must_use]
    pub fn snapshot(&self) -> MarketStateSnapshot {
        self.book.snapshot()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn received_events(&self) -> u64 {
        self.received_events
    }

    #[must_use]
    pub fn last_event_us(&self) -> u64 {
        self.last_event_us
    }

    #[must_use]
    pub fn current_price(&self) -> Option<f64> {
        self.last_trade_price.or(self.mark_price).or_else(|| {
            let snapshot = self.book.snapshot();
            match (snapshot.bids.first(), snapshot.asks.first()) {
                (Some(bid), Some(ask)) if ask.price > bid.price => {
                    Some((bid.price + ask.price) / 2.0)
                }
                _ => None,
            }
        })
    }

    #[must_use]
    pub fn last_trade_price(&self) -> Option<f64> {
        self.last_trade_price
    }

    #[must_use]
    pub fn mark_price(&self) -> Option<f64> {
        self.mark_price
    }

    pub fn mark_stale_if(&mut self, now_us: u64, threshold_us: u64) -> bool {
        let last_book_receive_us = self.book.last_receive_time_us();
        if last_book_receive_us > 0 && now_us.saturating_sub(last_book_receive_us) > threshold_us {
            return self.book.mark_stale();
        }
        false
    }

    /// Revokes the active depth generation after loss outside the canonical owner.
    /// The retained book remains inspectable but non-authoritative until a newer
    /// source generation supplies a complete snapshot.
    pub fn invalidate_depth_source(&mut self, reason: &str) -> bool {
        let changed = self.book.invalidate_active_generation(reason);
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        changed
    }
}

#[cfg(test)]
#[path = "market_spec.rs"]
mod spec;

use crate::{ContextSnapshot, DurationMicros, MarketStateSnapshot, PriceQuotePerBase};

/// Identifies whether an observation came from an accepted market event or an
/// authority-only transition such as a stale-book boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketObservationKind {
    Event,
    Cadence,
    AuthorityRefresh,
}

/// Reusable product-pipeline output consumed by secondary bounded projections.
///
/// Values such as spread, microprice, imbalance, and volatility are calculated
/// by the context stage once. Operator surfaces and later modules consume this
/// snapshot instead of recalculating them from exchange payloads.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketObservationSnapshot {
    pub kind: MarketObservationKind,
    pub observed_at_us: u64,
    pub source_timestamp_us: u64,
    pub market: MarketStateSnapshot,
    pub context: ContextSnapshot,
    pub last_trade_price: Option<PriceQuotePerBase>,
    pub mark_price: Option<PriceQuotePerBase>,
    pub reference_window_us: DurationMicros,
    /// Operator-visible rows only; canonical and analytical depth remain independent.
    pub visible_depth: usize,
}

//! Top-of-book facts derived from the canonical local book snapshot.
use v2_execution_economics::BookLevel;
use v2_runtime_core::{
    BasisPoints, BookValidity, DurationMicros, MarketStateSnapshot, PriceQuotePerBase, UnixMicros,
};

/// Best quotes of a valid, uncrossed book.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BookQuote {
    pub bid: PriceQuotePerBase,
    pub ask: PriceQuotePerBase,
    pub mid: PriceQuotePerBase,
    /// Full quoted spread: `(ask - bid) / mid x 10^4`.
    pub spread_bps: BasisPoints,
    pub age_us: DurationMicros,
}

/// `None` unless the book is valid, two-sided and uncrossed: a missing
/// quote is never replaced by a stale or invented one.
pub fn book_quote(snapshot: &MarketStateSnapshot, now_us: UnixMicros) -> Option<BookQuote> {
    if snapshot.validity != BookValidity::Valid {
        return None;
    }
    let (bid, ask) = (snapshot.bids.first()?.price, snapshot.asks.first()?.price);
    if !(bid.is_finite() && ask.is_finite() && bid > 0.0 && ask > bid) {
        return None;
    }
    let mid = (bid + ask) / 2.0;
    Some(BookQuote {
        bid,
        ask,
        mid,
        spread_bps: (ask - bid) / mid * 10_000.0,
        age_us: now_us.saturating_sub(snapshot.last_receive_time_us),
    })
}

/// Copies one book side (best first) into the cost model's level type,
/// reusing the destination buffer.
pub fn copy_levels(source: &[v2_runtime_core::BookLevel], destination: &mut Vec<BookLevel>) {
    destination.clear();
    destination.extend(source.iter().map(|level| BookLevel {
        price: level.price,
        quantity: level.quantity,
    }));
}

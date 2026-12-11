//! Synthetic accepted events for the host specs. Times are exchange
//! microseconds after `T0`.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, BookLevel, BookValidity, DepthDelta, InstrumentGrid,
    LiquidationEvent, MarketEvent, MarketStateSnapshot, OpenInterestSample, SourceIdentity,
    SourceVenue,
};

pub(crate) const T0: u64 = 1_796_774_400_000_000;
pub(crate) const SECOND: u64 = 1_000_000;

pub(crate) fn settings(text: &str) -> Arc<OperationSnapshot> {
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

fn source(after_us: u64, sequence: u64) -> SourceIdentity {
    SourceIdentity {
        venue: SourceVenue::FuturesPerpetual,
        instrument: "BTCUSDT".into(),
        sequence,
        event_time_us: T0 + after_us,
        receive_time_us: T0 + after_us + 40_000,
        source_revision: 1,
        source_fingerprint: 1,
    }
}

/// A valid book: `bid` and `ask` as (price, quantity) nearest first.
pub(crate) fn book(
    after_us: u64,
    update: u64,
    bid: &[(f64, f64)],
    ask: &[(f64, f64)],
) -> MarketStateSnapshot {
    let side = |levels: &[(f64, f64)]| -> Arc<[BookLevel]> {
        levels
            .iter()
            .map(|&(price, quantity)| BookLevel { price, quantity })
            .collect()
    };
    MarketStateSnapshot {
        symbol: "BTCUSDT".into(),
        validity: BookValidity::Valid,
        last_update_id: update,
        last_exchange_time_us: T0 + after_us,
        last_receive_time_us: T0 + after_us + 40_000,
        bids: side(bid),
        asks: side(ask),
        ..MarketStateSnapshot::default()
    }
}

pub(crate) fn depth(after_us: u64, update: u64) -> MarketEvent {
    MarketEvent::Depth(DepthDelta {
        symbol: "BTCUSDT".into(),
        first_update_id: update,
        final_update_id: update,
        previous_final_update_id: update.checked_sub(1),
        source_generation: 1,
        grid: InstrumentGrid::decimal_atoms(),
        bids: Vec::new(),
        asks: Vec::new(),
        exchange_time_us: T0 + after_us,
        received_time_us: T0 + after_us + 40_000,
    })
}

pub(crate) fn trade(
    after_us: u64,
    sequence: u64,
    buyer: bool,
    price: f64,
    quantity: f64,
) -> MarketEvent {
    MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: source(after_us, sequence),
        side: if buyer {
            AggressorSide::Buy
        } else {
            AggressorSide::Sell
        },
        price,
        quantity,
    })
}

pub(crate) fn liquidation(
    after_us: u64,
    sequence: u64,
    buyer: bool,
    price: f64,
    quantity: f64,
) -> MarketEvent {
    MarketEvent::Liquidation(LiquidationEvent {
        source: source(after_us, sequence),
        side: if buyer {
            AggressorSide::Buy
        } else {
            AggressorSide::Sell
        },
        price,
        original_quantity: quantity,
        filled_quantity: quantity,
        partial_coverage: false,
    })
}

pub(crate) fn open_interest(after_us: u64, sequence: u64, open_interest_base: f64) -> MarketEvent {
    MarketEvent::OpenInterest(OpenInterestSample {
        source: source(after_us, sequence),
        open_interest_base,
        requested_cadence_us: 5 * SECOND,
        observed_cadence_us: Some(5 * SECOND),
        rate_limited: false,
    })
}

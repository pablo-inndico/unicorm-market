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

/// One second of a steady market per step: the mid drifts `sign x 0.2`
/// basis points per second with a small deterministic wiggle, aggressors
/// on the trend side trade 1.0 against 0.3, the queue on the trend side
/// is three times the other and open interest grows. `sign = -1` is the
/// exact mirror: prices reflected geometrically around 100, sides and
/// queues swapped.
pub(crate) fn trend_stream(sign: f64, seconds: u64) -> Vec<(MarketEvent, MarketStateSnapshot)> {
    stream(sign, seconds, 0.000_02, (6.0, 2.0))
}

/// `trend_stream` with the drift per second, as a log return, and the
/// sizes of the best queue with and against the trend.
pub(crate) fn stream(
    sign: f64,
    seconds: u64,
    drift: f64,
    queues: (f64, f64),
) -> Vec<(MarketEvent, MarketStateSnapshot)> {
    let trending = Phase {
        seconds,
        drift,
        queues,
        trades: (1.0, 0.3),
    };
    phased(sign, &[trending])
}

/// One stretch of a synthetic market: its length, its drift per second as
/// a log return, the best queue with and against the trend and the
/// aggressor quantity with and against it.
#[derive(Clone, Copy)]
pub(crate) struct Phase {
    pub(crate) seconds: u64,
    pub(crate) drift: f64,
    pub(crate) queues: (f64, f64),
    pub(crate) trades: (f64, f64),
}

/// A market with no drift and no lean on either side.
pub(crate) const fn flat(seconds: u64) -> Phase {
    Phase {
        seconds,
        drift: 0.0,
        queues: (3.0, 3.0),
        trades: (0.6, 0.6),
    }
}

/// The phases one after another, one second per step, the price
/// continuous across them. `sign = -1` is the exact mirror.
pub(crate) fn phased(sign: f64, phases: &[Phase]) -> Vec<(MarketEvent, MarketStateSnapshot)> {
    let mut events = Vec::new();
    let (mut second, mut drifted) = (0_u64, 0.0_f64);
    for phase in phases {
        for _ in 0..phase.seconds {
            let now = second * SECOND;
            let wiggle = [0.0, 0.000_004, -0.000_003, 0.000_005, -0.000_002][(second % 5) as usize];
            let log_mid = sign * (drifted + wiggle);
            let (half, deep) = (0.000_05, 0.000_15);
            let price = |offset: f64| 100.0 * (log_mid + offset).exp();
            let swap = |(with, against): (f64, f64)| {
                if sign > 0.0 {
                    (with, against)
                } else {
                    (against, with)
                }
            };
            let (bid_size, ask_size) = swap(phase.queues);
            let bid = [(price(-half), bid_size), (price(-deep), 5.0)];
            let ask = [(price(half), ask_size), (price(deep), 5.0)];
            let market = book(now, second + 1, &bid, &ask);
            events.push((depth(now, second + 1), market.clone()));
            let (buy, sell) = swap(phase.trades);
            let bought = trade(now + 300_000, 2 * second + 1, true, price(half), buy);
            let sold = trade(now + 600_000, 2 * second + 2, false, price(-half), sell);
            events.push((bought, market.clone()));
            events.push((sold, market.clone()));
            if second % 5 == 0 {
                let open = 50_000.0 * (1.0 + drifted);
                events.push((open_interest(now + 700_000, second + 1, open), market));
            }
            second += 1;
            drifted += phase.drift;
        }
    }
    events
}

/// A state under `keys` after `seconds` of `trend_stream(sign, ..)`, and
/// the exchange time just after its last event.
pub(crate) fn trended(
    keys: &OperationSnapshot,
    sign: f64,
    seconds: u64,
) -> (crate::RollingState, u64) {
    let mut state = crate::RollingState::new(keys);
    for (event, market) in trend_stream(sign, seconds) {
        state.apply(&event, &market);
    }
    (state, T0 + seconds * SECOND - 200_000)
}

/// The best quote of the spot market around `mid`.
pub(crate) fn spot_book(after_us: u64, sequence: u64, mid: f64) -> MarketEvent {
    MarketEvent::SpotBook(v2_runtime_core::SpotBookEvent {
        source: SourceIdentity {
            venue: SourceVenue::Spot,
            ..source(after_us, sequence)
        },
        best_bid: mid * 0.999_99,
        bid_quantity: 1.0,
        best_ask: mid * 1.000_01,
        ask_quantity: 1.0,
    })
}

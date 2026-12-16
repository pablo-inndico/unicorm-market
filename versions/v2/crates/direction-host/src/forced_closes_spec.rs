use v2_runtime_core::{AggressorSide, LiquidationEvent, SourceIdentity, SourceVenue};

use super::ForcedCloses;

fn order(at_us: u64, side: AggressorSide, price: f64, filled: f64) -> LiquidationEvent {
    LiquidationEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".into(),
            sequence: at_us,
            event_time_us: at_us,
            receive_time_us: at_us,
            source_revision: 1,
            source_fingerprint: 1,
        },
        side,
        price,
        original_quantity: 2.0,
        filled_quantity: filled,
        partial_coverage: true,
    }
}

#[test]
fn a_forced_sale_closes_a_long_and_a_forced_purchase_a_short() {
    let mut closes = ForcedCloses::default();
    closes.observed(&order(1, AggressorSide::Sell, 100.0, 1.0));
    closes.observed(&order(2, AggressorSide::Sell, 100.0, 0.5));
    closes.observed(&order(3, AggressorSide::Buy, 200.0, 1.0));
    assert_eq!(
        closes.take(),
        [
            ("liq_longs", 150.0),
            ("liq_longs_n", 2.0),
            ("liq_shorts", 200.0),
            ("liq_shorts_n", 1.0)
        ]
    );
}

#[test]
fn the_sums_start_again_after_they_are_read() {
    let mut closes = ForcedCloses::default();
    closes.observed(&order(1, AggressorSide::Sell, 100.0, 1.0));
    let _ = closes.take();
    assert!(closes.take().iter().all(|(_, value)| *value == 0.0));
}

#[test]
fn the_same_order_received_twice_counts_once() {
    let mut closes = ForcedCloses::default();
    let repeated = order(1, AggressorSide::Buy, 100.0, 1.0);
    closes.observed(&repeated);
    closes.observed(&repeated);
    assert_eq!(closes.take()[3], ("liq_shorts_n", 1.0));
}

#[test]
fn an_order_not_filled_yet_counts_its_original_quantity_and_a_broken_one_nothing() {
    let mut closes = ForcedCloses::default();
    closes.observed(&order(1, AggressorSide::Sell, 100.0, 0.0));
    closes.observed(&order(2, AggressorSide::Sell, f64::NAN, 1.0));
    let out = closes.take();
    assert_eq!(out[0], ("liq_longs", 200.0));
    assert_eq!(out[1], ("liq_longs_n", 1.0));
}

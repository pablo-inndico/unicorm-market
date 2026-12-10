use std::sync::Arc;
use v2_runtime_core::*;
#[test]
fn source_identity_is_a_scalar_read_without_retaining_deep_arrays() {
    let mut book = LocalOrderBook::new("BTCUSDT", BookDepth::L5);
    book.apply_snapshot(
        7,
        vec![BookLevel {
            price: 99.,
            quantity: 2.,
        }],
        vec![BookLevel {
            price: 101.,
            quantity: 3.,
        }],
        1000,
    );
    let snapshot = book.snapshot();
    let count = Arc::strong_count(&snapshot.exact_bids);
    assert_eq!(book.source_state(), snapshot.source_state());
    assert_eq!(Arc::strong_count(&snapshot.exact_bids), count);
    let runtime = SessionRuntime::new(SettingsPort::new(), 8);
    assert_eq!(
        runtime.market_source_state().validity,
        BookValidity::Unavailable
    );
}

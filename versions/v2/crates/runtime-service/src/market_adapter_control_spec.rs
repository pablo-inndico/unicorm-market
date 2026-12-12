//! A new depth generation starts from the grid the canonical book already holds.
use v2_runtime_core::{BookDepth, DepthSnapshot, InstrumentGrid, LocalOrderBook};

use super::known_depth_grid;

fn book_with_grid(symbol: &str, grid: InstrumentGrid) -> LocalOrderBook {
    let mut book = LocalOrderBook::new(symbol, BookDepth::L20);
    let snapshot = DepthSnapshot {
        symbol: symbol.to_owned(),
        last_update_id: 10,
        source_generation: 3,
        grid,
        bids: vec![grid.parse_exact_level("100.0", "1.000").unwrap()],
        asks: vec![grid.parse_exact_level("100.1", "1.000").unwrap()],
        exchange_time_us: 1_000,
        received_time_us: 1_001,
    };
    book.apply_snapshot_event(&snapshot);
    book
}

fn futures_grid() -> InstrumentGrid {
    let info = serde_json::json!({"symbols":[{"symbol":"BTCUSDT","filters":[
        {"filterType":"PRICE_FILTER","tickSize":"0.10"},
        {"filterType":"LOT_SIZE","stepSize":"0.001"}]}]});
    v2_market_data_binance::parse_instrument_grid("BTCUSDT", &info).unwrap()
}

#[test]
fn a_new_depth_generation_is_seeded_with_the_canonical_grid() {
    let grid = futures_grid();
    let mut book = book_with_grid("BTCUSDT", grid);
    assert_eq!(known_depth_grid(&book.snapshot(), "BTCUSDT"), Some(grid));
    // An invalidated generation still holds the grid the next snapshot must fit.
    assert!(book.invalidate_active_generation("upstream loss"));
    assert_eq!(known_depth_grid(&book.snapshot(), "BTCUSDT"), Some(grid));
}

#[test]
fn a_book_without_a_snapshot_or_for_another_symbol_seeds_nothing() {
    let empty = LocalOrderBook::new("BTCUSDT", BookDepth::L20);
    assert_eq!(known_depth_grid(&empty.snapshot(), "BTCUSDT"), None);
    let other = book_with_grid("ETHUSDT", futures_grid());
    assert_eq!(known_depth_grid(&other.snapshot(), "BTCUSDT"), None);
}

#[cfg(feature = "direction-measure")]
#[test]
fn a_started_adapter_is_registered_for_the_status_file_under_its_route() {
    use v2_market_data_binance::{SourceProvenanceAuthority, SpotAdapterConfig};

    use super::{futures_route, start_spot_adapter};
    assert_eq!(
        (futures_route(true), futures_route(false)),
        ("futures_depth", "futures_market")
    );
    let names = || crate::flow_status::intake().each(|route| (route.name, route.adapters));
    let started = |name| {
        names()
            .into_iter()
            .find(|(route, _)| *route == name)
            .map(|(_, n)| n)
    };
    let before = started("spot").unwrap_or(0);
    // Nothing listens there: the worker only fails to connect.
    let mut config = SpotAdapterConfig::btcusdt();
    (config.reconnect_limit, config.endpoint) = (0, "ws://127.0.0.1:9".to_owned());
    (config.source_revision, config.source_fingerprint) = (1, 10);
    let adapter = start_spot_adapter(config, SourceProvenanceAuthority::new(1, 10)).unwrap();
    assert_eq!(started("spot"), Some(before + 1));
    adapter.stop();
}

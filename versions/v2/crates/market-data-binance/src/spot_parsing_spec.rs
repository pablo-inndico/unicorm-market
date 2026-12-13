//! The spot best quote comes from the top-5 partial book every 100 ms.
use super::{SPOT_QUOTE_STREAM, parse_spot_event, spot_streams};
use v2_runtime_core::{MarketEvent, SourceVenue};

const DEPTH5: &str = r#"{"stream":"btcusdt@depth5@100ms","data":{"lastUpdateId":400900217,"bids":[["92001.10000000","1.50000000"],["92001.00000000","3.0"]],"asks":[["92001.20000000","0.75000000"],["92001.30000000","2.0"]]}}"#;

#[test]
fn the_route_subscribes_trades_and_the_top_five_book_on_one_socket() {
    assert_eq!(SPOT_QUOTE_STREAM, "depth5@100ms");
    assert_eq!(
        spot_streams("btcusdt"),
        [
            "btcusdt@aggTrade".to_owned(),
            "btcusdt@depth5@100ms".to_owned()
        ]
    );
}

#[test]
fn the_best_level_of_each_side_of_the_partial_book_is_the_spot_quote() {
    let event = parse_spot_event(DEPTH5, 1_700_000_000_123_000, 7, 11).unwrap();
    let Some(MarketEvent::SpotBook(quote)) = event else {
        panic!("{event:?}");
    };
    assert_eq!((quote.best_bid, quote.bid_quantity), (92_001.1, 1.5));
    assert_eq!((quote.best_ask, quote.ask_quantity), (92_001.2, 0.75));
    assert_eq!(quote.source.sequence, 400_900_217);
    assert_eq!(quote.source.instrument, "BTCUSDT");
    // Without an exchange time the event is stamped when it arrived.
    assert_eq!(quote.source.event_time_us, 1_700_000_000_123_000);
    assert_eq!(quote.source.venue, SourceVenue::Spot);
    assert_eq!(
        (
            quote.source.source_revision,
            quote.source.source_fingerprint
        ),
        (7, 11)
    );
}

#[test]
fn a_partial_book_with_an_empty_side_or_no_stream_name_is_no_quote() {
    let one_sided = r#"{"stream":"btcusdt@depth5@100ms","data":{"lastUpdateId":1,"bids":[],"asks":[["1","1"]]}}"#;
    assert_eq!(parse_spot_event(one_sided, 1, 0, 0), Ok(None));
    // The bare frame names no symbol, so it cannot be attributed.
    let bare = r#"{"lastUpdateId":1,"bids":[["1","1"]],"asks":[["2","1"]]}"#;
    assert_eq!(parse_spot_event(bare, 1, 0, 0), Ok(None));
}

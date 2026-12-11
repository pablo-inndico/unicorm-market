//! The spot route answers for itself exactly as the futures routes do: the
//! spot versus futures comparison is only meaningful if a dead or lossy spot
//! feed cannot pass for a quiet one.
use std::{
    net::TcpListener,
    sync::mpsc::sync_channel,
    thread,
    time::{Duration, Instant},
};

use crate::{
    AdapterDrops, AdapterHealth, AdapterTelemetry, BinanceSpotAdapter, PublicationAdmission,
    SpotAdapterConfig, parse_spot_event, publish_event,
};

const TRADE: &str =
    r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":4,"p":"99.5","q":"1","m":true}"#;
const QUOTE: &str = r#"{"e":"bookTicker","E":1700000000000,"s":"BTCUSDT","u":9,"b":"99.5","B":"1","a":"99.6","A":"2"}"#;

fn unreachable_config(reconnect_limit: u32) -> SpotAdapterConfig {
    let listener = TcpListener::bind("127.0.0.1:0").expect("local port");
    let port = listener.local_addr().expect("local address").port();
    drop(listener);
    let mut config = SpotAdapterConfig::btcusdt();
    config.endpoint = format!("ws://127.0.0.1:{port}/stream");
    config.reconnect_limit = reconnect_limit;
    config.reconnect_backoff = Duration::from_millis(20);
    config.stream_idle_limit = Some(Duration::from_millis(200));
    config
}

fn poll_until<F>(adapter: &mut BinanceSpotAdapter, mut done: F) -> Result<(), String>
where
    F: FnMut(&BinanceSpotAdapter) -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        adapter.poll()?;
        if done(adapter) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[test]
fn a_spot_worker_that_exhausted_its_retries_fails_the_poll_with_the_reason() {
    let mut adapter = BinanceSpotAdapter::start(unreachable_config(0)).unwrap();

    let error = poll_until(&mut adapter, |_| false)
        .expect_err("a dead spot worker kept answering `no events`");

    assert!(error.contains("reconnect budget exhausted"), "{error}");
    assert!(error.contains("transport"), "the cause is missing: {error}");
    assert_eq!(adapter.health(), AdapterHealth::Dead { reason: error });
    assert!(adapter.poll().is_err(), "death must be permanent");
}

#[test]
fn a_spot_worker_between_attempts_reports_recovering_with_its_cause() {
    let mut adapter = BinanceSpotAdapter::start(unreachable_config(1_000)).unwrap();

    poll_until(&mut adapter, |adapter| {
        matches!(adapter.health(), AdapterHealth::Recovering { .. })
    })
    .expect("a recovering spot worker is not dead");

    match adapter.health() {
        AdapterHealth::Recovering {
            cause, attempts, ..
        } => {
            assert_eq!(cause, "transport");
            assert!(attempts >= 1);
        }
        other => panic!("expected a recovering spot worker, got {other:?}"),
    }
}

#[test]
fn a_spot_worker_stopped_by_its_owner_is_stopped_not_dead() {
    let mut adapter = BinanceSpotAdapter::start(unreachable_config(1_000)).unwrap();
    assert_eq!(adapter.health(), AdapterHealth::Connecting);

    adapter.stop();

    assert_eq!(adapter.health(), AdapterHealth::Stopped);
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        assert_eq!(adapter.poll(), Ok(None), "an owner stop is not a failure");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn spot_drops_are_counted_as_spot_trades_and_spot_quotes() {
    let (sender, _receiver) = sync_channel(1);
    let telemetry = AdapterTelemetry::default();
    let event = |payload: &str| parse_spot_event(payload, 1, 0, 0).unwrap().unwrap();

    assert_eq!(
        publish_event(&sender, event(QUOTE), &telemetry),
        PublicationAdmission::Accepted
    );
    for payload in [TRADE, TRADE, QUOTE] {
        assert_eq!(
            publish_event(&sender, event(payload), &telemetry),
            PublicationAdmission::Full
        );
    }

    let drops = telemetry.dropped.snapshot();
    assert_eq!(
        drops,
        AdapterDrops {
            spot_trades: 2,
            spot_quotes: 1,
            ..AdapterDrops::default()
        }
    );
    assert_eq!(drops.total(), 3);
}

#[test]
fn a_spot_adapter_that_dropped_nothing_reports_zero_drops() {
    let adapter = BinanceSpotAdapter::start(unreachable_config(0)).unwrap();
    assert_eq!(adapter.drops(), AdapterDrops::default());
}

#[test]
fn the_book_ticker_of_the_spot_venue_is_read_as_it_is_sent_without_an_event_type() {
    // The spot venue sends its book ticker with no `e` and no `E`:
    // update id, symbol and the best quote of each side.
    let raw = r#"{"u":400900217,"s":"BTCUSDT","b":"92001.10000000","B":"1.50000000","a":"92001.20000000","A":"0.75000000"}"#;
    let wrapped = format!(r#"{{"stream":"btcusdt@bookTicker","data":{raw}}}"#);
    for payload in [raw, wrapped.as_str()] {
        let event = parse_spot_event(payload, 1_700_000_000_123_000, 7, 11).unwrap();
        let Some(v2_runtime_core::MarketEvent::SpotBook(quote)) = event else {
            panic!("{event:?}");
        };
        assert_eq!((quote.best_bid, quote.bid_quantity), (92_001.1, 1.5));
        assert_eq!((quote.best_ask, quote.ask_quantity), (92_001.2, 0.75));
        assert_eq!(quote.source.sequence, 400_900_217);
        // Without an exchange time the event is stamped when it arrived.
        assert_eq!(quote.source.event_time_us, 1_700_000_000_123_000);
        assert_eq!(quote.source.venue, v2_runtime_core::SourceVenue::Spot);
    }
    // A subscription answer or any other untyped frame is still nothing.
    assert_eq!(
        parse_spot_event(r#"{"result":null,"id":1}"#, 1, 0, 0),
        Ok(None)
    );
    assert_eq!(
        parse_spot_event(r#"{"u":1,"s":"BTCUSDT"}"#, 1, 0, 0),
        Ok(None)
    );
}

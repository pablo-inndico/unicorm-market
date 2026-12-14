//! One spot stream cannot hide behind the other.
use std::time::{Duration, Instant};

use super::{SpotSilenceLimits, SpotWatch};
use crate::parse_spot_event;

const TRADE: &str =
    r#"{"e":"aggTrade","E":1700000000000,"s":"BTCUSDT","a":4,"p":"99.5","q":"1","m":true}"#;
const QUOTE: &str = r#"{"e":"bookTicker","E":1700000000000,"s":"BTCUSDT","u":9,"b":"99.5","B":"1","a":"99.6","A":"2"}"#;

fn event(payload: &str) -> v2_runtime_core::MarketEvent {
    parse_spot_event(payload, 1, 0, 0).unwrap().unwrap()
}

#[test]
fn a_spot_stream_silent_past_its_limit_ends_the_session_while_the_other_flows() {
    let limits = SpotSilenceLimits {
        book: Some(Duration::from_secs(5)),
        trades: Some(Duration::from_secs(30)),
    };
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let mut watch = SpotWatch::new(limits, "BTCUSDT", start);
    assert!(watch.check(after(5)).is_ok());
    // The book keeps ticking; trades never arrive.
    for second in 1..=31 {
        watch.observe(&event(QUOTE), after(second));
    }
    assert!(watch.check(after(30)).is_ok());
    let failure = watch.check(after(31)).unwrap_err();
    assert_eq!(
        failure.detail(),
        "stream btcusdt@aggTrade silent for more than 30000 ms"
    );
    // A trade restarts its own clock and no other.
    watch.observe(&event(TRADE), after(31));
    assert!(watch.check(after(36)).is_ok());
    let failure = watch.check(after(37)).unwrap_err();
    assert_eq!(
        failure.detail(),
        "stream btcusdt@depth5@100ms silent for more than 5000 ms"
    );
    // Without limits nothing is ever reported: the default.
    let unwatched = SpotWatch::new(SpotSilenceLimits::NONE, "BTCUSDT", start);
    assert!(unwatched.check(after(86_400)).is_ok());
}

use super::*;

#[test]
fn normalized_event_rejects_invalid_source_and_clock_order() {
    let mut event = NormalizedEvent::new(1, 1, 20, 10, "feed");
    assert_eq!(event.validate(), Err(FailureCode::InvalidConfiguration));
    event = NormalizedEvent::new(1, 1, 10, 20, "");
    assert_eq!(event.validate(), Err(FailureCode::InvalidConfiguration));
}

#[test]
fn normalized_event_preserves_source_and_freshness() {
    let event = NormalizedEvent::new(7, 9, 100, 125, "depth-feed");
    assert_eq!(event.source, "depth-feed");
    assert_eq!(event.freshness_us, Some(25));
    assert_eq!(event.validate(), Ok(()));
}

#[test]
fn normalized_market_event_preserves_three_distinct_clocks() {
    let event = NormalizedEvent::with_source_time(7, 9, 1_000, 1_125, 1_150, "depth-feed");
    assert_eq!(event.source_event_us, Some(1_000));
    assert_eq!(event.received_us, 1_125);
    assert_eq!(event.canonical_us, 1_150);
    assert_eq!(event.validate(), Ok(()));
}

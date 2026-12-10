//! Original normalization semantics before native-time evidence is added.
use v2_runtime_core::MarketEvent;
fn parse(data: &serde_json::Value) -> Result<MarketEvent, String> {
    crate::parse_open_interest(
        &data.to_string(),
        1_000_000,
        17,
        1_000_000,
        Some(1_000_000),
        3,
        5,
        false,
    )
}
fn payload() -> serde_json::Value {
    serde_json::json!({"symbol":"BTCUSDT","openInterest":"12.5"})
}
#[test]
fn current_oi_native_equal_receive_and_missing_time_normalize_identically() {
    let missing = payload();
    let mut native = payload();
    native["time"] = serde_json::json!(1_000);
    let a = parse(&missing).unwrap();
    let b = parse(&native).unwrap();
    assert_eq!(a, b);
    let MarketEvent::OpenInterest(sample) = a else {
        panic!("OI sample")
    };
    assert_eq!(
        (
            sample.source.sequence,
            sample.source.event_time_us,
            sample.source.receive_time_us
        ),
        (17, 1_000_000, 1_000_000)
    );
    assert_eq!(sample.open_interest_base.to_bits(), 12.5f64.to_bits());
}
#[test]
fn current_oi_null_noninteger_and_zero_time_preserve_legacy_behavior() {
    let missing = parse(&payload()).unwrap();
    for field in [
        serde_json::Value::Null,
        serde_json::json!("invalid"),
        serde_json::json!(-1),
    ] {
        let mut value = payload();
        value["time"] = field;
        assert_eq!(parse(&value).unwrap(), missing);
    }
    let mut zero = payload();
    zero["time"] = serde_json::json!(0);
    let MarketEvent::OpenInterest(sample) = parse(&zero).unwrap() else {
        panic!("OI sample")
    };
    assert_eq!(
        sample.source.event_time_us, 0,
        "zero remains parsed provider time, not implicit fallback"
    );
    assert_eq!(sample.source.receive_time_us, 1_000_000);
}
#[test]
fn current_oi_timestamp_overflow_preserves_original_error() {
    let mut value = payload();
    value["time"] = serde_json::json!(u64::MAX);
    assert_eq!(
        parse(&value).unwrap_err(),
        "timestamp time overflows microseconds"
    );
}

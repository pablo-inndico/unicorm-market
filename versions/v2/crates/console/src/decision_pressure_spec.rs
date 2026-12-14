//! The panel maps the recorded pressure and groups the tested visits.
use serde_json::json;

use super::{Group, pressure, refill, volume};

#[test]
fn the_recorded_pressure_is_read_as_written_and_missing_is_none() {
    let status = json!({"live": {"pressure": {
        "low_price": 100.0, "high_price": 100.5, "from": -1, "elapsed_us": 4_000_000,
        "pushed_quote": 80_000.0, "push_rate": 20_000.0, "depth_quote": 60_000.0,
        "refill_ratio": null}}});
    let read = pressure(&status).unwrap();
    assert_eq!((read.from, read.elapsed_us), (-1, 4_000_000));
    assert_eq!(
        (read.depth_quote, read.refill_ratio),
        (Some(60_000.0), None)
    );
    assert_eq!(pressure(&json!({"live": {"pressure": null}})), None);
}

#[test]
fn the_refill_is_named_by_its_band() {
    assert!(refill(Some(1.1)).contains("all it loses"));
    assert!(refill(Some(0.6)).contains("part"));
    assert!(refill(Some(0.1)).contains("drains"));
    assert!(refill(Some(-0.4)).contains("pulled"));
    assert!(refill(None).contains("not read"));
    assert_eq!(Group::default().decided, 0);
}

#[test]
fn the_volume_ratio_is_named_low_normal_or_high() {
    assert!(volume(Some(0.55)).contains("0.55× the usual level of the day · low"));
    assert!(volume(Some(1.0)).ends_with("normal"));
    assert!(volume(Some(2.0)).ends_with("high"));
    assert!(volume(None).contains("not read"));
}

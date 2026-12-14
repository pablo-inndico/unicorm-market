#![cfg(test)]
use crate::{ContextBucket, Direction, MinuteBar, MinuteBars, range_position, trend};
use v2_operation_settings::ContextSettings;

const MIN: u64 = 60_000_000;
const DAY: u64 = 1_440 * MIN;
/// A UTC midnight, so day arithmetic in the specs is exact.
const T0: u64 = 20_796 * DAY;

/// One mid per minute following `price(minute)`.
fn bars(minutes: u64, price: impl Fn(u64) -> f64) -> MinuteBars {
    let mut bars = MinuteBars::default();
    for minute in 0..minutes {
        bars.push_mid(T0 + minute * MIN, price(minute));
    }
    bars
}

#[test]
fn range_position_locates_the_mid_between_low_and_high() {
    let position = range_position(50_100.0, 50_200.0, 50_000.0).unwrap();
    assert!((position.position - 0.5).abs() < 1e-12);
    assert!((position.to_high_bps - 100.0 / 50_100.0 * 1e4).abs() < 1e-9);
    assert!((position.to_low_bps - 100.0 / 50_100.0 * 1e4).abs() < 1e-9);
    assert_eq!(
        range_position(50_000.0, 50_000.0, 50_000.0),
        None,
        "flat range"
    );
}

#[test]
fn a_bar_keeps_high_low_close_and_completes_when_the_minute_changes() {
    let mut bars = MinuteBars::default();
    assert_eq!(bars.push_mid(T0, 100.0), None);
    assert_eq!(bars.push_mid(T0 + 10, 103.0), None);
    bars.push_trade(T0 + 20, 102.0, 2.0);
    assert_eq!(bars.push_mid(T0 + 30, 99.0), None);
    let done = bars.push_mid(T0 + MIN, 101.0).unwrap();
    let expected = MinuteBar {
        minute: T0 / MIN,
        high: 103.0,
        low: 99.0,
        close: 99.0,
        traded_quote: 204.0,
        traded_base: 2.0,
    };
    assert_eq!(done, expected);
}

#[test]
fn a_range_needs_its_window_covered() {
    let rising = bars(61, |minute| 50_000.0 + minute as f64);
    let now = T0 + 60 * MIN;
    let context = rising.context(now, 50_060.0, &ContextSettings::default());
    let hour = context.range_1h.unwrap();
    assert!(
        (hour.position - 1.0).abs() < 1e-12,
        "at the high of the hour"
    );
    assert_eq!(context.range_4h, None, "only one hour observed");
    assert_eq!(context.range_24h, None);
    assert_eq!(
        bars(30, |_| 50_000.0)
            .context(T0 + 30 * MIN, 50_000.0, &ContextSettings::default())
            .range_1h,
        None
    );
}

#[test]
fn a_gap_in_the_bars_leaves_the_range_unknown() {
    let mut gappy = bars(20, |minute| 50_000.0 + minute as f64);
    for minute in 50..61 {
        gappy.push_mid(T0 + minute * MIN, 50_000.0 + minute as f64);
    }
    assert_eq!(
        gappy
            .context(T0 + 60 * MIN, 50_060.0, &ContextSettings::default())
            .range_1h,
        None
    );
}

#[test]
fn trend_scores_the_move_against_its_own_realized_volatility() {
    // A straight line is fully efficient.
    let line: Vec<f64> = (0..=60)
        .map(|i| 50_000.0 * (1.0 + 0.0001 * i as f64))
        .collect();
    let up = trend(&line).unwrap();
    assert!((up.efficiency - 1.0).abs() < 1e-9);
    assert!(up.z > 7.0, "60 equal steps: z = sqrt(60)");
    assert!(up.change_bps > 59.0 && up.change_bps < 61.0);
    // A zig-zag that ends where it started has no trend.
    let zigzag: Vec<f64> = (0..=60).map(|i| 50_000.0 + (i % 2) as f64 * 10.0).collect();
    let flat = trend(&zigzag).unwrap();
    assert!(flat.efficiency.abs() < 1e-9 && flat.z.abs() < 1e-9);
    assert_eq!(trend(&[50_000.0; 61]), None, "no movement, no score");
    assert_eq!(trend(&[50_000.0]), None);
}

#[test]
fn vwap_uses_only_the_trades_of_the_current_utc_day() {
    let mut bars = MinuteBars::default();
    bars.push_mid(T0 - MIN, 40_000.0);
    bars.push_trade(T0 - MIN + 1, 40_000.0, 100.0); // yesterday
    bars.push_mid(T0, 50_000.0);
    bars.push_trade(T0 + 1, 50_000.0, 1.0);
    bars.push_mid(T0 + MIN, 50_300.0);
    bars.push_trade(T0 + MIN + 1, 50_300.0, 2.0);
    let context = bars.context(T0 + MIN + 2, 50_200.0, &ContextSettings::default());
    let deviation = context.vwap_deviation_bps.unwrap();
    assert!(
        (deviation - 0.0).abs() < 1e-9,
        "vwap = (50000 + 2 x 50300) / 3 = 50200"
    );
    assert_eq!(context.utc_hour, 0);
}

#[test]
fn bucket_puts_the_extreme_first_then_the_trend() {
    let rising = bars(61, |minute| 50_000.0 * (1.0 + 0.0001 * minute as f64));
    let now = T0 + 60 * MIN;
    let top = rising.context(now, 50_000.0 * 1.006, &ContextSettings::default());
    assert_eq!(
        top.bucket(Direction::Up, &ContextSettings::default()),
        ContextBucket::NearExtreme
    );
    assert_eq!(
        top.bucket(Direction::Down, &ContextSettings::default()),
        ContextBucket::AgainstTrend
    );
    let middle = rising.context(now, 50_000.0 * 1.003, &ContextSettings::default());
    assert_eq!(
        middle.bucket(Direction::Up, &ContextSettings::default()),
        ContextBucket::Open
    );
    assert_eq!(
        middle.bucket(Direction::Down, &ContextSettings::default()),
        ContextBucket::AgainstTrend
    );
    let young =
        bars(10, |_| 50_000.0).context(T0 + 10 * MIN, 50_000.0, &ContextSettings::default());
    assert_eq!(
        young.bucket(Direction::Up, &ContextSettings::default()),
        ContextBucket::Unknown
    );
    for bucket in ContextBucket::ALL {
        assert_eq!(ContextBucket::parse(bucket.name()), bucket);
    }
}

#[test]
fn restored_bars_rebuild_the_same_context() {
    let original = bars(61, |minute| 50_000.0 + (minute % 7) as f64 * 3.0);
    let mut restored = MinuteBars::default();
    for bar in original.completed() {
        restored.restore(*bar);
    }
    let now = T0 + 60 * MIN;
    restored.push_mid(now, 50_010.0);
    let mut live = original.clone();
    live.push_mid(now, 50_010.0);
    assert_eq!(
        restored.context(now, 50_010.0, &ContextSettings::default()),
        live.context(now, 50_010.0, &ContextSettings::default())
    );
}

#[test]
fn the_share_of_observed_minutes_a_window_needs_is_a_setting() {
    // 50 of the last 60 minutes: enough at 80 % coverage, not at 90 %.
    let bars = bars(50, |_| 50_000.0);
    let now = T0 + 59 * MIN;
    let strict = ContextSettings::default();
    let lenient = ContextSettings {
        min_coverage: 0.8,
        ..strict
    };
    assert!(bars.window(now, 60, strict.min_coverage).is_none());
    assert_eq!(
        bars.window(now, 60, lenient.min_coverage).map(|w| w.len()),
        Some(50)
    );
}

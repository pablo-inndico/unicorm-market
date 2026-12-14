#![cfg(test)]
use crate::{MinuteBar, MinuteBars, forecast_sigma_bps};
use v2_operation_settings::VolatilitySettings;

const MINUTE_US: u64 = 60_000_000;

fn settings() -> VolatilitySettings {
    VolatilitySettings {
        short_minutes: 10,
        medium_minutes: 60,
        long_minutes: 240,
    }
}

/// `count` consecutive bars ending at `last_minute`, each with the same
/// high-low ratio.
fn bars(last_minute: u64, count: u64, ratio: f64) -> MinuteBars {
    let mut bars = MinuteBars::default();
    for minute in last_minute + 1 - count..=last_minute {
        bars.restore(MinuteBar {
            minute,
            high: 100.0 * ratio,
            low: 100.0,
            close: 100.0,
            traded_quote: 0.0,
            traded_base: 0.0,
        });
    }
    bars
}

#[test]
fn equal_ranges_give_the_parkinson_volatility_scaled_to_the_horizon() {
    let ratio: f64 = 1.001;
    let history = bars(1_000, 300, ratio);
    let per_minute = ratio.ln().powi(2) / (4.0 * std::f64::consts::LN_2);
    let expected = (per_minute * 10.0).sqrt() * 10_000.0;
    let now = 1_000 * MINUTE_US + 30_000_000;
    let forecast = forecast_sigma_bps(&history, now, 600, &settings()).unwrap();
    assert!((forecast - expected).abs() < 1e-9, "{forecast} {expected}");
}

#[test]
fn windows_without_coverage_are_left_out_and_the_short_one_is_required() {
    // 30 bars: the 10-minute window is covered, the longer ones are not.
    let recent = bars(1_000, 30, 1.002);
    let now = 1_000 * MINUTE_US;
    let only_short = forecast_sigma_bps(&recent, now, 600, &settings()).unwrap();
    let per_minute = 1.002f64.ln().powi(2) / (4.0 * std::f64::consts::LN_2);
    assert!((only_short - (per_minute * 10.0).sqrt() * 10_000.0).abs() < 1e-9);
    // Five bars cover no window at all.
    assert_eq!(
        forecast_sigma_bps(&bars(1_000, 5, 1.002), now, 600, &settings()),
        None
    );
    // Stale history: the window ends an hour after the last bar.
    assert_eq!(
        forecast_sigma_bps(&recent, now + 60 * MINUTE_US, 600, &settings()),
        None
    );
}

#[test]
fn a_calm_recent_window_is_pulled_up_by_a_wilder_day() {
    let mut history = bars(940, 200, 1.004);
    for minute in 941..=1_000 {
        history.restore(MinuteBar {
            minute,
            high: 100.05,
            low: 100.0,
            close: 100.0,
            traded_quote: 0.0,
            traded_base: 0.0,
        });
    }
    let now = 1_000 * MINUTE_US;
    let blended = forecast_sigma_bps(&history, now, 600, &settings()).unwrap();
    let calm_only = VolatilitySettings {
        medium_minutes: 11,
        long_minutes: 12,
        ..settings()
    };
    let calm = forecast_sigma_bps(&history, now, 600, &calm_only).unwrap();
    assert!(blended > calm * 1.5, "{blended} {calm}");
}

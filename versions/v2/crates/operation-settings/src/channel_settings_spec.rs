#![cfg(test)]
//! The local channel reads bounded keys, is off by default, and knows its
//! scheduled hot windows.
use crate::{OperationCandidate, OperationSettingsError};

fn rejected(text: &str) -> Option<OperationSettingsError> {
    OperationCandidate::parse(text).unwrap().validate().err()
}

fn out_of_range(key: &str) -> Option<OperationSettingsError> {
    Some(OperationSettingsError::OutOfRange(key.to_owned()))
}

#[test]
fn the_channel_is_off_by_default_with_its_proposed_values() {
    let channel = OperationCandidate::default().direction.channel;
    assert!(!channel.enabled);
    assert_eq!(channel.min_width_bps, 12.0);
    assert_eq!(channel.min_touches, 2);
    assert_eq!(channel.outer_windows, 4);
    assert_eq!(channel.rest_us, 120_000_000);
    assert_eq!(channel.min_net_target_quote, 0.2);
    let on = OperationCandidate::parse("channel.enabled = true").unwrap();
    assert!(on.direction.channel.enabled);
    assert_eq!(on.validate(), Ok(()));
}

#[test]
fn every_channel_key_is_bounded() {
    for (text, key) in [
        ("channel.min_width_bps = 0.5", "channel.min_width_bps"),
        ("channel.edge_fraction = 0.6", "channel.edge_fraction"),
        ("channel.min_touches = 0", "channel.min_touches"),
        ("channel.squeeze_ratio = 1.5", "channel.squeeze_ratio"),
        ("channel.outer_windows = 1", "channel.outer_windows"),
        (
            "channel.breakout_strength = 1.5",
            "channel.breakout_strength",
        ),
        ("channel.rest_us = 999999", "channel.rest_us"),
        (
            "channel.min_net_target_quote = -1",
            "channel.min_net_target_quote",
        ),
        ("channel.burst_ratio = 0.5", "channel.burst_ratio"),
        (
            "channel.hot_open_end_min = 1441",
            "channel.hot_open_end_min",
        ),
    ] {
        assert_eq!(rejected(text), out_of_range(key), "{text}");
    }
}

#[test]
fn a_hot_window_cannot_end_before_it_starts_and_the_outer_channel_must_fit_the_grid() {
    let backwards = "channel.hot_close_start_min = 1300\nchannel.hot_close_end_min = 1200";
    assert_eq!(
        rejected(backwards),
        out_of_range("channel.hot_close_end_min")
    );
    // 16 windows of 10 min are 9600 s; the grid holds 6000 s.
    assert_eq!(
        rejected("channel.outer_windows = 16"),
        out_of_range("channel.outer_windows")
    );
}

#[test]
fn the_scheduled_hot_windows_cover_the_us_cash_open_and_close() {
    let channel = OperationCandidate::default().direction.channel;
    // 14:30 UTC, the open in winter; 13:30 UTC, in summer.
    assert!(channel.scheduled_hot(14 * 60 + 30));
    assert!(channel.scheduled_hot(13 * 60 + 30));
    // 21:00 and 20:00 UTC, the close in winter and in summer.
    assert!(channel.scheduled_hot(21 * 60));
    assert!(channel.scheduled_hot(20 * 60));
    // The end is exclusive, and a quiet hour is not hot.
    assert!(!channel.scheduled_hot(890));
    assert!(!channel.scheduled_hot(3 * 60));
}

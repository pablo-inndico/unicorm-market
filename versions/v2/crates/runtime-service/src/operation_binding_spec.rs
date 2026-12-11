//! The intake section reaches the adapters only when settings are given.
use std::time::Duration;

use v2_market_data_binance::StreamSilenceLimits;
use v2_operation_settings::OperationCandidate;

use super::*;

#[test]
fn without_operation_settings_no_stream_is_watched_and_with_them_the_intake_limits_apply() {
    assert_eq!(stream_silence(None), StreamSilenceLimits::NONE);
    assert_eq!(installed_stream_silence(), StreamSilenceLimits::NONE);
    let intake = OperationCandidate::default().intake;
    let limits = stream_silence(Some(&intake));
    assert_eq!(limits.depth, Some(Duration::from_secs(5)));
    assert_eq!(limits.trades, Some(Duration::from_secs(30)));
    assert_eq!(limits.mark_price, Some(Duration::from_secs(10)));
    assert_eq!(limits.liquidations, None);
    let quiet = OperationCandidate::parse("intake.trades_silence_us = 0")
        .unwrap()
        .intake;
    assert_eq!(stream_silence(Some(&quiet)).trades, None);
}

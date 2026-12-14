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

#[test]
fn an_operation_settings_file_is_sealed_or_refused_with_its_reason() {
    let dir = std::env::temp_dir().join(format!("v2-operation-binding-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("operation.settings");
    std::fs::write(
        &file,
        "direction.mode = measure\nintake.depth_silence_us = 4000000\n",
    )
    .unwrap();
    let sealed = load(&file).unwrap();
    assert_eq!(sealed.intake.depth_silence_us, 4_000_000);
    assert_eq!(
        sealed.direction.host.mode,
        v2_operation_settings::DirectionMode::Measure
    );

    std::fs::write(&file, "direction.mode = act\n").unwrap();
    assert!(load(&file).unwrap_err().contains("direction.mode"));
    std::fs::write(&file, "direction.log_capacity = 1\n").unwrap();
    assert!(load(&file).unwrap_err().contains("direction.log_capacity"));
    assert!(
        load(&dir.join("missing"))
            .unwrap_err()
            .contains("cannot be read")
    );
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn the_spot_route_is_unwatched_without_settings_and_held_to_the_intake_limits_with_them() {
    use v2_market_data_binance::SpotSilenceLimits;
    assert_eq!(spot_silence(None), SpotSilenceLimits::NONE);
    assert_eq!(installed_spot_silence(), SpotSilenceLimits::NONE);
    let intake = OperationCandidate::default().intake;
    let limits = spot_silence(Some(&intake));
    assert_eq!(limits.book, Some(Duration::from_secs(5)));
    assert_eq!(limits.trades, Some(Duration::from_secs(30)));
    let quiet = OperationCandidate::parse("intake.trades_silence_us = 0")
        .unwrap()
        .intake;
    assert_eq!(spot_silence(Some(&quiet)).trades, None);
}

#![cfg(test)]
//! Provider-format fixtures stay outside runtime observation implementations.
use v2_market_data_binance::{
    AdapterConfig, SourceProvenanceAuthority, parse_event_with_companion,
};
use v2_runtime_core::{SharedSettingsSnapshot, micros_to_millis_floor, millis_to_micros};

pub(crate) fn open_interest(
    s: &SharedSettingsSnapshot,
    sequence: u64,
    time: u64,
    value: f64,
) -> v2_market_data_binance::source_time::ParsedOpenInterest {
    // Milliseconds belong to this synthetic provider response boundary only.
    let provider_time_ms = micros_to_millis_floor(time);
    let receive_us = millis_to_micros(provider_time_ms)
        .expect("fixture provider clock fits microseconds")
        .saturating_add(5);
    v2_market_data_binance::source_time::parse_open_interest_with_time(
        &format!(r#"{{"symbol":"BTCUSDT","openInterest":"{value}","time":{provider_time_ms}}}"#),
        receive_us,
        sequence,
        s.candidate().open_interest_poll_us,
        None,
        s.revision(),
        s.fingerprint(),
        false,
    )
    .unwrap()
}

pub(crate) fn mark(
    s: &SharedSettingsSnapshot,
    time: u64,
) -> v2_market_data_binance::ParsedFuturesEvent {
    let provider_time_ms = micros_to_millis_floor(time.saturating_sub(1));
    let receive_us = millis_to_micros(provider_time_ms)
        .expect("fixture provider clock fits microseconds")
        .saturating_add(5);
    parse_event_with_companion(
        &format!(
            r#"{{"e":"markPriceUpdate","E":{provider_time_ms},"s":"BTCUSDT","p":"100","i":"100"}}"#
        ),
        receive_us,
        &AdapterConfig::btcusdt_market(),
        1,
        v2_runtime_core::InstrumentGrid::decimal_atoms(),
        &SourceProvenanceAuthority::new(s.revision(), s.fingerprint()),
    )
    .unwrap()
    .unwrap()
}

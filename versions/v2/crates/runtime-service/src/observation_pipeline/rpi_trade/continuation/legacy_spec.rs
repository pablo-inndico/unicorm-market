//! Frozen with the actual schema1 writer before live arithmetic/version changes.
use super::*;
use v2_market_observation::{FormulaId, LimitationCode};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
const OLD: &[u8] = include_bytes!("../../../../../../fixtures/rpi-arithmetic-v1-shell.bin");
fn settings(capacity: usize) -> v2_runtime_core::SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = capacity;
    SettingsPort::new().apply(candidate).unwrap()
}
#[test]
fn actual_old_nonempty_cancellation_state_keeps_bytes_bits_and_v1_identities() {
    let settings = settings(1);
    let cut = settings
        .candidate()
        .operation_profile()
        .policy
        .fast_window_us
        * 2;
    let DecodedRpiState::Legacy(state) = decode_versioned(DecodeRequest {
        bytes: OLD,
        settings: &settings,
        cut,
    })
    .unwrap() else {
        panic!("legacy became current");
    };
    assert!(std::sync::Arc::ptr_eq(&state.settings, &settings));
    assert_eq!(state.schema_version, 1);
    assert_eq!(state.generation, 1);
    let header = state.domain.unwrap();
    assert_eq!(header.schema_version, 1);
    assert_eq!(header.retained_samples, 3);
    assert_eq!(header.covered_non_rpi, 3);
    assert_eq!(header.total_quantity.to_bits(), 0);
    assert_eq!(header.rpi_quantity.to_bits(), 0);
    let pair = state.latest.unwrap();
    assert_eq!(pair[0].value.map(f64::to_bits), Some(0));
    assert_eq!(pair[0].identity.formula, FormulaId::RpiExecutedQuantityV1);
    assert_eq!(pair[1].identity.formula, FormulaId::RpiExecutedShareV1);
    assert_eq!(pair[1].value, None);
    assert!(
        pair[1]
            .limitations
            .contains(LimitationCode::ZeroDenominator)
    );
    let mut buffer = [0; legacy::LegacyRpiShellState::MAX_BYTES];
    let n = put(EncodeRequest {
        state: &state,
        settings: &settings,
        cut,
        buffer: &mut buffer,
    })
    .unwrap();
    assert_eq!(&buffer[..n], OLD);
    assert!(matches!(
        RpiShellState::try_from(DecodeRequest {
            bytes: OLD,
            settings: &settings,
            cut
        }),
        Err(CodecError::Invalid(
            "unsupported legacy RPI arithmetic restoration"
        ))
    ));
}
#[test]
fn legacy_read_preserves_old_validation_and_rejects_foreign_settings() {
    let settings = settings(1);
    let cut = settings
        .candidate()
        .operation_profile()
        .policy
        .fast_window_us
        * 2;
    let DecodedRpiState::Legacy(mut state) = decode_versioned(DecodeRequest {
        bytes: OLD,
        settings: &settings,
        cut,
    })
    .unwrap() else {
        panic!("expected legacy");
    };
    state.latest.as_mut().unwrap()[1].value = Some(2.0);
    let mut buffer = [0; legacy::LegacyRpiShellState::MAX_BYTES];
    let n = put(EncodeRequest {
        state: &state,
        settings: &settings,
        cut,
        buffer: &mut buffer,
    })
    .unwrap();
    assert!(
        decode_versioned(DecodeRequest {
            bytes: &buffer[..n],
            settings: &settings,
            cut
        })
        .is_err()
    );
    let foreign = self::settings(2);
    assert!(
        decode_versioned(DecodeRequest {
            bytes: OLD,
            settings: &foreign,
            cut
        })
        .is_err()
    );
}

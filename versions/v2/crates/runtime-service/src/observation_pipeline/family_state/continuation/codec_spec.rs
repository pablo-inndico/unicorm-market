use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn state(s: &v2_runtime_core::SharedSettingsSnapshot) -> FamilyContinuationState {
    let rows = crate::observation_pipeline::family_state::initial_families(s);
    FamilyContinuationState::try_from((rows.as_slice(), s, 100)).unwrap()
}
#[test]
fn complete_family_bytes_preserve_ordered_limitations_and_all_raw_counters() {
    let s = settings();
    let mut value = state(&s);
    for row in &mut value.rows {
        row.observed = u64::MAX;
        row.lost = u64::MAX;
        row.telemetry.coalesced = 7;
        row.telemetry.processing_latency_max_us = 19;
        row.limitations_len = LimitationCode::ALL.len();
        for (slot, code) in row
            .limitations
            .iter_mut()
            .zip(LimitationCode::ALL.into_iter().rev())
        {
            *slot = Some(code);
        }
    }
    let mut bytes = [0; FamilyContinuationState::MAX_BYTES];
    assert_eq!(bytes.len(), 5784);
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    let (decoded, allocations) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            FamilyContinuationState::try_from(DecodeRequest {
                bytes: &bytes[..n],
                settings: &s,
                cut: 100,
            })
        });
    let decoded = decoded.unwrap();
    assert_eq!(allocations, 0);
    assert_eq!(decoded, value);
    assert!(std::sync::Arc::ptr_eq(&decoded.settings, &s));
    let mut again = [0; FamilyContinuationState::MAX_BYTES];
    let m = usize::try_from(EncodeRequest {
        state: &decoded,
        settings: &s,
        cut: 100,
        buffer: &mut again,
    })
    .unwrap();
    assert_eq!(&bytes[..n], &again[..m]);
    assert!(n <= v2_market_dataset::continuation::CandidateWriter::MAX_STATE_PAYLOAD_BYTES);
}
#[test]
fn independent_raw_row_fixture_covers_every_telemetry_field() {
    let s = settings();
    let mut row = state(&s).rows[0];
    row.generation = 11;
    row.last_sequence = 12;
    row.observed = 13;
    row.lost = 14;
    row.last_receive_time_us = 15;
    row.availability = ObservationAvailability::Unavailable;
    row.telemetry = FamilyRuntimeTelemetry {
        queue_capacity: 101,
        queue_depth: 102,
        queue_high_water: 103,
        loss_boundaries: 104,
        lineage_overflow: 105,
        coalesced: 106,
        freshness_us: 107,
        observed_cadence_us: Some(108),
        recoveries: 109,
        queue_age_us: 110,
        queue_age_max_us: 111,
        processing_latency_us: 112,
        processing_latency_max_us: 113,
        fair_service_turns: 114,
        recorder_queue_capacity: 115,
        recorder_queue_depth: 116,
        recorder_queue_high_water: 117,
        recorder_drops: 118,
        recorder_segments: 119,
        recorder_records: 120,
        recorder_available: true,
    };
    let mut bytes = [0; FamilyRow::MAX_BYTES];
    let n = put(EncodeRequest {
        state: &row,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    let mut expected = vec![1, 0, 0, 0];
    for v in 11u64..=15 {
        expected.extend(v.to_le_bytes());
    }
    expected.push(5);
    expected.extend(0u64.to_le_bytes());
    expected.extend([0; 64]);
    for v in 101u64..=107 {
        expected.extend(v.to_le_bytes());
    }
    expected.push(1);
    expected.extend(108u64.to_le_bytes());
    for v in 109u64..=120 {
        expected.extend(v.to_le_bytes());
    }
    expected.push(1);
    assert_eq!(&bytes[..n], expected);
    assert_eq!(n, 279);
}
#[test]
fn invalid_nested_settings_and_raw_layout_are_not_normalized() {
    let s = settings();
    let value = state(&s);
    let equal = std::sync::Arc::new((*s).clone());
    let mut bytes = [0; FamilyContinuationState::MAX_BYTES];
    assert_eq!(
        usize::try_from(EncodeRequest {
            state: &value,
            settings: &equal,
            cut: 100,
            buffer: &mut bytes
        }),
        Err(CodecError::Settings)
    );
    let mut invalid = value.clone();
    invalid.rows[0].limitations_len = 1;
    assert!(
        usize::try_from(EncodeRequest {
            state: &invalid,
            settings: &s,
            cut: 100,
            buffer: &mut bytes
        })
        .is_err()
    );
    let n = usize::try_from(EncodeRequest {
        state: &value,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    for i in 0..n {
        assert!(
            FamilyContinuationState::try_from(DecodeRequest {
                bytes: &bytes[..i],
                settings: &s,
                cut: 100
            })
            .is_err(),
            "truncated at {i}"
        );
    }
    bytes[n] = 0;
    assert!(
        FamilyContinuationState::try_from(DecodeRequest {
            bytes: &bytes[..n + 1],
            settings: &s,
            cut: 100
        })
        .is_err()
    );
}

#[test]
fn restored_raw_families_apply_the_same_next_generation_and_rejection() {
    use super::super::FamilyRestoreRequest;
    use crate::observation_pipeline::{
        family_state::apply_family_state, mapper::ObservationWorkItem,
        open_interest_audit::CaptureBinding,
    };
    use v2_market_observation::*;
    let s = settings();
    let original = state(&s);
    let mut bytes = [0; FamilyContinuationState::MAX_BYTES];
    let n = usize::try_from(EncodeRequest {
        state: &original,
        settings: &s,
        cut: 100,
        buffer: &mut bytes,
    })
    .unwrap();
    let decoded = FamilyContinuationState::try_from(DecodeRequest {
        bytes: &bytes[..n],
        settings: &s,
        cut: 100,
    })
    .unwrap();
    let mut a = Vec::<FamilySnapshot>::try_from(FamilyRestoreRequest {
        state: original,
        settings: &s,
        cut: 100,
    })
    .unwrap();
    let mut b = Vec::<FamilySnapshot>::try_from(FamilyRestoreRequest {
        state: decoded,
        settings: &s,
        cut: 100,
    })
    .unwrap();
    for (generation, n) in [(1, 1), (2, 2), (1, 3)] {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::FuturesPublicTrade,
            IdentityProvenance::PayloadVerified,
            generation,
            s.revision(),
            s.fingerprint(),
        );
        let item = ObservationWorkItem {
            point: Default::default(),
            observation: Observation::new(
                ObservationHeader::new(
                    DataClass::DirectMarketEvent,
                    ObservationFamily::ExecutedTrade,
                    ProviderSampleIdentity::new(source, n, n, n).unwrap(),
                    [],
                ),
                ObservationPayload::ExecutedTrade {
                    side: TradeSide::Buy,
                    price: 100.0,
                    total_quantity: 1.0,
                },
            ),
            settings: s.clone(),
            admitted_at_us: 0,
            capture_binding: CaptureBinding::unbound(),
        };
        assert_eq!(
            apply_family_state(&mut a, &item, &s),
            apply_family_state(&mut b, &item, &s)
        );
        assert_eq!(a, b);
    }
}

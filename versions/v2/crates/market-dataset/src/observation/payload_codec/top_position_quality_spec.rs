use super::*;
use crate::ObservationRecord;
use crate::observation::{
    cursor::RecordCursor,
    reader::record_order_for_test,
    record::{decode_segment, encode_segment},
    replay::{CausalReplayItem, order_for_test},
};
use v2_market_observation::{positioning::top_position::TopTraderPositionRatioDetails, *};
const RAW: &[u8] = &[
    19, 1, 1, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 1, 7, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0,
    0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0,
];
fn value() -> TopTraderPositionQuality {
    TopTraderPositionQuality {
        assessment_sequence: 2,
        assessed_at_us: 3,
        kind: TopTraderPositionQualityKind::ProviderNotReported,
        request_sequence: Some(7),
        request_started_us: Some(1),
        received_at_us: Some(2),
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    }
}
fn item(q: TopTraderPositionQuality) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::RouteConfigured,
        3,
        7,
        0,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, q.assessed_at_us, q.assessed_at_us).unwrap(),
            q.limitations().iter(),
        ),
        ObservationPayload::TopTraderPositionQuality(q),
    )
}
#[test]
fn literal_tag19_round_trip_has_explicit_absence_and_no_market_metrics() {
    let mut bytes = Vec::new();
    encode(&mut bytes, value());
    assert_eq!(bytes, RAW);
    let row = ObservationRecord::from(item(value()));
    let encoded = encode_segment(std::slice::from_ref(&row)).unwrap();
    assert_eq!(decode_segment(&encoded).unwrap(), vec![row]);
    let mut cursor = RecordCursor::new(&RAW[1..]);
    assert_eq!(decode(&mut cursor).unwrap(), value());
    assert_eq!(cursor.remaining(), 0);
}
#[test]
fn typed_quality_preserves_nonzero_backoff_and_unbound_request_identity() {
    let q = TopTraderPositionQuality {
        kind: TopTraderPositionQualityKind::SamplerRateLimited,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        sampler_reason: Some(SampledSourceReason::RateLimited),
        telemetry: Some(TopTraderPositionSamplerTelemetry {
            last_request_sequence: 7,
            requests: 7,
            rate_limits: 1,
            queue_capacity: 32,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 60_000_000,
        }),
        ..value()
    };
    let row: ObservationRecord = item(q).into();
    assert_eq!(
        decode_segment(&encode_segment(std::slice::from_ref(&row)).unwrap()).unwrap(),
        vec![row]
    );
}
#[test]
fn malformed_version_kind_option_flags_hidden_absent_values_and_headers_fail_closed() {
    let raw = RAW.to_vec();
    for (index, byte) in [(1, 2), (2, 255), (19, 2), (47, 1), (64, 2)] {
        let mut bad = raw.clone();
        bad[index] = byte;
        let mut cursor = RecordCursor::new(&bad[1..]);
        assert!(decode(&mut cursor).is_err(), "byte{index}");
    }
    for end in 1..raw.len() {
        let mut cursor = RecordCursor::new(&raw[1..end]);
        assert!(decode(&mut cursor).is_err(), "end{end}");
    }
    for case in 0..4 {
        let mut invalid = item(value());
        match case {
            0 => invalid.header.sample.provider_sequence = 7,
            1 => invalid.header.sample.source.provenance = IdentityProvenance::PayloadVerified,
            2 => invalid.header.limitations = LimitationSet::default(),
            _ => invalid.header.data_class = DataClass::ProviderAggregateSample,
        };
        assert!(encode_segment(&[invalid.into()]).is_err());
    }
}
#[test]
fn namespaces_rank_equal_key_facts_before_assessments_independently_of_counter_magnitude() {
    for (request, assessment) in [(1, 100), (100, 1)] {
        let mut q = value();
        q.assessment_sequence = assessment;
        q.assessed_at_us = 3_000_000;
        let quality = ObservationRecord::from(item(q));
        let mut fact = item(q);
        fact.header.data_class = DataClass::ProviderAggregateSample;
        fact.header.sample.source.provenance = IdentityProvenance::PayloadVerified;
        fact.header.limitations = LimitationSet::default();
        fact.payload =
            ObservationPayload::TopTraderPositionRatioDetails(TopTraderPositionRatioDetails {
                long_short_ratio: 2.5,
                long_position_fraction: 0.2,
                short_position_fraction: 0.4,
                period_us: 300_000_000,
                period_end_us: 3_000_000,
                request_started_us: 2_000_000,
                request_sequence: request,
            });
        let fact = ObservationRecord::from(fact);
        assert_eq!(fact.ordering_ordinal(), request);
        assert_eq!(quality.ordering_ordinal(), assessment);
        assert!(record_order_for_test(&fact) < record_order_for_test(&quality));
        assert!(
            order_for_test(&CausalReplayItem::Observation(fact.clone()))
                < order_for_test(&CausalReplayItem::Observation(quality.clone()))
        );
        assert!(fact.namespaced_causal_order() < quality.namespaced_causal_order());
    }
}
#[test]
fn existing_nonquality_keys_and_bytes_are_unchanged_and_foreign_context_is_refused() {
    let mut q = value();
    q.kind = TopTraderPositionQualityKind::PolicyUpgradeRequired;
    q.request_sequence = None;
    q.request_started_us = None;
    q.received_at_us = None;
    let row = ObservationRecord::from(item(q));
    let mut with = row.clone();
    with.reference = Some(Box::new(crate::ReferenceRecordContext::new(
        ReferenceAdmission::new(4, 1).unwrap(),
        900_000_000,
        20,
    )));
    assert!(encode_segment(&[with]).is_err());
    let mut a = item(q);
    a.header.data_class = DataClass::DirectMarketEvent;
    a.header.family = ObservationFamily::ExecutedTrade;
    a.header.sample.source.route = SourceRoute::FuturesPublicTrade;
    a.header.sample.source.provenance = IdentityProvenance::PayloadVerified;
    a.header.sample.provider_sequence = 5;
    a.header.limitations = LimitationSet::default();
    a.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: 100.0,
        total_quantity: 0.1,
    };
    let a = ObservationRecord::from(a);
    assert_eq!(a.ordering_key(), (0, 5));
    let bytes = encode_segment(std::slice::from_ref(&a)).unwrap();
    assert_eq!(
        encode_segment(&decode_segment(&bytes).unwrap()).unwrap(),
        bytes
    );
}

fn starting_with_no_requests() -> TopTraderPositionQuality {
    TopTraderPositionQuality {
        kind: TopTraderPositionQualityKind::Starting,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        telemetry: Some(TopTraderPositionSamplerTelemetry {
            last_request_sequence: 0,
            requests: 0,
            rate_limits: 0,
            queue_capacity: 32,
            queue_depth: 0,
            queue_high_water: 0,
            dropped_outputs: 0,
            backoff_us: 0,
        }),
        ..value()
    }
}
#[test]
fn complete_record_rejects_outputs_and_request_dependent_errors_before_any_request() {
    let valid = starting_with_no_requests();
    assert!(encode_segment(&[item(valid).into()]).is_ok());
    let mut output = valid;
    output.telemetry.as_mut().unwrap().queue_depth = 1;
    output.telemetry.as_mut().unwrap().queue_high_water = 1;
    assert!(encode_segment(&[item(output).into()]).is_err());
    let invalid = TopTraderPositionQuality {
        kind: TopTraderPositionQualityKind::SamplerUnavailable,
        sampler_reason: Some(SampledSourceReason::Dns),
        ..valid
    };
    assert!(encode_segment(&[item(invalid).into()]).is_err());
}
#[test]
fn mutated_wire_rejects_impossible_output_and_unavailable_histories() {
    let encoded = encode_segment(&[item(starting_with_no_requests()).into()]).unwrap();
    const TAG: usize = 87;
    assert_eq!(&encoded[TAG..TAG + 3], &[19, 1, 16]);
    let mut output = encoded.clone();
    output[TAG + 97..TAG + 105].copy_from_slice(&1_u64.to_le_bytes());
    output[TAG + 105..TAG + 113].copy_from_slice(&1_u64.to_le_bytes());
    assert!(decode_segment(&output).is_err());
    let mut failed = encoded;
    failed[TAG + 2] = TopTraderPositionQualityKind::SamplerUnavailable.code();
    failed[TAG + 63] = SampledSourceReason::Dns.code();
    assert!(decode_segment(&failed).is_err());
}

#[test]
fn missing_and_rejected_access_wire_preserves_value_free_original_identity() {
    for kind in [
        TopTraderPositionQualityKind::MissingCredential,
        TopTraderPositionQualityKind::AccessRejected,
    ] {
        let q = TopTraderPositionQuality {
            kind,
            request_sequence: (kind == TopTraderPositionQualityKind::AccessRejected).then_some(7),
            request_started_us: None,
            received_at_us: None,
            period_end_us: None,
            ..value()
        };
        assert!(q.is_valid());
        let mut bytes = Vec::new();
        encode(&mut bytes, q);
        assert_eq!(
            bytes.len(),
            65,
            "credential quality must encode the canonical value-free body"
        );
        assert_eq!(&bytes[..3], &[19, 1, kind.code()]);
        assert_eq!(bytes[19], u8::from(q.request_sequence.is_some()));
        assert!(
            bytes[28..55].iter().all(|byte| *byte == 0),
            "unobserved transport clocks stay canonically absent"
        );
        let mut cursor = RecordCursor::new(&bytes[1..]);
        assert_eq!(decode(&mut cursor).unwrap(), q);
        let row: ObservationRecord = item(q).into();
        let encoded = encode_segment(std::slice::from_ref(&row)).unwrap();
        assert_eq!(decode_segment(&encoded).unwrap(), [row]);
    }
}

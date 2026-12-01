use super::*;
use crate::observation::{ObservationRecord, decode_segment, encode_segment};
use v2_market_observation::*;

pub(super) fn point_row() -> ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::MarkPrice,
        IdentityProvenance::PayloadVerified,
        7,
        11,
        13,
    );
    ObservationRecord::from(Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            ProviderSampleIdentity::new(source, 17, 100, 105).unwrap(),
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: Some(99.0),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: Some(900),
        },
    ))
}

pub(super) fn point_context() -> RecordedInputContext {
    RecordedInputContext {
        recorded_at_us: 110,
        point: Some(PointInputProvenance {
            producer: PointProducerKind::StreamingMark,
            gap_revision: Some(7),
            scope_gap_revision: Some(4),
            time_basis: PointTimeBasis::Provider,
        }),
        rpi: None,
        quality_application: None,
    }
}

#[test]
fn optional_context_roundtrips_mixed_rows_without_mutating_original_identity_or_clocks() {
    let old = point_row();
    let new = old.clone().with_input_context(point_context());
    let rows = [old.clone(), new.clone()];
    let bytes = encode_segment(&rows).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), rows);
    let old_bytes = encode_segment(std::slice::from_ref(&old)).unwrap();
    assert_eq!(
        u32::from_le_bytes(old_bytes[12..16].try_into().unwrap()),
        OBSERVATION_SCHEMA_VERSION
    );
    assert_eq!(new.observation, old.observation);
    assert_eq!(new.input_context.as_ref().unwrap().recorded_at_us, 110);
    assert_eq!(new.observation.header.sample.receive_time_us, 105);
}

#[test]
fn unknown_unbound_and_wrong_role_provenance_cannot_be_encoded_as_native_evidence() {
    let row = point_row();
    for mode in 0..4 {
        let mut context = point_context();
        match mode {
            0 => context.recorded_at_us = 0,
            1 => context.point.as_mut().unwrap().producer = PointProducerKind::Unbound,
            2 => context.point.as_mut().unwrap().producer = PointProducerKind::CurrentOpenInterest,
            _ => context.quality_application = Some(RecordedQualityApplication::Applied),
        }
        assert!(
            encode_segment(&[row.clone().with_input_context(context)]).is_err(),
            "mode={mode}"
        );
    }
}

#[test]
fn recording_time_is_not_substituted_for_a_future_receive_clock() {
    let mut context = point_context();
    context.recorded_at_us = 99;
    let row = point_row().with_input_context(context);
    let decoded = decode_segment(&encode_segment(std::slice::from_ref(&row)).unwrap()).unwrap();
    assert_eq!(
        decoded[0], row,
        "clock skew is preserved for qualification, never repaired"
    );
}

#[test]
fn encoded_length_includes_the_entire_optional_envelope() {
    let old = point_row();
    let new = old.clone().with_input_context(point_context());
    let plain = encode_segment(&[old]).unwrap();
    let envelope = encode_segment(std::slice::from_ref(&new)).unwrap();
    assert!(envelope.len() > plain.len());
    assert_eq!(
        crate::observation::record::encoded_record_len(&new).unwrap(),
        envelope.len() - 8
    );
}

#[test]
fn explicit_replay_cut_includes_actual_recording_time_without_rewriting_receive() {
    let item =
        crate::CausalReplayItem::Observation(point_row().with_input_context(point_context()));
    let audit = crate::observation::HistoricalReplayAudit::default();
    let error = crate::observation::replay::assessment::resolve(
        std::slice::from_ref(&item),
        &audit,
        &[],
        Some(109),
    )
    .expect_err("recording evidence belongs after this cut");
    assert!(error.first_divergent_input.ends_with("input/recorded-at"));
    assert_eq!(
        crate::observation::replay::assessment::resolve(
            std::slice::from_ref(&item),
            &audit,
            &[],
            None
        )
        .unwrap(),
        110
    );
    assert_eq!(item.receive_time_us(), 105);
}

#[test]
fn present_native_zero_time_remains_provider_evidence() {
    let mut row = point_row();
    row.observation.header.sample.event_time_us = 0;
    let row = row.with_input_context(point_context());
    assert_eq!(
        decode_segment(&encode_segment(std::slice::from_ref(&row)).unwrap()).unwrap(),
        [row]
    );
}

#[test]
fn bound_point_context_rejects_zero_generation_and_foreign_oi_namespace() {
    let mut row = point_row();
    row.observation.header.sample.source.source_generation = 0;
    assert!(encode_segment(&[row.with_input_context(point_context())]).is_err());
    let mut row = point_row();
    row.observation.header.sample.source.market_family = MarketFamily::CoinM;
    row.observation.header.sample.source.route = SourceRoute::CurrentOpenInterest;
    row.observation.header.family = ObservationFamily::CurrentOpenInterest;
    row.observation.payload = ObservationPayload::CurrentOpenInterest {
        open_interest_base: 2.0,
        requested_cadence_us: 1_000_000,
        observed_cadence_us: None,
        rate_limited: false,
    };
    let mut context = point_context();
    context.point.as_mut().unwrap().producer = PointProducerKind::CurrentOpenInterest;
    assert!(encode_segment(&[row.with_input_context(context)]).is_err());
}

#[test]
fn historical_quality_cannot_claim_a_refusal_the_owner_never_performs() {
    let mut sample = point_row().observation.header.sample;
    sample.source.route = SourceRoute::HistoricalOpenInterest;
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity: sample,
        samples: 0,
        requests: 0,
        rate_limits: 0,
        failures: 1,
        queue_capacity: 0,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Unavailable,
        limitations: LimitationSet::from_codes([
            LimitationCode::DatasetOnly,
            LimitationCode::SourceStartFailed,
        ]),
    };
    assert!(quality.is_semantically_valid());
    let observation = Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            quality.family,
            sample,
            quality.limitations.iter(),
        ),
        ObservationPayload::OpenInterestSourceQuality(quality),
    );
    let row = ObservationRecord::with_open_interest(
        observation,
        [],
        crate::OpenInterestRecordContext {
            outcome: OpenInterestApplyOutcome::Ignored,
            freshness_us: 100,
            max_join_skew_us: 100,
            metric_window_us: 100,
            relative_inputs: None,
            marked_inputs: None,
        },
    );
    for application in [
        RecordedQualityApplication::Applied,
        RecordedQualityApplication::Refused,
    ] {
        let context = RecordedInputContext {
            recorded_at_us: 110,
            point: None,
            rpi: None,
            quality_application: Some(application),
        };
        let result = encode_segment(&[row.clone().with_input_context(context)]);
        assert_eq!(
            result.is_ok(),
            application == RecordedQualityApplication::Applied
        );
    }
}

#[test]
fn optional_input_context_adds_one_pointer_to_the_existing_record_layout() {
    #[allow(dead_code)]
    struct Before {
        observation: TypedObservation,
        metrics: Box<[MetricSnapshot]>,
        reference: Option<Box<crate::ReferenceRecordContext>>,
        open_interest: Option<Box<crate::OpenInterestRecordContext>>,
        liquidation: Option<Box<crate::LiquidationRecordContext>>,
        global_account_change: Option<Box<crate::GlobalAccountRecordContext>>,
        top_account_change: Option<Box<crate::TopTraderAccountRecordContext>>,
        top_position_change: Option<Box<crate::TopTraderPositionRecordContext>>,
    }
    assert_eq!(
        std::mem::size_of::<ObservationRecord>(),
        std::mem::size_of::<Before>() + std::mem::size_of::<usize>()
    );
}

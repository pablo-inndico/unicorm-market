use super::*;
use crate::{
    ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity, TypedObservation,
};

fn provider() -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::TopTraderPositionRatio,
        IdentityProvenance::PayloadVerified,
        3,
        7,
        0,
    );
    crate::Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::TopTraderPositionRatio,
            ProviderSampleIdentity::new(source, 0, 1_000_000, 3_000_000).unwrap(),
            [],
        ),
        ObservationPayload::TopTraderPositionRatioDetails(TopTraderPositionRatioDetails {
            long_short_ratio: -0.0,
            long_position_fraction: 0.2,
            short_position_fraction: 0.4,
            period_us: TOP_TRADER_POSITION_PERIOD_US,
            period_end_us: 1_000_000,
            request_started_us: 2_000_000,
            request_sequence: 7,
        }),
    )
}

#[test]
fn common_payload_projection_preserves_original_header_and_provider_bits() {
    let input = provider();
    assert!(crate::ReferenceFactBatch::from_observation(&input).is_none());
    assert_eq!(
        input.payload.family(),
        ObservationFamily::TopTraderPositionRatio
    );
    assert_eq!(
        input.payload.data_class(),
        DataClass::ProviderAggregateSample
    );
    let out = from_typed_observation(input).unwrap();
    assert_eq!(out.header, input.header);
    let TopTraderPositionInput::Provider(value) = out.payload else {
        panic!("provider input")
    };
    assert_eq!(value.long_short_ratio.to_bits(), (-0.0f64).to_bits());
    assert_eq!(
        (value.long_position_fraction, value.short_position_fraction),
        (0.2, 0.4)
    );
    assert_eq!(value.request_sequence, 7);
}

#[test]
fn common_quality_remains_value_free_and_has_strict_population_identity() {
    let mut input = provider();
    let q = quality::TopTraderPositionQuality {
        assessment_sequence: 2,
        assessed_at_us: 3_000_000,
        kind: quality::TopTraderPositionQualityKind::MissingCredential,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    };
    input.header.data_class = DataClass::QualityMetadata;
    input.header.sample.event_time_us = q.assessed_at_us;
    input.header.sample.source.provenance = IdentityProvenance::RouteConfigured;
    input.header.limitations = q.limitations();
    input.payload = ObservationPayload::TopTraderPositionQuality(q);
    assert!(crate::ReferenceFactBatch::from_observation(&input).is_none());
    let out = from_typed_observation(input).unwrap();
    assert_eq!(out.header, input.header);
    assert_eq!(out.payload, TopTraderPositionInput::Quality(q));
    assert_eq!(input.payload.data_class(), DataClass::QualityMetadata);
    for family in [
        ObservationFamily::GlobalAccountRatio,
        ObservationFamily::TopTraderAccountRatio,
    ] {
        input.header.family = family;
        assert!(from_typed_observation(input).is_none());
    }
}

#[test]
fn forged_header_or_foreign_population_never_enters_the_f2_owner_port() {
    for case in 0..5 {
        let mut input = provider();
        match case {
            0 => input.header.family = ObservationFamily::GlobalAccountRatio,
            1 => input.header.sample.source.route = SourceRoute::TopTraderAccountRatio,
            2 => input.header.data_class = DataClass::QualityMetadata,
            3 => input.header.family = ObservationFamily::TopTraderAccountRatio,
            _ => {
                input.payload = ObservationPayload::ExecutedTrade {
                    side: crate::TradeSide::Buy,
                    price: 100.0,
                    total_quantity: 1.0,
                }
            }
        }
        assert!(from_typed_observation(input).is_none());
    }
}

#[test]
fn append_only_variants_preserve_existing_shared_payload_layout() {
    assert_eq!(size_of::<ObservationPayload>(), 280);
    assert_eq!(size_of::<TypedObservation>(), 376);
}

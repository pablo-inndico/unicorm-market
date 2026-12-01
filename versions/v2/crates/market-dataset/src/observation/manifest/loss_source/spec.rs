use super::*;
use crate::observation::{ObservationLossCause, ObservationLossLineage};
use v2_market_observation::*;

fn observation(market: MarketFamily, rich: bool) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        market,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        7,
        11,
        13,
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, 17, 100, 105).unwrap(),
            [],
        ),
        if rich {
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.0,
                total_quantity: 2.0,
                non_rpi_quantity: Some(1.0),
            }
        } else {
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 100.0,
                total_quantity: 2.0,
            }
        },
    )
}

#[test]
fn actual_loss_retains_market_route_settings_and_payload_role() {
    for market in [MarketFamily::UsdM, MarketFamily::CoinM] {
        for rich in [false, true] {
            let input = observation(market, rich);
            let loss =
                ObservationLossLineage::from_observation(input, ObservationLossCause::IngressFull);
            assert_eq!(loss.lineage_schema_version, 3);
            let source = loss
                .source_scope
                .expect("actual source was available at the loss boundary");
            assert_eq!(source.source, input.header.sample.source);
            assert_eq!(
                source.kind,
                if rich {
                    RecordedInputKind::RichTrade
                } else {
                    RecordedInputKind::Ordinary
                }
            );
            assert_eq!(loss.receive_time_us, 105);
            loss.validate_for_family(ObservationFamily::ExecutedTrade)
                .unwrap();
            assert_eq!(
                serde_json::from_slice::<ObservationLossLineage>(
                    &serde_json::to_vec(&loss).unwrap()
                )
                .unwrap(),
                loss
            );
        }
    }
}

#[test]
fn old_loss_bytes_remain_exact_and_unknown_scope_stays_absent() {
    let loss = ObservationLossLineage::legacy(7, 17, 100, 105);
    assert_eq!(loss.source_scope, None);
    assert_eq!(
        serde_json::to_string(&loss).unwrap(),
        r#"{"lineage_schema_version":0,"cause_code":0,"source_generation":7,"provider_sequence":17,"event_time_us":100,"receive_time_us":105,"historical_tuple":null}"#
    );
}

#[test]
fn fixed_source_metadata_roundtrips_closed_codes_and_rejects_unknown_or_extra_fields() {
    let source =
        ObservationLossSource::from_observation(observation(MarketFamily::UsdM, true)).unwrap();
    assert!(
        !std::mem::needs_drop::<ObservationLossSource>(),
        "no owned source String on loss capture"
    );
    let value = serde_json::to_value(source).unwrap();
    assert_eq!(
        serde_json::from_value::<ObservationLossSource>(value.clone()).unwrap(),
        source
    );
    for mode in 0..3 {
        let mut value = value.clone();
        let values = value.as_array_mut().unwrap();
        match mode {
            0 => values[0] = serde_json::json!(999),
            1 => values[8] = serde_json::json!(99),
            _ => values.push(serde_json::json!(0)),
        };
        assert!(serde_json::from_value::<ObservationLossSource>(value).is_err());
    }
}

#[test]
fn route_only_loss_does_not_invent_a_rich_trade_payload_or_known_cause() {
    let input = observation(MarketFamily::UsdM, true);
    let scope = ObservationLossSource::route_only(input.header.sample.source).unwrap();
    assert_eq!(scope.kind, RecordedInputKind::RouteOnly);
    let loss = ObservationLossLineage::legacy(7, 17, 100, 105).with_source_scope(scope);
    assert_eq!(loss.cause_code, 0);
    loss.validate_for_family(ObservationFamily::ExecutedTrade)
        .unwrap();
    assert_eq!(loss.source_scope, Some(scope));
}

#[test]
fn quality_kind_cannot_claim_an_executed_trade_source() {
    let mut scope =
        ObservationLossSource::from_observation(observation(MarketFamily::UsdM, false)).unwrap();
    scope.kind = RecordedInputKind::Quality;
    let loss = ObservationLossLineage::legacy(7, 17, 100, 105).with_source_scope(scope);
    assert!(
        loss.validate_for_family(ObservationFamily::ExecutedTrade)
            .is_err()
    );
}

#[test]
fn new_historical_source_cannot_contradict_outer_period_time() {
    let mut scope =
        ObservationLossSource::from_observation(observation(MarketFamily::UsdM, false)).unwrap();
    scope.source.route = SourceRoute::HistoricalOpenInterest;
    let mut loss = ObservationLossLineage::legacy(7, 17, 100, 105).with_source_scope(scope);
    loss.historical_tuple = Some(Box::new(
        crate::observation::HistoricalOpenInterestLossTuple {
            pair: "BTCUSDT".into(),
            period: "5m".into(),
            period_end_us: 101,
            open_interest_bits: 1.0_f64.to_bits(),
            provider_value_bits: 2.0_f64.to_bits(),
            source_revision: 11,
            source_fingerprint: 13,
        },
    ));
    assert!(
        loss.validate_for_family(ObservationFamily::HistoricalOpenInterest)
            .is_err()
    );
    loss.lineage_schema_version = 2;
    loss.cause_code = 1;
    loss.source_scope = None;
    loss.validate_for_family(ObservationFamily::HistoricalOpenInterest)
        .unwrap();
}

#[test]
fn quality_loss_retains_real_source_and_cause_without_fabricating_a_market_tuple() {
    let mut sample = observation(MarketFamily::UsdM, false).header.sample;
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
    let input = Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            quality.family,
            sample,
            quality.limitations.iter(),
        ),
        ObservationPayload::OpenInterestSourceQuality(quality),
    );
    let loss = ObservationLossLineage::from_observation(input, ObservationLossCause::IngressFull);
    assert_eq!(loss.source_scope.unwrap().kind, RecordedInputKind::Quality);
    assert_eq!(loss.cause_code, 1);
    assert_eq!(loss.historical_tuple, None);
    loss.validate_for_family(ObservationFamily::HistoricalOpenInterest)
        .unwrap();
}

#[test]
fn quality_kind_requires_a_family_with_an_actual_quality_payload() {
    let mut scope =
        ObservationLossSource::from_observation(observation(MarketFamily::UsdM, false)).unwrap();
    scope.source.route = SourceRoute::MarkPrice;
    scope.kind = RecordedInputKind::Quality;
    let loss = ObservationLossLineage::legacy(7, 17, 100, 105).with_source_scope(scope);
    assert!(
        loss.validate_for_family(ObservationFamily::ReferencePrice)
            .is_err()
    );
}

#[test]
fn oi_quality_scope_requires_the_actual_positive_generation_usdm_role() {
    for family in [
        ObservationFamily::CurrentOpenInterest,
        ObservationFamily::HistoricalOpenInterest,
    ] {
        let mut scope =
            ObservationLossSource::from_observation(observation(MarketFamily::UsdM, false))
                .unwrap();
        scope.kind = RecordedInputKind::Quality;
        scope.source.route = if family == ObservationFamily::CurrentOpenInterest {
            SourceRoute::CurrentOpenInterest
        } else {
            SourceRoute::HistoricalOpenInterest
        };
        scope.source.provenance = if family == ObservationFamily::CurrentOpenInterest {
            IdentityProvenance::CompatibilityRoute
        } else {
            IdentityProvenance::PayloadVerified
        };
        ObservationLossLineage::legacy(7, 17, 100, 105)
            .with_source_scope(scope)
            .validate_for_family(family)
            .unwrap();
        for mode in 0..4 {
            let mut invalid = scope;
            match mode {
                0 => invalid.source.market_family = MarketFamily::CoinM,
                1 => invalid.source.market_family = MarketFamily::Spot,
                2 => invalid.source.source_generation = 0,
                _ => invalid.source.provenance = IdentityProvenance::RouteConfigured,
            }
            let loss =
                ObservationLossLineage::legacy(invalid.source.source_generation, 17, 100, 105)
                    .with_source_scope(invalid);
            assert!(
                loss.validate_for_family(family).is_err(),
                "family={family:?} mode={mode}"
            );
        }
    }
}

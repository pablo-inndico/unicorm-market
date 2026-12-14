use super::*;
use std::sync::Arc;
use v2_market_data_binance::liquidation::*;
use v2_market_data_binance::{
    AdapterPairIdentity, AggregateTradeCompanionDisposition, FuturesMarketFamily,
    ParsedFuturesEvent,
};
use v2_market_observation::{MarketFamily, ObservationPayload};
use v2_runtime_core::{
    AggressorSide, LiquidationEvent, SettingsCandidate, SettingsPort, SourceIdentity, SourceVenue,
};

pub(super) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.forced_liquidation_bridge = true;
    SettingsPort::new().apply(c).unwrap()
}
pub(super) fn envelope(s: &SharedSettingsSnapshot) -> ParsedFuturesEvent {
    let now = crate::now_us();
    let v = LiquidationCompanion {
        route: v2_market_data_binance::FuturesStreamRoute::Market,
        symbol: LiquidationSymbol::new("BTCUSDT").unwrap(),
        pair: AdapterPairIdentity::new("BTCUSDT").unwrap(),
        market_family: FuturesMarketFamily::UsdM,
        quantity_unit: AdapterUnit::BaseAsset,
        payload_identity_missing: true,
        side: LiquidationSide::Sell,
        status: LiquidationStatus::PartiallyFilled,
        order_price: 100.0,
        average_price: 98.5,
        original_quantity: 3.0,
        last_filled_quantity: 0.25,
        filled_quantity: 1.0,
        event_time_us: now - 1,
        trade_time_us: now - 2,
        receive_time_us: now,
        source_generation: 3,
        source_revision: s.revision(),
        source_fingerprint: s.fingerprint(),
    };
    ParsedFuturesEvent {
        source_time: None,
        mark: None,
        event: MarketEvent::Liquidation(LiquidationEvent {
            source: SourceIdentity {
                venue: SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".to_owned(),
                sequence: now - 2,
                event_time_us: now - 2,
                receive_time_us: now,
                source_revision: s.revision(),
                source_fingerprint: s.fingerprint(),
            },
            side: AggressorSide::Sell,
            price: 100.0,
            original_quantity: 3.0,
            filled_quantity: 1.0,
            partial_coverage: true,
        }),
        companion: AggregateTradeCompanionDisposition::NotApplicable,
        liquidation: Some(Disposition::Available(v)),
    }
}
#[test]
fn normalized_details_preserve_raw_fields_unreported_sequence_and_full_arc() {
    let s = settings();
    let e = envelope(&s);
    let fact = map(&e.event, e.liquidation.unwrap(), &s).expect("normalized rich fact");
    assert_eq!(fact.header.sample.provider_sequence, 0);
    let ObservationPayload::ForcedLiquidationDetails(d) = fact.payload else {
        panic!("rich detail");
    };
    assert_eq!(
        (
            d.order_price,
            d.average_price,
            d.original_quantity,
            d.filled_quantity
        ),
        (100.0, 98.5, 3.0, 1.0)
    );
    let item = super::super::mapper::direct_work_item(fact, &s).unwrap();
    assert!(Arc::ptr_eq(&item.settings, &s));
    println!(
        "LIQUIDATION_DOMAIN=payload_bytes={};observation_bytes={};work_item_bytes={}",
        std::mem::size_of::<ObservationPayload>(),
        std::mem::size_of::<v2_market_observation::TypedObservation>(),
        std::mem::size_of_val(&item)
    );
}
#[test]
fn generic_direct_entry_cannot_admit_consistently_typed_coin_contracts() {
    let s = settings();
    let e = envelope(&s);
    let mut fact = map(&e.event, e.liquidation.unwrap(), &s).unwrap();
    fact.header.sample.source.market_family = MarketFamily::CoinM;
    let ObservationPayload::ForcedLiquidationDetails(ref mut d) = fact.payload else {
        unreachable!()
    };
    d.quantity_unit = v2_market_observation::liquidation::LiquidationQuantityUnit::Contracts;
    assert!(d.matches_header(&fact.header));
    assert!(super::super::mapper::direct_work_item(fact, &s).is_none());
}
#[test]
fn foreign_plan_and_contention_do_not_mutate_replacement_generation_or_losses() {
    let a = settings();
    let b = settings();
    assert!(!Arc::ptr_eq(&a, &b));
    let p = ObservationPipeline::new();
    ready(&p, &b);
    let e = envelope(&a);
    assert_eq!(
        p.try_publish_accepted_liquidation(&e.event, e.liquidation.unwrap(), &a),
        IngressOutcome::Unavailable
    );
    let current = p.active.read().unwrap();
    let ingress = &current.as_ref().unwrap().active.as_ref().unwrap().ingress;
    let before = ingress.snapshot();
    assert!(ingress.take_bound_losses().items.is_empty());
    drop(current);
    {
        let _held = p.active.write().unwrap();
        assert_eq!(
            p.try_publish_accepted_liquidation(&e.event, e.liquidation.unwrap(), &b),
            IngressOutcome::Unavailable
        );
    }
    let current = p.active.read().unwrap();
    let ingress = &current.as_ref().unwrap().active.as_ref().unwrap().ingress;
    assert_eq!(ingress.snapshot(), before);
    assert!(ingress.take_bound_losses().items.is_empty());
}

pub(super) fn ready(p: &ObservationPipeline, s: &SharedSettingsSnapshot) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !p.apply_settings(s.clone()) || !p.ordinary_ready_for_test(s) {
        assert!(
            std::time::Instant::now() < deadline,
            "ordinary activation did not become ready"
        );
        std::thread::yield_now();
    }
}

#[test]
fn unsupported_header_schema_cannot_enter_through_generic_direct_admission() {
    let s = settings();
    let e = envelope(&s);
    let fact = map(&e.event, e.liquidation.unwrap(), &s).unwrap();
    for version in [0, 2, u32::MAX] {
        let mut bad = fact;
        bad.header.schema_version = version;
        assert!(super::super::mapper::direct_work_item(bad, &s).is_none());
    }
}

#[test]
fn recorder_only_assessment_cannot_enter_market_ingress() {
    use v2_market_observation::{
        DataClass, IdentityProvenance, LimitationCode, Observation, ObservationFamily,
        ObservationHeader, PairIdentity, ProviderSampleIdentity, SourceIdentity as DomainSource,
        SourceRoute, VenueId,
    };
    let s = settings();
    let source = DomainSource::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        IdentityProvenance::RouteConfigured,
        999,
        s.revision(),
        s.fingerprint(),
    );
    let h = ObservationHeader::new(
        DataClass::QualityMetadata,
        ObservationFamily::ForcedLiquidation,
        ProviderSampleIdentity::new(source, 0, 0, 2001).unwrap(),
        [
            LimitationCode::PartialProviderCoverage,
            LimitationCode::ProviderNotReported,
        ],
    );
    let row = Observation::new(h, ObservationPayload::LiquidationAssessment { ordinal: 1 });
    assert!(
        mapper::direct_work_item(row, &s).is_none(),
        "local assessment must not advance source generation through ordinary ingress"
    );
}

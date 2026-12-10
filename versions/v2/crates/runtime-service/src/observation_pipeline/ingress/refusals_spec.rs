use super::*;
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings(leverage: f64) -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.leverage = leverage;
    c.observation_policy.executed_trade_bridge = true;
    c.observation_policy.reference_price_bridge = true;
    c.observation_policy.loss_lineage_capacity = 2;
    SettingsPort::new().apply(c).unwrap()
}
fn fact(s: &SharedSettingsSnapshot, generation: u64) -> TypedObservation {
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            ProviderSampleIdentity::new(
                SourceIdentity::new(
                    VenueId::Binance,
                    MarketFamily::UsdM,
                    PairIdentity::new("BTCUSDT").unwrap(),
                    SourceRoute::MarkPrice,
                    IdentityProvenance::CompatibilityRoute,
                    generation,
                    s.revision(),
                    s.fingerprint(),
                ),
                91,
                100,
                105,
            )
            .unwrap(),
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: None,
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        },
    )
}

#[test]
fn foreign_refusal_preserves_origin_without_advancing_any_authority() {
    let a = settings(1.0);
    let b = settings(2.0);
    let (ingress, mut receiver) = ObservationIngress::bounded(a.clone());
    let before = ingress.snapshot();
    let input = fact(&b, 900);
    let (_, allocations) =
        crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
            assert!(ingress.record_observation_refusal(input, &b));
        });
    assert_eq!(allocations, 0);
    let after = ingress.snapshot();
    assert_eq!(before.market, after.market);
    assert_eq!(before.point_currency, after.point_currency);
    assert_eq!(before.trade_currency, after.trade_currency);
    assert!(receiver.try_next().is_none());
    let telemetry =
        &ingress.partitions[usize::from(ObservationFamily::ReferencePrice.code() - 1)].telemetry;
    assert!(
        telemetry.admit_generation(1),
        "foreign epoch cannot reject current producer"
    );
    let row = telemetry.snapshot(ObservationFamily::ReferencePrice);
    assert_eq!(
        (
            row.generation,
            row.rejected_generation,
            row.drops,
            row.loss_boundaries
        ),
        (1, 900, 1, 1)
    );
    let losses = telemetry.losses.try_lock().unwrap();
    let stored = &losses[0];
    assert_eq!(stored.loss, mapper::loss_from_observation(&input));
    assert_eq!(
        stored.source_scope.unwrap().source,
        input.header.sample.source
    );
    assert!(
        stored.binding.id().is_none(),
        "foreign work must never acquire captureA"
    );
    assert!(Arc::ptr_eq(&ingress.settings, &a));
    assert_eq!(std::mem::size_of::<RefusalTelemetry>(), 32);
}

#[test]
fn refusal_capacity_overflow_and_close_remain_bounded_across_generation_resets() {
    let a = settings(1.0);
    let b = settings(2.0);
    let (ingress, _) = ObservationIngress::bounded(a);
    for generation in 10..14 {
        assert!(ingress.record_observation_refusal(fact(&b, generation), &b));
    }
    let telemetry =
        &ingress.partitions[usize::from(ObservationFamily::ReferencePrice.code() - 1)].telemetry;
    assert!(telemetry.admit_generation(1));
    assert!(telemetry.admit_generation(2));
    let row = telemetry.snapshot(ObservationFamily::ReferencePrice);
    assert_eq!(
        (row.drops, row.loss_boundaries, row.lineage_overflow),
        (4, 2, 2)
    );
    assert_eq!(telemetry.losses.try_lock().unwrap().len(), 2);
    assert!(ingress.take_bound_losses().items.is_empty());
    assert_eq!(
        telemetry.losses.try_lock().unwrap().len(),
        2,
        "unbound lineage cannot be upgraded"
    );
    ingress.close();
    assert!(!ingress.record_observation_refusal(fact(&b, 99), &b));
    assert_eq!(telemetry.snapshot(ObservationFamily::ReferencePrice), row);
}

#[test]
fn malformed_or_unrelated_origin_cannot_create_rejection_evidence() {
    let a = settings(1.0);
    let b = settings(2.0);
    let (ingress, _) = ObservationIngress::bounded(a.clone());
    let before = ingress.snapshot();
    assert!(!ingress.record_observation_refusal(fact(&b, 9), &a));
    let mut invalid = fact(&b, 9);
    invalid.header.family = ObservationFamily::ExecutedTrade;
    assert!(!ingress.record_observation_refusal(invalid, &b));
    assert_eq!(ingress.snapshot(), before);
}

#[test]
fn unsupported_coinm_refusal_retains_namespace_without_usdm_currency() {
    let s = settings(1.0);
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::CoinM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::RouteConfigured,
        7,
        s.revision(),
        s.fingerprint(),
    );
    let loss = ObservationIngressLoss {
        family: ObservationFamily::ExecutedTrade,
        source_generation: 7,
        provider_sequence: 5,
        event_time_us: 1000,
        receive_time_us: 2000,
    };
    let before = ingress.snapshot();
    assert!(ingress.record_refusal(loss, ObservationLossSource::route_only(source).unwrap(), &s));
    let after = ingress.snapshot();
    assert_eq!(before.market, after.market);
    assert_eq!(before.trade_currency, after.trade_currency);
    let telemetry = &ingress.partitions[0].telemetry;
    let losses = telemetry.losses.try_lock().unwrap();
    assert_eq!(losses[0].source_scope.unwrap().source, source);
    assert!(losses[0].binding.id().is_none());
}

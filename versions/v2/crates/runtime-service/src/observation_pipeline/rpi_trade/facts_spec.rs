use super::*;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress, ObservationIngressLoss},
    mapper,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.executed_trade_bridge = true;
    SettingsPort::new().apply(c).unwrap()
}
fn input(
    s: &SharedSettingsSnapshot,
    family: MarketFamily,
    rich: bool,
    compat: bool,
    epoch: u64,
    seq: u64,
    received: u64,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        family,
        PairIdentity::new("BTCUSDT").unwrap(),
        if family == MarketFamily::Spot {
            SourceRoute::SpotPublicTrade
        } else {
            SourceRoute::FuturesPublicTrade
        },
        if compat {
            IdentityProvenance::CompatibilityRoute
        } else {
            IdentityProvenance::PayloadVerified
        },
        epoch,
        s.revision(),
        s.fingerprint(),
    );
    let payload = if rich {
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 101.0,
            total_quantity: 2.0,
            non_rpi_quantity: Some(1.5),
        }
    } else {
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 101.0,
            total_quantity: 2.0,
        }
    };
    mapper::direct_work_item(
        Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, seq, received, received).unwrap(),
                [],
            ),
            payload,
        ),
        s,
    )
    .unwrap()
}
#[test]
fn all_eight_namespaces_keep_exact_provider_inputs_without_reconstructing_metrics() {
    let s = settings();
    let (mut facts, (ingress, mut receiver)) =
        (TradeFacts::new(&s), ObservationIngress::bounded(s.clone()));
    let shapes = [
        (MarketFamily::Spot, false, true, 1),
        (MarketFamily::Spot, false, false, 3),
        (MarketFamily::UsdM, false, true, 1),
        (MarketFamily::UsdM, false, false, 7),
        (MarketFamily::UsdM, true, false, 7),
        (MarketFamily::CoinM, false, true, 1),
        (MarketFamily::CoinM, false, false, 5),
        (MarketFamily::CoinM, true, false, 5),
    ];
    let now = crate::now_us();
    let mut expected = Vec::new();
    for (i, (family, rich, compat, epoch)) in shapes.into_iter().enumerate() {
        let item = input(&s, family, rich, compat, epoch, i as u64 + 1, now - 100);
        expected.push(item.observation);
        assert_eq!(ingress.try_publish(item), IngressOutcome::Accepted);
        assert!(facts.commit(&receiver.try_next().unwrap()));
    }
    let result = facts.snapshot(&ingress.snapshot(), now);
    assert_eq!(result.inputs.len(), 8);
    for (row, raw) in result.inputs.iter().zip(expected) {
        assert_eq!(row.fact.observation(), &raw);
        assert_eq!(row.quality.time_basis, PointTimeBasis::Unknown);
        assert_eq!(row.quality.age_us, Some(100));
        if raw.header.sample.source.market_family == MarketFamily::CoinM {
            assert_eq!(
                row.fact.quantity_unit(),
                TradeQuantityUnit::ProviderUnverified
            );
            assert!(
                row.quality
                    .limitations
                    .contains(LimitationCode::ProviderUnitNotExplicit)
            );
            assert_eq!(
                row.quality.availability,
                ObservationAvailability::Unavailable
            );
        }
    }
}
#[test]
fn foreign_arc_or_invalid_input_cannot_overwrite_committed_raw_fact() {
    let s = settings();
    let mut facts = TradeFacts::new(&s);
    let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
    let now = crate::now_us();
    let item = input(&s, MarketFamily::UsdM, true, false, 7, 1, now - 1);
    assert_eq!(ingress.try_publish(item), IngressOutcome::Accepted);
    let item = receiver.try_next().unwrap();
    assert!(facts.commit(&item));
    let before = facts.snapshot(&ingress.snapshot(), now);
    let mut foreign = item.clone();
    foreign.settings = Arc::new((*s).clone());
    assert!(!facts.commit(&foreign));
    let mut bad = item.clone();
    if let ObservationPayload::ExecutedTradeRpi { price, .. } = &mut bad.observation.payload {
        *price = f64::NAN;
    }
    assert!(!facts.commit(&bad));
    assert_eq!(facts.snapshot(&ingress.snapshot(), now), before);
}
#[test]
fn loss_staleness_and_clock_failure_change_quality_without_zeroing_provider_values() {
    let s = settings();
    let mut facts = TradeFacts::new(&s);
    let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
    let now = crate::now_us();
    let item = input(&s, MarketFamily::UsdM, true, false, 7, 1, now - 1);
    let raw = item.observation;
    assert_eq!(ingress.try_publish(item), IngressOutcome::Accepted);
    facts.commit(&receiver.try_next().unwrap());
    let stale = facts.snapshot(&ingress.snapshot(), now + s.candidate().stale_after_us + 1);
    assert_eq!(
        stale.inputs[0].quality.availability,
        ObservationAvailability::Stale
    );
    let future = facts.snapshot(&ingress.snapshot(), now - 2);
    assert!(future.inputs[0].quality.age_us.is_none());
    assert_eq!(
        future.inputs[0].quality.availability,
        ObservationAvailability::Unavailable
    );
    ingress.record_loss(ObservationIngressLoss {
        family: ObservationFamily::ExecutedTrade,
        source_generation: 7,
        provider_sequence: 2,
        event_time_us: now,
        receive_time_us: now,
    });
    let lost = facts.snapshot(&ingress.snapshot(), now);
    assert_eq!(lost.inputs[0].fact.observation(), &raw);
    assert_eq!(
        lost.inputs[0].quality.currency,
        PointCurrencyState::AdmissionGap
    );
    assert_eq!(
        lost.inputs[0].quality.availability,
        ObservationAvailability::Unavailable
    );
}
#[test]
fn cold_fact_inventory_is_empty_without_importing_a_metric_eligibility_witness() {
    let s = settings();
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    assert!(
        TradeFacts::new(&s)
            .snapshot(&ingress.snapshot(), crate::now_us())
            .inputs
            .is_empty()
    );
}

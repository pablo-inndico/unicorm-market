use super::*;
use crate::observation_pipeline::status::point_currency_spec::fixture::{Harness, source};
#[test]
fn verified_context_is_fixed_and_cannot_be_rebound() {
    let h = Harness::new();
    let item = h.item(true, 1, 1);
    let proof = VerifiedPointProducer {
        expected: item.observation,
        settings: &h.settings,
        kind: PointProducerKind::StreamingMark,
        role: PointRole::Mark,
        time_basis: PointTimeBasis::Unknown,
    };
    assert!(PointContext::bind_once(&h.ingress.point_currency, &item, proof).is_none());
    assert!(item.point.matches_item(&item));
    assert!(std::mem::size_of::<PointContext>() <= 512);
    eprintln!(
        "point_context_bytes={} work_item_bytes={} applied_point_bytes={}",
        std::mem::size_of::<PointContext>(),
        std::mem::size_of::<ObservationWorkItem>(),
        std::mem::size_of::<AppliedPoint>()
    );
}
#[test]
fn producer_settings_can_rebase_leverage_but_not_pair_or_cadence() {
    let h = Harness::new();
    let binding = source(&h.settings, 3);
    let mut candidate = h.settings.candidate().clone();
    candidate.leverage += 1.0;
    let next = v2_runtime_core::SettingsPort::new()
        .apply(candidate.clone())
        .unwrap();
    assert!(binding.matches_settings(&next));
    candidate.open_interest_poll_us += 1_000_000;
    candidate.open_interest_freshness_us = candidate
        .open_interest_freshness_us
        .max(candidate.open_interest_poll_us);
    let next = v2_runtime_core::SettingsPort::new()
        .apply(candidate)
        .unwrap();
    assert!(!binding.matches_settings(&next));
    assert!(Arc::ptr_eq(binding.created_with(), &h.settings));
}

#[test]
fn commit_rejects_cloned_context_with_changed_input_or_settings() {
    let h = Harness::new();
    let original = h.item(true, 1, 1);
    for part in 0..3 {
        let mut item = original.clone();
        match part {
            0 => item.observation.header.sample.provider_sequence += 1,
            1 => {
                if let v2_market_observation::ObservationPayload::ReferencePrice {
                    mark_price,
                    ..
                } = &mut item.observation.payload
                {
                    *mark_price += 1.0;
                }
            }
            _ => item.settings = Arc::new((*h.settings).clone()),
        }
        let point = AppliedPoint::committed(&item, 100.0);
        assert!(point.context.is_unbound());
    }
}

#[test]
fn associated_invalid_newer_mark_does_not_advance_control_frontiers() {
    let h = Harness::new();
    let event = v2_runtime_core::MarketEvent::MarkPrice(v2_runtime_core::MarkPriceEvent {
        symbol: h.settings.pair().as_str().into(),
        mark_price: -1.0,
        exchange_time_us: 1,
        received_time_us: 2,
    });
    let context = v2_market_data_binance::MarkPriceCompanion {
        market_family: v2_market_data_binance::FuturesMarketFamily::UsdM,
        route: v2_market_data_binance::FuturesStreamRoute::Market,
        symbol: v2_market_data_binance::AdapterPairIdentity::new(h.settings.pair().as_str())
            .unwrap(),
        pair: v2_market_data_binance::AdapterPairIdentity::new(h.settings.pair().as_str()).unwrap(),
        source_generation: 2,
        source_revision: h.settings.revision(),
        source_fingerprint: h.settings.fingerprint(),
        frame: v2_market_data_binance::MarkPriceFrame::from_event(&event).unwrap(),
    };
    let before = h.ingress.snapshot();
    assert!(mark_item(&h.ingress, &event, context, &h.settings).is_none());
    assert_eq!(h.ingress.snapshot(), before);
}

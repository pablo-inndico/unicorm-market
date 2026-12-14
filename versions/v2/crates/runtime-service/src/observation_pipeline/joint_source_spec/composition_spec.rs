//! Actual parser/canonical/owner/publication proofs for the remaining joint contract.
use super::fixture;
use crate::observation_pipeline::ingress::ObservationIngressLoss;
use v2_market_observation::{
    DataClass, ObservationAvailability as A, ObservationFamily as F, PointCurrencyState as C,
    PointTimeBasis,
};

#[test]
fn public_trade_snapshot_keeps_exact_committed_provider_fact_and_separate_quality() {
    let f = fixture::runtime();
    let time = fixture::time();
    let parsed = fixture::trade(&f.settings, 7, 1, time);
    let v2_market_data_binance::AggregateTradeCompanionDisposition::Available(raw) =
        parsed.companion
    else {
        panic!("real provider trade");
    };
    f.send(parsed);
    let held = fixture::wait_trade(&f, 7, 1);
    let rows = &held.public_trades.as_ref().unwrap().inputs;
    assert_eq!(rows.len(), 1);
    let raw_fact = *rows[0].fact.observation();
    assert_eq!(raw_fact.header.data_class, DataClass::DirectMarketEvent);
    assert_eq!(raw_fact.header.sample.source.source_generation, 7);
    assert_eq!(raw_fact.header.sample.receive_time_us, time);
    assert_eq!(raw_fact.header.sample.provider_sequence, raw.aggregate_id);
    assert!(
        matches!(raw_fact.payload, v2_market_observation::ObservationPayload::ExecutedTradeRpi {
        price, total_quantity, non_rpi_quantity, buyer_is_maker, ..
    } if price.to_bits()==raw.price.to_bits() && total_quantity.to_bits()==raw.total_quantity.to_bits()
        && non_rpi_quantity==raw.non_rpi_quantity && buyer_is_maker==raw.buyer_is_maker)
    );
    assert_eq!(rows[0].quality.data_class, DataClass::QualityMetadata);
    assert_eq!(rows[0].quality.currency, C::Current);
    assert_eq!(rows[0].quality.time_basis, PointTimeBasis::Unknown);
    assert!(rows[0].quality.age_us.is_some());
    let current = fixture::mark(&f, 8, time + 1_000);
    let input = &current.public_trades.as_ref().unwrap().inputs[0];
    assert_eq!(input.fact.observation(), &raw_fact);
    assert_eq!(input.quality.currency, C::EpochChanged);
    assert_eq!(input.quality.availability, A::Unavailable);
    assert_eq!(input.quality.known_transport_epoch, Some(8));
    assert_eq!(
        held.public_trades.as_ref().unwrap().inputs[0]
            .quality
            .currency,
        C::Current
    );
}

#[test]
fn disabled_trade_role_observes_transport_without_admitting_or_fabricating_trade_data() {
    let f = fixture::runtime_with_trade(false);
    let time = fixture::time();
    assert!(
        fixture::mark(&f, 7, time)
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    f.send(fixture::trade(&f.settings, 8, 1, time + 1_000));
    let current = fixture::wait(&f, |s| {
        s.market_transport
            .as_ref()
            .is_some_and(|v| v.usd_m.known_epoch == Some(8))
    });
    assert!(
        current
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none()
    );
    assert!(current.public_trades.as_ref().unwrap().inputs.is_empty());
    assert!(
        current
            .families
            .iter()
            .all(|r| r.family != F::ExecutedTrade || r.observed == 0)
    );
    assert_eq!(
        current.point_currency.as_ref().unwrap().mark.state,
        C::EpochChanged
    );
}

#[test]
fn pre_gap_packet_bound_after_loss_does_not_restore_mark_until_a_post_gap_packet_commits() {
    let f = fixture::runtime();
    let time = fixture::time();
    fixture::mark(&f, 7, time);
    let old_packet = crate::observation_pipeline::point_time_spec::fixture::mark_at(
        &f.settings,
        Some(time + 2_000),
        7,
        true,
        102,
        time + 2_000,
    );
    fixture::loss(
        &f,
        ObservationIngressLoss {
            family: F::ReferencePrice,
            source_generation: 7,
            provider_sequence: 99,
            event_time_us: time + 3_000,
            receive_time_us: time + 3_000,
        },
    );
    f.send(old_packet);
    let old = f.wait_mark(time + 2_000);
    assert_eq!(old.reference.unwrap().mark.unwrap().fact.price, 102.0);
    assert_eq!(
        old.point_currency.as_ref().unwrap().mark.state,
        C::BeforeGapBoundary
    );
    assert!(
        old.reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none()
    );
    let recovered = fixture::mark(&f, 7, time + 4_000);
    assert_eq!(
        recovered.point_currency.as_ref().unwrap().mark.state,
        C::Current
    );
    assert!(
        recovered
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    assert_eq!(
        old.point_currency.as_ref().unwrap().mark.state,
        C::BeforeGapBoundary
    );
}

#[test]
fn foreign_market_raw_fact_does_not_reset_the_usdm_metric_owner_or_invent_base_units() {
    let f = fixture::runtime();
    let time = fixture::time();
    f.send(fixture::trade(&f.settings, 7, 1, time));
    let held = fixture::wait_trade(&f, 7, 1);
    let metrics = held.metrics.clone();
    let mut raw = *held.public_trades.as_ref().unwrap().inputs[0]
        .fact
        .observation();
    raw.header.sample.source.market_family = v2_market_observation::MarketFamily::CoinM;
    raw.header.sample.source.source_generation = 100;
    raw.header.sample.receive_time_us += 1_000;
    raw.header.sample.event_time_us += 1_000;
    raw.header.sample.provider_sequence = 2;
    assert_eq!(
        f.pipeline.try_publish_direct(raw, &f.settings),
        crate::observation_pipeline::ingress::IngressOutcome::Accepted
    );
    let current = fixture::wait(&f, |s| {
        s.public_trades
            .as_ref()
            .is_some_and(|v| v.inputs.len() == 2)
    });
    assert_eq!(
        current.metrics, metrics,
        "a foreign market cannot reset USD-M flow"
    );
    let row = current
        .public_trades
        .as_ref()
        .unwrap()
        .inputs
        .iter()
        .find(|v| {
            v.fact.observation().header.sample.source.market_family
                == v2_market_observation::MarketFamily::CoinM
        })
        .unwrap();
    assert_eq!(row.fact.observation(), &raw);
    assert_eq!(
        row.fact.quantity_unit(),
        v2_market_observation::TradeQuantityUnit::ProviderUnverified
    );
    assert_eq!(row.quality.availability, A::Unavailable);
}

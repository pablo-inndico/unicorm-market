//! Functional original9.2 proof through actual owner units and run loop.
use super::super::state::OwnerPoint;
use super::service_cost_spec::fixture as owner_fixture;
use super::{OwnerState, ProcessingDisposition};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use v2_market_observation::{ObservationFamily as F, ObservationPayload};
#[path = "incremental_cadence_spec/fixture_spec.rs"]
mod fixture;

pub(in crate::observation_pipeline::owner) fn note_attempt() {
    fixture::note_attempt();
}

#[test]
fn failed_publication_consumes_the_existing_cadence_without_clearing_dirty() {
    fixture::run(|owner| {
        let anchor = Instant::now() - Duration::from_secs(1);
        owner.last_publish = anchor;
        let cache = owner.cache.clone();
        let attempts = owner.publication_attempts;
        cache.with_read_lock_for_test(|| owner.publish());
        assert!(owner.dirty, "failed publication must remain pending");
        assert_eq!(owner.publication_attempts, attempts + 1);
        assert!(
            cache.try_snapshot().is_none(),
            "failed write must not invent a cache commit"
        );
        assert!(
            owner.last_publish > anchor,
            "failed attempt did not consume its publication cadence"
        );
    });
}

#[test]
fn real_owner_burst_commits_one_reusable_snapshot_per_eligible_interval() {
    fixture::burst(false);
}
#[test]
fn busy_snapshot_observer_cannot_rebuild_on_each_input_or_stop_owned_processing() {
    fixture::burst(true);
}

#[test]
fn sampled_funding_updates_only_its_reference_fact_and_preserves_trade_oi_and_point_inputs() {
    fixture::run(|owner| {
        let base = fixture::seed(owner);
        owner.publish();
        let before = owner.cache.try_snapshot().unwrap();
        let rpi = owner.rpi_trade.metrics().to_vec();
        let coverage = owner.rpi_trade.coverage();
        let reference = owner.reference.snapshot().unwrap();
        let oi = before.open_interest.unwrap();
        let points = before.point_currency.clone();
        assert!(reference.mark.is_some() && oi.current.is_some());
        let item = fixture::item(
            owner,
            ObservationPayload::FundingPolicy {
                adjusted_rate_cap: 0.01,
                adjusted_rate_floor: -0.01,
                funding_interval_hours: 8,
            },
            1,
            base + 10,
        );
        fixture::apply(owner, item);
        owner.publish();
        let after = owner.cache.try_snapshot().unwrap();
        let updated = owner.reference.snapshot().unwrap();
        assert!(updated.funding_policy.is_some());
        assert_eq!(updated.mark, reference.mark);
        assert_eq!(updated.index, reference.index);
        assert_eq!(updated.perpetual_trade, reference.perpetual_trade);
        assert_eq!(owner.rpi_trade.metrics(), rpi);
        assert_eq!(owner.rpi_trade.coverage(), coverage);
        assert_eq!(after.open_interest.unwrap().current, oi.current);
        assert_eq!(
            after.open_interest.unwrap().relative_inputs,
            oi.relative_inputs
        );
        assert_eq!(after.open_interest.unwrap().marked_inputs, oi.marked_inputs);
        assert_eq!(after.point_currency, points);
        assert_eq!(
            before.reference.unwrap().funding_policy,
            None,
            "held snapshot is immutable"
        );
    });
}

#[test]
fn oi_updates_keep_reference_facts_and_trade_accumulators_unchanged() {
    fixture::run(|owner| {
        let base = fixture::seed(owner);
        let reference = owner.reference.snapshot();
        let rpi = owner.rpi_trade.metrics().to_vec();
        let item = fixture::item(
            owner,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: 15.0,
                requested_cadence_us: owner.settings.candidate().open_interest_poll_us,
                observed_cadence_us: Some(1),
                rate_limited: false,
            },
            3,
            base + 20,
        );
        fixture::apply(owner, item);
        owner.publish();
        assert_eq!(owner.reference.snapshot(), reference);
        assert_eq!(owner.rpi_trade.metrics(), rpi);
        let snapshot = owner.cache.try_snapshot().unwrap();
        assert_eq!(
            snapshot
                .open_interest
                .unwrap()
                .current
                .unwrap()
                .open_interest_base,
            15.0
        );
    });
}

#[test]
fn mark_updates_preserve_raw_oi_and_trade_data_while_advancing_its_own_fact() {
    fixture::run(|owner| {
        let base = fixture::seed(owner);
        owner.publish();
        let before = owner.cache.try_snapshot().unwrap();
        let rpi = owner.rpi_trade.metrics().to_vec();
        let reference = owner.reference.snapshot().unwrap();
        let mark = fixture::item(
            owner,
            ObservationPayload::ReferencePrice {
                mark_price: 103.0,
                index_price: Some(100.0),
                estimated_settle_price: None,
                funding_rate: None,
                next_funding_time_us: None,
            },
            2,
            base + 30,
        );
        fixture::apply(owner, mark);
        owner.publish();
        let after = owner.cache.try_snapshot().unwrap();
        let updated = owner.reference.snapshot().unwrap();
        assert_eq!(updated.mark.unwrap().fact.price, 103.0);
        assert_ne!(updated.mark, reference.mark);
        assert_eq!(updated.perpetual_trade, reference.perpetual_trade);
        assert_eq!(owner.rpi_trade.metrics(), rpi);
        assert_eq!(
            after.open_interest.unwrap().current,
            before.open_interest.unwrap().current
        );
        assert_eq!(before.reference.unwrap().mark.unwrap().fact.price, 101.0);
    });
}

#[test]
fn original_provider_bytes_are_not_needed_after_one_parse_for_owned_state_and_shared_views() {
    fixture::run(|owner| {
        let settings = owner.settings.clone();
        let time = crate::now_us() - 1_000;
        let raw = include_str!("../../../../../fixtures/binance/joint-source-trade.json.template")
            .replace(
                "@EVENT_MS@",
                &v2_runtime_core::micros_to_millis_floor(time).to_string(),
            )
            .replace("@SEQUENCE@", "1");
        let mut config = v2_market_data_binance::AdapterConfig::btcusdt_market();
        config.source_revision = settings.revision();
        config.source_fingerprint = settings.fingerprint();
        let parsed = v2_market_data_binance::parse_event_with_companion(
            &raw,
            time,
            &config,
            1,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &v2_market_data_binance::SourceProvenanceAuthority::new(
                settings.revision(),
                settings.fingerprint(),
            ),
        )
        .unwrap()
        .unwrap();
        let v2_market_data_binance::AggregateTradeCompanionDisposition::Available(value) =
            parsed.companion
        else {
            panic!("provider trade")
        };
        let input = crate::observation_pipeline::rpi_trade::map_aggregate_trade_companion(
            &value, &settings,
        )
        .unwrap();
        let expected = input.observation;
        drop(parsed);
        drop(raw);
        fixture::apply(owner, input);
        owner.publish();
        let a = owner.cache.try_snapshot().unwrap();
        let b = owner.cache.try_snapshot().unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(
            a.public_trades.as_ref().unwrap().inputs[0]
                .fact
                .observation(),
            &expected
        );
        assert_eq!(owner.rpi_trade.coverage().unwrap().retained_samples, 1);
        let quantity = a
            .metrics
            .iter()
            .find(|m| m.identity.metric == v2_market_observation::MetricId::RpiExecutedQuantity)
            .unwrap();
        let share = a
            .metrics
            .iter()
            .find(|m| m.identity.metric == v2_market_observation::MetricId::RpiExecutedShare)
            .unwrap();
        assert_eq!(quantity.value, Some(0.5));
        assert_eq!(share.value, Some(0.25));
        assert_eq!(
            owner
                .families
                .iter()
                .find(|r| r.family == F::ExecutedTrade)
                .unwrap()
                .observed,
            1
        );
    });
}

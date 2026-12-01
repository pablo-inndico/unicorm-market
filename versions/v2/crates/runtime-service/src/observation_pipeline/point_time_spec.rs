//! Native/fallback RED uses old public APIs, actual canonical dispatch and owners.
#[path = "point_time_spec/fixture_spec.rs"]
pub(super) mod fixture;
use v2_market_observation::PointTimeBasis;
#[test]
fn actual_parsed_native_mark_equal_to_receive_time_retains_provider_basis() {
    let snapshot = fixture::published(true);
    let quality = snapshot.point_currency.as_ref().unwrap();
    assert_eq!(
        quality.mark.time_basis,
        PointTimeBasis::Provider,
        "actual parsed E was lost after canonical acceptance"
    );
    assert_eq!(quality.index.time_basis, PointTimeBasis::Provider);
}
#[test]
fn actual_parsed_mark_without_native_time_retains_receive_fallback_basis() {
    let snapshot = fixture::published(false);
    let quality = snapshot.point_currency.as_ref().unwrap();
    assert_eq!(
        quality.mark.time_basis,
        PointTimeBasis::ReceiveFallback,
        "missing E fallback was lost after canonical acceptance"
    );
    assert_eq!(quality.index.time_basis, PointTimeBasis::ReceiveFallback);
}
#[test]
fn legacy_bound_point_without_original_parser_evidence_stays_unknown() {
    let mut h = crate::observation_pipeline::status::point_currency_spec::fixture::Harness::new();
    h.send(true, 1, 1);
    let snapshot = h.publish();
    let quality = snapshot.point_currency.as_ref().unwrap();
    assert_eq!(
        quality.mark.state,
        v2_market_observation::PointCurrencyState::Current
    );
    assert!(
        snapshot
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    assert_eq!(quality.mark.time_basis, PointTimeBasis::Unknown);
    assert_eq!(quality.index.time_basis, PointTimeBasis::Unknown);
}

use crate::observation_pipeline::ingress::IngressOutcome;
use crate::observation_pipeline::mark_transport_spec::fixture::Fixture;
use crate::observation_pipeline::status::point_currency_spec::fixture::Harness;
#[test]
fn original_oi_current_previous_and_selected_mark_bases_reach_actual_canonical_snapshots() {
    let f = Fixture::new();
    let time = fixture::time_base();
    f.send(fixture::mark_at(
        &f.settings,
        Some(time),
        3,
        true,
        101,
        time,
    ));
    f.wait_mark(time);
    let source = fixture::source(&f.settings, 7);
    fixture::send_oi(
        &f,
        &source,
        fixture::oi(&f.settings, true, 1, 10.0, time + 1_000),
    );
    fixture::wait_oi(&f, 1);
    fixture::send_oi(
        &f,
        &source,
        fixture::oi(&f.settings, false, 2, 12.0, time + 2_000),
    );
    let snapshot = fixture::wait_oi(&f, 2);
    let oi = snapshot.open_interest.unwrap();
    let quality = snapshot.point_currency.as_ref().unwrap();
    assert!((oi.relative_change.value.unwrap() - 0.2).abs() < 1e-12);
    assert_eq!(oi.marked_quote_amount.value, Some(1212.0));
    assert_eq!(
        quality.oi_current.time_basis,
        PointTimeBasis::ReceiveFallback
    );
    assert_eq!(quality.oi_previous.time_basis, PointTimeBasis::Provider);
    assert_eq!(quality.oi_mark.time_basis, PointTimeBasis::Provider);
    assert_eq!(quality.oi_mark.input, oi.marked_inputs.unwrap().mark);
    assert_eq!(
        quality.oi_previous.input,
        oi.relative_inputs.unwrap().previous
    );
}
#[test]
fn canonical_settings_rebasing_preserves_original_mark_and_oi_time_evidence() {
    let old = Fixture::new();
    let time = fixture::time_base();
    let mark = fixture::mark_at(&old.settings, Some(time), 3, true, 101, time);
    let oi = fixture::oi(&old.settings, true, 1, 10.0, time + 1_000);
    let source = fixture::source(&old.settings, 7);
    let mut candidate = old.settings.candidate().clone();
    candidate.leverage += 1.0;
    let port = v2_runtime_core::SettingsPort::new();
    let settings = port.apply(candidate).unwrap();
    assert_ne!(settings.fingerprint(), old.settings.fingerprint());
    let f = Fixture::from_settings(port, settings.clone());
    f.send(mark);
    let snapshot = f.wait_mark(time);
    assert_eq!(
        snapshot.point_currency.as_ref().unwrap().mark.time_basis,
        PointTimeBasis::Provider
    );
    assert_eq!(snapshot.settings_fingerprint, settings.fingerprint());
    fixture::send_oi(&f, &source, oi);
    let snapshot = fixture::wait_oi(&f, 1);
    assert_eq!(
        snapshot
            .point_currency
            .as_ref()
            .unwrap()
            .oi_current
            .time_basis,
        PointTimeBasis::Provider
    );
    assert_eq!(snapshot.settings_fingerprint, settings.fingerprint());
    assert_eq!(
        snapshot
            .open_interest
            .unwrap()
            .current
            .unwrap()
            .identity
            .source
            .source_generation,
        7
    );
}
#[test]
fn mismatched_mark_time_evidence_cannot_advance_observation_or_fabricate_loss() {
    let f = Fixture::new();
    let time = fixture::time_base();
    let mut parsed = fixture::mark_at(&f.settings, Some(time), 7, true, 101, time);
    if let v2_runtime_core::MarketEvent::ReferencePrice(value) = &mut parsed.event {
        value.mark_price = 102.0;
    }
    parsed.mark.as_mut().unwrap().frame =
        v2_market_data_binance::MarkPriceFrame::from_event(&parsed.event).unwrap();
    let before = f.ingress_status();
    let revision = f.revision();
    f.send(parsed);
    assert_eq!(f.revision(), revision + 1, "canonical data still accepted");
    assert_eq!(
        f.ingress_status(),
        before,
        "foreign clock proof cannot assert admission or loss lineage"
    );
}
#[test]
fn missing_timed_mark_evidence_cannot_advance_observation_or_fabricate_loss() {
    for native in [false, true] {
        let f = Fixture::new();
        let time = fixture::time_base();
        let mut parsed = fixture::mark_at(&f.settings, native.then_some(time), 7, true, 101, time);
        assert!(
            parsed.source_time.take().is_some(),
            "original parser supplied proof"
        );
        let control = || {
            let plan = f.pipeline.active.read().unwrap();
            plan.as_ref()
                .unwrap()
                .active
                .as_ref()
                .unwrap()
                .ingress
                .snapshot()
                .point_currency
                .unwrap()
        };
        let before_control = control();
        let before = f.ingress_status();
        let revision = f.revision();
        f.send(parsed);
        assert_eq!(f.revision(), revision + 1, "canonical data still accepted");
        assert_eq!(
            f.ingress_status(),
            before,
            "missing timed proof cannot assert admission, counters or loss lineage"
        );
        assert_eq!(
            control(),
            before_control,
            "point epoch/gap controls changed"
        );
    }
}
#[test]
fn retained_index_basis_is_not_replaced_by_a_later_mark_only_clock() {
    let mut h = Harness::new();
    let time = fixture::time_base();
    let first = fixture::mark_work(&h.ingress, &h.settings, None, true, 101, time);
    assert_eq!(h.ingress.try_publish(first), IngressOutcome::Accepted);
    h.receive();
    let later = fixture::mark_work(
        &h.ingress,
        &h.settings,
        Some(time + 1_000),
        false,
        102,
        time + 1_000,
    );
    assert_eq!(h.ingress.try_publish(later), IngressOutcome::Accepted);
    h.receive();
    let snapshot = h.publish();
    let quality = snapshot.point_currency.as_ref().unwrap();
    let reference = snapshot.reference.unwrap();
    assert_eq!(quality.mark.time_basis, PointTimeBasis::Provider);
    assert_eq!(quality.index.time_basis, PointTimeBasis::ReceiveFallback);
    assert_eq!(
        quality.index.input,
        reference.index.map(|v| v.fact.identity)
    );
    assert_ne!(quality.mark.input, quality.index.input);
    assert!(
        reference.mark_index_premium.metric.value.is_none(),
        "existing different-input join gate remains"
    );
}
#[test]
fn oi_selected_mark_quality_is_independent_from_reference_latest_mark() {
    let mut h = Harness::new();
    let time = fixture::time_base();
    let first = fixture::mark_work(&h.ingress, &h.settings, None, true, 101, time);
    assert_eq!(h.ingress.try_publish(first), IngressOutcome::Accepted);
    h.receive();
    let replacement =
        fixture::mark_work(&h.ingress, &h.settings, Some(time), true, 102, time + 1_000);
    assert_eq!(h.ingress.try_publish(replacement), IngressOutcome::Accepted);
    h.receive();
    // The actual OI mark owner rejects equal event time, while Reference accepts its later admission.
    for (seq, quantity) in [(1, 10.0), (2, 12.0)] {
        let item = fixture::oi_work(
            &h.ingress,
            &h.settings,
            true,
            seq,
            quantity,
            time + 1_000 + seq * 1_000,
        );
        assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
        h.receive();
    }
    let snapshot = h.publish();
    let quality = snapshot.point_currency.as_ref().unwrap();
    let oi = snapshot.open_interest.unwrap();
    assert_eq!(snapshot.reference.unwrap().mark.unwrap().fact.price, 102.0);
    assert_eq!(oi.marked_quote_amount.value, Some(1212.0));
    assert_eq!(quality.mark.time_basis, PointTimeBasis::Provider);
    assert_eq!(quality.oi_mark.time_basis, PointTimeBasis::ReceiveFallback);
    assert_eq!(quality.oi_mark.input, oi.marked_inputs.unwrap().mark);
    assert_ne!(quality.mark.input, quality.oi_mark.input);
}
mod selection;

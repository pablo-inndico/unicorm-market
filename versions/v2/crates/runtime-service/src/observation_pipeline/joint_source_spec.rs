//! Joint original9.1 REDs: real shared transport, independent role inputs and scopes.
mod composition_spec;
#[path = "joint_source_spec/fixture_spec.rs"]
mod fixture;
mod retirement_spec;
use super::ingress::{IngressOutcome, ObservationIngressLoss};
use v2_market_observation::{MetricId, ObservationFamily};

#[test]
fn actual_trade_transport_eight_retires_mark_seven_without_poisoning_oi_three() {
    let f = fixture::runtime();
    let time = fixture::time();
    fixture::mark(&f, 7, time);
    let held = fixture::oi(&f, time);
    let raw_mark = held.reference.unwrap().mark;
    assert!(
        held.reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    assert_eq!(
        held.open_interest.unwrap().marked_quote_amount.value,
        Some(1212.0)
    );
    assert!((held.open_interest.unwrap().relative_change.value.unwrap() - 0.2).abs() < 1e-12);
    f.send(fixture::trade(&f.settings, 8, 1, time + 3_000));
    let published = fixture::wait_trade(&f, 8, 1);
    assert_eq!(
        published.reference.unwrap().mark,
        raw_mark,
        "raw mark remains original epoch7"
    );
    assert!(
        (published
            .open_interest
            .unwrap()
            .relative_change
            .value
            .unwrap()
            - 0.2)
            .abs()
            < 1e-12,
        "OI REST epoch3 is independent"
    );
    assert_eq!(
        held.open_interest.unwrap().marked_quote_amount.value,
        Some(1212.0),
        "held snapshot is immutable"
    );
    assert!(
        published
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none(),
        "new shared transport did not retire old mark inputs"
    );
    assert!(
        published
            .open_interest
            .unwrap()
            .marked_quote_amount
            .value
            .is_none(),
        "old valuation mark was certified by unrelated OI data"
    );
}

#[test]
fn actual_mark_transport_eight_does_not_certify_cached_trade_seven() {
    let f = fixture::runtime();
    let time = fixture::time();
    f.send(fixture::trade(&f.settings, 7, 1, time));
    let held = fixture::wait_trade(&f, 7, 1);
    let before = held
        .metrics
        .iter()
        .find(|m| m.identity.metric == MetricId::RpiExecutedShare)
        .unwrap();
    assert!(
        before.value.is_some(),
        "healthy actually applied rich trade"
    );
    let published = fixture::mark(&f, 8, time + 1_000);
    assert_eq!(
        held.metrics
            .iter()
            .find(|m| m.identity.metric == MetricId::RpiExecutedShare)
            .unwrap(),
        before
    );
    assert!(
        published
            .metrics
            .iter()
            .find(|m| m.identity.metric == MetricId::RpiExecutedShare)
            .unwrap()
            .value
            .is_none(),
        "new mark transport certified an old trade metric"
    );
}

#[test]
fn foreign_settings_arc_refuses_without_mutating_live_loss_or_admission() {
    let f = fixture::runtime();
    let time = fixture::time();
    f.send(fixture::trade(&f.settings, 7, 1, time));
    fixture::wait_trade(&f, 7, 1);
    let foreign = v2_runtime_core::SettingsPort::new()
        .apply(f.settings.candidate().clone())
        .unwrap();
    assert_eq!(foreign.fingerprint(), f.settings.fingerprint());
    assert_eq!(foreign.revision(), f.settings.revision());
    assert!(!std::sync::Arc::ptr_eq(&foreign, &f.settings));
    let parsed = fixture::trade(&foreign, 99, 2, time + 1_000);
    let v2_market_data_binance::AggregateTradeCompanionDisposition::Available(origin) =
        parsed.companion
    else {
        panic!("associated rich trade fixture required");
    };
    let before = fixture::ingress(&f);
    assert_eq!(
        f.pipeline.try_publish_accepted_with_companion(
            &parsed.event,
            Some(parsed.companion),
            &foreign
        ),
        IngressOutcome::Unavailable
    );
    // Compare all public snapshot fields; only negative diagnostics may differ.
    let after = fixture::ingress(&f);
    assert_eq!(after.market, before.market);
    assert_eq!(after.point_currency, before.point_currency);
    assert_eq!(after.trade_currency, before.trade_currency);
    for family in ObservationFamily::ALL {
        let mut expected = *before.family(family).unwrap();
        if family == ObservationFamily::ExecutedTrade {
            expected.drops += 1;
            expected.rejected_count += 1;
            expected.rejected_generation = 99;
            expected.loss_boundaries += 1;
        }
        assert_eq!(
            after.family(family),
            Some(&expected),
            "foreign rejection changed live scope or omitted negative diagnostics"
        );
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    let (loss, scope, unbound) = loop {
        if let Some(values) = f.pipeline.refusal_lineage_for_test()
            && let Some(value) = values.into_iter().find(|(v, _, _)| {
                v.family == ObservationFamily::ExecutedTrade
                    && v.source_generation == 99
                    && v.provider_sequence == 2
            })
        {
            break value;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "foreign loss lineage missing"
        );
        std::thread::yield_now();
    };
    assert_eq!(
        loss,
        ObservationIngressLoss {
            family: ObservationFamily::ExecutedTrade,
            source_generation: 99,
            provider_sequence: 2,
            event_time_us: origin.event_time_us,
            receive_time_us: origin.receive_time_us
        }
    );
    let source = scope.unwrap().source;
    assert_eq!(
        (source.settings_revision, source.settings_fingerprint),
        (foreign.revision(), foreign.fingerprint())
    );
    assert_eq!(source.pair.as_str(), foreign.pair().as_str());
    assert_eq!(
        source.market_family,
        v2_market_observation::MarketFamily::UsdM
    );
    assert_eq!(
        source.route,
        v2_market_observation::SourceRoute::FuturesPublicTrade
    );
    assert_eq!(
        source.provenance,
        v2_market_observation::IdentityProvenance::PayloadVerified
    );
    assert_eq!(source.source_generation, 99);
    assert!(
        unbound,
        "foreign refusal acquired a current capture binding"
    );
}

#[test]
fn old_point_loss_keeps_historical_count_without_revoking_newer_point() {
    let f = fixture::runtime();
    let time = fixture::time();
    let held = fixture::mark(&f, 7, time);
    assert!(
        held.reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    let drops = fixture::ingress(&f)
        .family(ObservationFamily::ReferencePrice)
        .unwrap()
        .drops;
    fixture::loss(
        &f,
        ObservationIngressLoss {
            family: ObservationFamily::ReferencePrice,
            source_generation: 6,
            provider_sequence: 1,
            event_time_us: time - 1_000,
            receive_time_us: time - 1_000,
        },
    );
    // A new event on the independent trade role forces a publication after the loss.
    f.send(fixture::trade(&f.settings, 7, 1, time + 1_000));
    let published = fixture::wait_trade(&f, 7, 1);
    assert!(
        published
            .families
            .iter()
            .any(|r| r.family == ObservationFamily::ReferencePrice && r.lost > drops),
        "historical loss remains counted"
    );
    assert_eq!(
        published.reference.unwrap().mark,
        held.reference.unwrap().mark
    );
    assert!(
        published
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some(),
        "historical epoch6 loss revoked healthy epoch7 point"
    );
}

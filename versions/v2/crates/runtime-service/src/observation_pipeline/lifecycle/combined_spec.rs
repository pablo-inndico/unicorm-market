//! Original9.4: compose existing lifecycle seams, retain accepted component proofs.
mod fixture;
#[path = "combined_spec/inputs_spec.rs"]
mod inputs;
mod ownership;
mod recorder_spec;
mod sources;
use super::super::{ObservationAppendixRead, ingress::IngressOutcome, mapper};
use super::*;
use fixture::Fixture;
use inputs::{FAMILIES, input};
use ownership::until;
use v2_runtime_core::{ObservationPolicy, SettingsCandidate};

#[test]
fn same_arc_reapplication_preserves_owner_sources_and_accumulated_inputs() {
    let mut f = Fixture::new();
    let settings = f.settings.clone();
    f.send(1);
    let held = f.snapshot();
    let original = (*held).clone();
    let epoch = f.receipts[0].epoch;
    for _ in 0..4 {
        assert!(matches!(f.install(&settings), InstallOutcome::Active));
    }
    f.activate(&settings);
    f.send(2);
    assert_eq!(f.receipts.len(), 1);
    assert_eq!(f.receipts[0].epoch, epoch);
    f.assert_sources([(1, 0); 3]);
    assert_eq!(*held, original);
    let current = f.snapshot();
    for family in FAMILIES {
        let row = current
            .families
            .iter()
            .find(|r| r.family == family)
            .unwrap();
        assert_eq!(row.observed, 2);
        assert_eq!(
            row.last_source.unwrap().settings_fingerprint,
            settings.fingerprint()
        );
    }
    f.finish();
}
#[test]
fn identity_only_settings_change_keeps_transport_and_next_inputs_coherent() {
    let mut f = Fixture::new();
    f.send(1);
    let held = f.snapshot();
    let original = (*held).clone();
    let mut c = f.settings.candidate().clone();
    c.leverage = 2.0;
    let b = f.port.apply(c).unwrap();
    f.activate(&b);
    f.send(1);
    f.assert_sources([(1, 0); 3]);
    assert_eq!(f.receipts.len(), 2);
    assert_eq!(*held, original);
    let current = f.snapshot();
    for source in current.families.iter().filter_map(|r| r.last_source) {
        assert_eq!(
            (source.settings_revision, source.settings_fingerprint),
            (b.revision(), b.fingerprint())
        );
    }
    until("RPI owner uses the same Settings identity", || {
        f.p().rpi_supervisor.rpi_snapshot().is_some_and(|s| {
            (s.settings_revision, s.settings_fingerprint) == (b.revision(), b.fingerprint())
        })
    });
    f.finish();
}
#[test]
fn pair_replacement_waits_for_old_adapter_and_refuses_old_or_relabelled_inputs() {
    let mut f = Fixture::new();
    f.send(1);
    let a = f.settings.clone();
    let held = f.snapshot();
    let before = (*held).clone();
    let old = f.p().active_ingress_for_test();
    let mut c = SettingsCandidate::minimal("ETHUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy = a.candidate().observation_policy.clone();
    let b = f.port.apply(c).unwrap();
    let parsed = inputs::trade(&a, 2);
    let v2_market_data_binance::AggregateTradeCompanionDisposition::Available(companion) =
        parsed.companion
    else {
        panic!("fixture must produce a rich trade")
    };
    let item = super::super::rpi_trade::map_aggregate_trade_companion(&companion, &a).unwrap();
    let mut rotated = false;
    let delivered = old.try_publish_observed(item, |phase| {
        if phase == super::super::ingress::AdmissionPhase::BeforeSend {
            assert!(matches!(f.install(&b), InstallOutcome::Pending));
            rotated = true;
        }
    });
    assert!(rotated);
    assert_eq!(
        delivered,
        IngressOutcome::Accepted,
        "the already admitted original lease must finish in A"
    );
    assert!(!f.receipts[0].completion.finished());
    assert!(matches!(
        f.p().try_operator_appendix(),
        ObservationAppendixRead::Delayed
    ));
    let old_item = mapper::direct_work_item(input(&a, FAMILIES[0], 2), &a).unwrap();
    assert_eq!(old.try_publish(old_item), IngressOutcome::Unavailable);
    assert_eq!(
        f.p().try_publish_direct(input(&b, FAMILIES[0], 1), &b),
        IngressOutcome::Unavailable
    );
    drop(old);
    f.activate(&b);
    f.send(1);
    f.assert_sources([(2, 1); 3]);
    let counts = f.counts();
    for family in FAMILIES {
        assert_eq!(
            f.p().try_publish_direct(input(&a, family, 99), &a),
            IngressOutcome::Unavailable
        );
        let mut forged = input(&a, family, 99);
        forged.header.sample.source.settings_revision = b.revision();
        forged.header.sample.source.settings_fingerprint = b.fingerprint();
        assert_eq!(
            f.p().try_publish_direct(forged, &b),
            IngressOutcome::Unavailable
        );
    }
    for claimed in [&a, &b] {
        let parsed = inputs::trade(&a, 99);
        assert_eq!(
            f.p().try_publish_accepted_with_companion(
                &parsed.event,
                Some(parsed.companion),
                claimed
            ),
            IngressOutcome::Unavailable
        );
    }
    assert_eq!(f.counts(), counts);
    assert_eq!(*held, before);
    let current = f.snapshot();
    for source in current.families.iter().filter_map(|r| r.last_source) {
        assert_eq!(source.pair.as_str(), "ETHUSDT");
    }
    f.finish();
}
#[test]
fn one_sampler_cadence_change_and_disabled_cycle_preserve_other_transports() {
    let mut f = Fixture::new();
    f.send(1);
    let mut c = f.settings.candidate().clone();
    c.observation_policy.funding_policy_poll_us += 1;
    let b = f.port.apply(c).unwrap();
    f.activate(&b);
    f.send(1);
    f.assert_sources([(2, 1), (1, 0), (1, 0)]);
    let mut c = b.candidate().clone();
    c.observation_policy = ObservationPolicy::disabled();
    let disabled = f.port.apply(c).unwrap();
    assert!(matches!(f.install(&disabled), InstallOutcome::Disabled));
    until("all three sources cancelled on disable", || {
        f.sources.counts() == [(2, 2), (1, 1), (1, 1)]
    });
    let s = f.p().snapshot().unwrap();
    assert_eq!(
        (s.settings_revision, s.settings_fingerprint),
        (disabled.revision(), disabled.fingerprint())
    );
    assert!(s.families.is_empty() && s.metrics.is_empty());
    assert!(f.p().operator_appendix().is_none());
    assert_eq!(
        f.p().try_publish_direct(input(&b, FAMILIES[0], 99), &b),
        IngressOutcome::Unavailable
    );
    let mut c = b.candidate().clone();
    c.leverage = 3.0;
    let enabled = f.port.apply(c).unwrap();
    f.activate(&enabled);
    f.send(1);
    f.assert_sources([(3, 2), (2, 1), (2, 1)]);
    for family in FAMILIES {
        assert_eq!(
            f.snapshot()
                .families
                .iter()
                .find(|r| r.family == family)
                .unwrap()
                .observed,
            1
        );
    }
    f.finish();
}

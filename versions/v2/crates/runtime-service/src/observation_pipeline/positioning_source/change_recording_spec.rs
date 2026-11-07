//! C4 integration characterizations; external provider I/O is never used.
use super::{controller_fixture::FakeFactory, *};
use v2_market_dataset::{
    GlobalAccountPublicationContext, GlobalAccountReplayTarget, replay_global_account_family_at,
    replay_global_account_publication_at,
};
use v2_market_observation::{
    ObservationAvailability as A, ObservationFamily as F, ObservationPayload as P,
};
mod fixture;
mod legacy_fixture;
mod ownership;

#[test]
fn emitter_default_and_explicit_provider_period_preserve_original_custody_and_clocks() {
    use super::{
        control::{CaptureAuthority, PositioningPlan},
        controller::Controller,
        controller_fixture::settings,
    };
    use crate::observation_pipeline::ingress::ObservationIngress;
    let (_, s) = settings(8);
    let factory = FakeFactory::default();
    let authority = Arc::new(CaptureAuthority::default());
    let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
    let (ingress, mut receiver) = ObservationIngress::bounded(s.clone());
    controller.update_target(PositioningPlan::new(
        s.clone(),
        authority.observe(true),
        Some(ingress),
    ));
    controller.tick(1000);
    factory.emit(1100, 1.0).unwrap();
    controller.tick(1101);
    factory.emit_period(1300, 1200, 4.0).unwrap();
    controller.tick(1301);
    let facts = std::iter::from_fn(|| receiver.try_next())
        .filter_map(|i| {
            if let P::GlobalAccountRatioDetails(d) = i.observation.payload {
                assert!(Arc::ptr_eq(&i.settings, &s));
                Some((d, i.observation.header))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(facts.len(), 2);
    assert_eq!(
        (facts[0].0.period_end_us, facts[0].1.sample.receive_time_us),
        (1090, 1100)
    );
    assert_eq!(
        (facts[1].0.period_end_us, facts[1].1.sample.receive_time_us),
        (1200, 1300)
    );
    assert_eq!(facts[1].0.request_sequence, facts[0].0.request_sequence + 1);
    assert!(controller.stop().complete);
}

#[test]
#[ignore = "owned native fixture requires explicit resource admission"]
fn actual_two_period_pipeline_without_recording_is_ready_and_writes_no_history() {
    let proof = fixture::exercise(false);
    assert!(proof.capture.is_none());
    let change = proof.snapshot.global_account_change.unwrap();
    assert_eq!(
        change
            .series
            .previous
            .unwrap()
            .fact
            .details
            .long_short_ratio,
        1.0
    );
    assert_eq!(
        change.series.current.unwrap().fact.details.long_short_ratio,
        4.0
    );
    assert!(GlobalAccountPublicationContext::from_snapshot(&proof.snapshot).is_some());
}

#[test]
#[ignore = "owned native fixture requires explicit resource admission"]
fn actual_two_period_recording_replays_the_retained_publication_and_exact_original_inputs() {
    let proof = fixture::exercise(true);
    let capture = proof.capture.unwrap();
    assert!(capture.incomplete.is_none() && capture.losses.is_empty());
    assert_eq!(capture.lineage_overflow, 0);
    let mut ordinal = 0;
    let mut facts = 0;
    let mut quality = 0;
    let expected_quality = proof.snapshot.global_account.unwrap().quality.unwrap();
    let mut original_quality_seen = false;
    let mut ordered = capture.records.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|r| {
        (
            r.observation.header.sample.source.source_generation,
            r.global_account_change
                .as_ref()
                .expect("missing G1")
                .application_ordinal,
        )
    });
    for row in ordered {
        let context = row.global_account_change.as_ref().expect("missing G1");
        ordinal += 1;
        assert_eq!(
            context.application_ordinal, ordinal,
            "missing or duplicated accepted input"
        );
        assert_eq!(row.metrics.len(), 1);
        assert_eq!(row.metrics[0].observed_at_us, context.admitted_at_us);
        assert!(context.admitted_at_us >= row.observation.header.sample.receive_time_us);
        assert_eq!(
            (
                row.observation.header.sample.source.settings_revision,
                row.observation.header.sample.source.settings_fingerprint
            ),
            (proof.settings.revision(), proof.settings.fingerprint())
        );
        match row.observation.payload {
            P::GlobalAccountRatioDetails(v) => {
                let i = facts;
                facts += 1;
                assert!(i < 2);
                let original = proof.facts[i].unwrap();
                assert_eq!(row.observation.header, original.header);
                assert_eq!(v, original.details);
                assert_eq!(
                    [
                        v.long_short_ratio.to_bits(),
                        v.long_account_fraction.to_bits(),
                        v.short_account_fraction.to_bits()
                    ],
                    [
                        original.details.long_short_ratio.to_bits(),
                        original.details.long_account_fraction.to_bits(),
                        original.details.short_account_fraction.to_bits()
                    ]
                );
                assert_eq!(
                    v.request_sequence,
                    proof.requests[i].unwrap().request_sequence
                );
                assert_eq!(v.period_end_us, proof.ends[i]);
                assert_eq!(
                    row.observation.header.sample.receive_time_us,
                    proof.received[i]
                );
                assert_eq!(v.request_started_us, proof.received[i] - 1);
                assert_eq!(v.long_short_ratio, [1.0, 4.0][i]);
            }
            P::GlobalAccountQuality(q) => {
                quality += 1;
                if q.assessment_sequence == expected_quality.details.assessment_sequence {
                    assert_eq!(row.observation.header, expected_quality.header);
                    assert_eq!(q, expected_quality.details);
                    original_quality_seen = true;
                }
            }
            _ => panic!("unexpected F1 input"),
        }
    }
    assert_eq!(facts, 2);
    assert!(quality > 0);
    assert!(
        original_quality_seen,
        "retained original quality missing from capture"
    );
    let expected = proof.snapshot.global_account_change.unwrap();
    let target = GlobalAccountReplayTarget {
        assessed_at_us: expected.series.assessed_at_us,
        source_generation: expected.series.source_generation,
        application_ordinal: expected.application_ordinal,
    };
    let context = GlobalAccountPublicationContext::from_snapshot(&proof.snapshot).unwrap();
    assert_eq!(
        replay_global_account_family_at(&capture, proof.settings.clone(), target).unwrap(),
        Some(expected)
    );
    assert_eq!(
        replay_global_account_publication_at(
            &capture,
            proof.settings.clone(),
            target,
            Some(&context)
        )
        .unwrap(),
        Some(expected)
    );
    assert!(
        replay_global_account_publication_at(&capture, proof.settings.clone(), target, None)
            .is_err()
    );
    let mut forged = context;
    forged.gate.ingress_authoritative = false;
    assert!(
        replay_global_account_publication_at(
            &capture,
            proof.settings.clone(),
            target,
            Some(&forged)
        )
        .is_err()
    );
    let mut missing = capture;
    let first = missing
        .records
        .iter()
        .position(|r| {
            r.global_account_change
                .as_ref()
                .is_some_and(|g| g.application_ordinal == 1)
        })
        .expect("missing ordinal1");
    missing.records.remove(first);
    assert!(replay_global_account_family_at(&missing, proof.settings, target).is_err());
}

#[test]
#[ignore = "owned native fixture requires explicit resource admission"]
fn actual_legacy8_recording_keeps_raw_upgrade_receipt_without_metrics_or_source_io() {
    use v2_market_observation::{DataClass, positioning::quality::GlobalAccountQualityKind as K};
    let proof = fixture::exercise_legacy();
    assert_eq!(proof.settings.schema_version(), 8);
    assert_eq!(proof.factory_counts, (0, 0, 0));
    let raw = proof.snapshot.global_account.unwrap();
    assert!(raw.latest.is_none());
    assert_eq!(raw.availability, A::Unavailable);
    let original = raw.quality.unwrap();
    assert_eq!(original.details.kind, K::PolicyUpgradeRequired);
    let capture = proof.capture.unwrap();
    assert!(capture.incomplete.is_none() && capture.losses.is_empty());
    let off = proof.off_quality.expect("missing actual OFF assessment");
    let key = |q: v2_market_observation::positioning::snapshot::GlobalAccountQualityFact| {
        (
            q.header.sample.source.source_generation,
            q.details.assessment_sequence,
        )
    };
    assert!(key(off) > key(original));
    assert_eq!(
        capture.records.len(),
        2,
        "one raw receipt per controlled capture epoch"
    );
    let mut rows = capture.records.iter().collect::<Vec<_>>();
    rows.sort_by_key(|r| match r.observation.payload {
        P::GlobalAccountQuality(q) => (
            r.observation.header.sample.source.source_generation,
            q.assessment_sequence,
        ),
        _ => panic!("legacy capture must contain only quality metadata"),
    });
    for (row, expected) in rows.into_iter().zip([original, off]) {
        assert_eq!(row.observation.header, expected.header);
        assert_eq!(
            row.observation.header.data_class,
            DataClass::QualityMetadata
        );
        assert_eq!(
            row.observation.payload,
            P::GlobalAccountQuality(expected.details)
        );
        assert!(row.metrics.is_empty() && row.global_account_change.is_none());
    }
    let target = GlobalAccountReplayTarget {
        assessed_at_us: raw.assessed_at_us,
        source_generation: raw.source_generation,
        application_ordinal: Some(1),
    };
    let refused = replay_global_account_family_at(&capture, proof.settings, target).unwrap_err();
    assert_eq!(
        refused.first_divergent_input,
        format!("global-account/{}/1/settings", raw.source_generation)
    );
    assert_eq!(refused.reason, "F1 policy is not enabled and supported");
}

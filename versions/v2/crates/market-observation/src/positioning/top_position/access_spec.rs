use super::change_spec::{fact, quality, ready, settings};
use super::*;
use crate::positioning::top_position::quality::{
    TopTraderPositionQuality, TopTraderPositionSamplerTelemetry,
};
use crate::positioning::top_position::{
    TOP_TRADER_POSITION_PERIOD_US as P, TopTraderPositionInput,
};

fn healthy(s: &SharedSettingsSnapshot, time: u64) -> super::TopTraderPositionObservation {
    let mut input = quality(s, 1, time, K::Starting, None);
    let TopTraderPositionInput::Quality(ref mut q) = input.payload else {
        unreachable!()
    };
    q.kind = K::Healthy;
    q.assessment_sequence = 3;
    q.telemetry = Some(TopTraderPositionSamplerTelemetry {
        last_request_sequence: 4,
        requests: 4,
        rate_limits: 0,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
    });
    input.header.limitations = q.limitations();
    input
}

#[test]
fn credential_quality_has_strict_presence_and_no_market_value() {
    for (kind, request) in [(K::MissingCredential, None), (K::AccessRejected, Some(3))] {
        let q = TopTraderPositionQuality {
            assessment_sequence: 1,
            assessed_at_us: P,
            kind,
            request_sequence: request,
            request_started_us: None,
            received_at_us: None,
            period_end_us: None,
            unknown_lineage_overflows: 0,
            sampler_reason: None,
            telemetry: None,
        };
        assert!(q.is_valid());
        assert!(q.limitations().contains(L::CredentialUnavailable));
        assert!(q.limitations().contains(L::SourceUnavailable));
        assert_eq!(
            TopTraderPositionInput::Quality(q).data_class(),
            crate::DataClass::QualityMetadata
        );
        for case in 0..7 {
            let mut invalid = q;
            match case {
                0 => invalid.request_sequence = if request.is_some() { None } else { Some(1) },
                1 => invalid.request_started_us = Some(1),
                2 => invalid.received_at_us = Some(1),
                3 => invalid.period_end_us = Some(1),
                4 => invalid.unknown_lineage_overflows = 1,
                5 => invalid.sampler_reason = Some(crate::SampledSourceReason::Protocol),
                _ => invalid.assessment_sequence = 0,
            }
            assert!(!invalid.is_valid(), "{kind:?} invalid presence {case}");
        }
    }
    assert_eq!(K::MissingCredential.code(), 25);
    assert_eq!(K::AccessRejected.code(), 26);
}

#[test]
fn missing_or_rejected_access_suppresses_ready_value_until_a_valid_new_generation() {
    for (kind, request) in [(K::MissingCredential, None), (K::AccessRejected, Some(3))] {
        let s = settings();
        let mut owner = ready(&s);
        let old = owner.change_snapshot(2 * P + 1).unwrap();
        assert_eq!(old.series.value, Some(3.0));
        let refused = quality(&s, 1, 2 * P + 2, kind, request);
        assert!(owner.apply(refused, &s, 2 * P + 2));
        assert!(owner.apply(healthy(&s, 2 * P + 3), &s, 2 * P + 3));
        assert!(owner.apply(fact(&s, 1, 4, 3 * P, 3 * P + 1, 8.0), &s, 3 * P + 1));
        let (raw, change) = owner.snapshot_pair(3 * P + 1).unwrap();
        let retained = raw.access_refusal.unwrap();
        assert_eq!(retained.header, refused.header);
        assert_eq!(
            TopTraderPositionInput::Quality(retained.details),
            refused.payload
        );
        assert_eq!(raw.quality.unwrap().details.kind, K::Healthy);
        assert_eq!(raw.availability, A::Unavailable);
        assert!(raw.limitations.contains(L::CredentialUnavailable));
        assert!(raw.latest.is_some());
        assert!(change.series.value.is_none());
        assert_eq!(
            change.reason,
            super::super::change_qualification::ChangeQualification::SourceUnavailable
        );
        assert_eq!(
            old.series.value,
            Some(3.0),
            "previous snapshot stays immutable"
        );
        let mut invalid = fact(&s, 2, 1, 3 * P, 3 * P + 2, 2.0);
        let later = quality(&s, 1, 3 * P + 1, K::AccessRejected, Some(1));
        assert!(owner.apply(later, &s, 3 * P + 1));
        assert_eq!(
            owner.snapshot(3 * P + 1).unwrap().access_refusal,
            Some(retained)
        );
        let TopTraderPositionInput::Provider(ref mut d) = invalid.payload else {
            unreachable!()
        };
        d.long_position_fraction = 2.0;
        assert!(!owner.apply(invalid, &s, 3 * P + 2));
        assert_eq!(
            owner.snapshot(3 * P + 2).unwrap().access_refusal,
            Some(retained)
        );
        assert!(
            owner
                .snapshot(3 * P + 2)
                .unwrap()
                .limitations
                .contains(L::CredentialUnavailable)
        );
        assert!(owner.apply(fact(&s, 2, 1, 3 * P, 3 * P + 3, 8.0), &s, 3 * P + 3));
        assert!(
            owner
                .change_snapshot(3 * P + 3)
                .unwrap()
                .series
                .value
                .is_none()
        );
        assert!(owner.apply(fact(&s, 2, 2, 4 * P, 4 * P + 1, 4.0), &s, 4 * P + 1));
        assert!(owner.snapshot(4 * P + 1).unwrap().access_refusal.is_none());
        assert_eq!(
            owner.change_snapshot(4 * P + 1).unwrap().series.value,
            Some(-0.5)
        );
        assert!(
            !owner
                .snapshot(4 * P + 1)
                .unwrap()
                .limitations
                .contains(L::CredentialUnavailable)
        );
        let retired = quality(&s, 1, 4 * P + 2, K::MissingCredential, None);
        assert!(!owner.apply(retired, &s, 4 * P + 2));
        assert!(owner.snapshot(4 * P + 2).unwrap().access_refusal.is_none());
    }
}

#[test]
fn late_rejection_is_sticky_but_foreign_population_cannot_revoke_this_owner() {
    let s = settings();
    let mut owner = ready(&s);
    let before = owner.snapshot_pair(2 * P + 2);
    for (family, route) in [
        (
            crate::ObservationFamily::GlobalAccountRatio,
            crate::SourceRoute::GlobalAccountRatio,
        ),
        (
            crate::ObservationFamily::TopTraderAccountRatio,
            crate::SourceRoute::TopTraderAccountRatio,
        ),
    ] {
        let mut foreign = quality(&s, 2, 2 * P + 2, K::MissingCredential, None);
        foreign.header.family = family;
        foreign.header.sample.source.route = route;
        assert!(!owner.apply(foreign, &s, 2 * P + 2));
        assert_eq!(owner.snapshot_pair(2 * P + 2), before);
    }
    let refused = quality(&s, 1, 2 * P + 3, K::AccessRejected, Some(1));
    assert!(owner.apply(refused, &s, 2 * P + 3));
    let (raw, change) = owner.snapshot_pair(2 * P + 3).unwrap();
    assert_eq!(
        raw.request_watermark, 2,
        "older rejection is not a newer bound request"
    );
    assert!(raw.limitations.contains(L::CredentialUnavailable));
    assert!(change.series.value.is_none());
}

#[test]
fn cold_missing_credential_is_unavailable_and_value_free() {
    let s = settings();
    let mut owner = TopTraderPositionState::new(s.clone());
    assert!(owner.apply(quality(&s, 1, P, K::MissingCredential, None), &s, P));
    let (raw, change) = owner.snapshot_pair(P).unwrap();
    assert_eq!(raw.availability, A::Unavailable);
    assert!(raw.latest.is_none());
    assert_eq!(
        raw.access_refusal.unwrap().details.kind,
        K::MissingCredential
    );
    assert_eq!(
        (
            raw.reported_receipts,
            raw.distinct_periods,
            raw.request_watermark
        ),
        (0, 0, 0)
    );
    assert!(raw.limitations.contains(L::CredentialUnavailable));
    assert!(change.series.value.is_none());
    assert_eq!(change.application_ordinal, Some(1));
}

#[test]
fn first_access_refusal_survives_application_ordinal_exhaustion() {
    for (kind, request) in [(K::MissingCredential, None), (K::AccessRejected, Some(3))] {
        let s = settings();
        let mut owner = ready(&s);
        owner.applications = Some(u64::MAX);
        let before = owner.snapshot(2 * P + 1).unwrap().latest;
        let refused = quality(&s, 1, 2 * P + 2, kind, request);
        assert!(owner.apply(refused, &s, 2 * P + 2));
        let (raw, change) = owner.snapshot_pair(2 * P + 2).unwrap();
        let retained = raw
            .access_refusal
            .expect("validated refusal must survive exhausted order");
        assert_eq!(retained.header, refused.header);
        assert_eq!(
            TopTraderPositionInput::Quality(retained.details),
            refused.payload
        );
        assert_eq!(raw.latest, before);
        assert!(raw.limitations.contains(L::CredentialUnavailable));
        assert!(raw.limitations.contains(L::ArithmeticOverflow));
        assert_eq!(raw.availability, A::Unavailable);
        assert_eq!(change.application_ordinal, None);
        assert!(change.series.value.is_none());
    }
}

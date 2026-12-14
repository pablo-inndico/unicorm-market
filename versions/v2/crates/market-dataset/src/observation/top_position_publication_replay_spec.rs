use super::*;
use fixture::*;
use v2_market_observation::{
    ObservationAvailability as A,
    positioning::top_position::{
        change_qualification::{apply_publication_gate, qualify},
        quality::{TopTraderPositionQuality, TopTraderPositionQualityKind as K},
        snapshot::{TopTraderPositionPublicationGate, TopTraderPositionQualityFact},
    },
    *,
};
fn publication(
    good_ingress: bool,
) -> (
    SharedSettingsSnapshot,
    ObservationFamilyCapture,
    ObservationSnapshot,
) {
    let port = v2_runtime_core::SettingsPort::new();
    let old = settings();
    let _ = port.apply(old.candidate().clone()).unwrap();
    let mut candidate = old.candidate().clone();
    candidate.leverage = 2.0;
    let s = port.apply(candidate).unwrap();
    let mut o =
        v2_market_observation::positioning::top_position::state::TopTraderPositionState::new(
            s.clone(),
        );
    let mut rows = Vec::new();
    for (input, at) in [
        (quality(&s, 300_000_000, 1, K::Starting), 300_000_000),
        (fact(&s, 1, 300_000_000, 300_000_010, 1.0), 300_000_020),
        (fact(&s, 2, 600_000_000, 600_000_010, 4.0), 600_000_020),
        (quality(&s, 600_000_025, 2, K::Healthy), 600_000_025),
        (fact(&s, 3, 600_000_000, 600_000_028, 6.0), 600_000_030),
        (fact(&s, 4, 300_000_000, 600_000_029, 2.0), 600_000_030),
    ] {
        append(&mut o, &s, &mut rows, input, at);
    }
    let c = ObservationFamilyCapture {
        base_capture_run_id: Some(
            super::super::BaseCaptureRunId::new("top-publication-context").unwrap(),
        ),
        records: rows,
        ..Default::default()
    };
    let (raw, change) = o.snapshot_pair(target(6).assessed_at_us).unwrap();
    let gate = TopTraderPositionPublicationGate {
        ingress_generation: 1,
        ingress_authoritative: good_ingress,
    };
    let mut raw = raw;
    apply_publication_gate(&mut raw, gate);
    let change = qualify(change.series, &raw, change.application_ordinal);
    let mut out = ObservationSnapshot::empty(s.revision(), s.fingerprint(), raw.assessed_at_us + 1);
    out.top_position = Some(Box::new(TopTraderPositionPublication {
        raw,
        change,
        gate,
        access_origin: None,
        access_blocked: false,
    }));
    (s, c, out)
}
#[test]
fn observed_f3_publication_replays_exact_owner_and_qualified_change() {
    let (s, c, out) = publication(true);
    let ctx = TopTraderPositionPublicationContext::from_snapshot(&out)
        .expect("missing actual publication context");
    let p = replay_top_position_publication_at(&c, s, target(6), Some(&ctx)).unwrap();
    assert_eq!(&p.publication, out.top_position.as_deref().unwrap());
    assert!(p.access_origin_reconstructed);
}
#[test]
fn observed_ingress_loss_replays_suppression_without_assuming_health() {
    let (s, c, out) = publication(false);
    let ctx = TopTraderPositionPublicationContext::from_snapshot(&out)
        .expect("lost ingress still needs observed context");
    let p = replay_top_position_publication_at(&c, s, target(6), Some(&ctx)).unwrap();
    assert_eq!(p.publication.raw.availability, A::Unavailable);
    assert!(p.publication.change.series.value.is_none());
    assert_eq!(p.publication, out.top_position.unwrap().as_ref().clone());
}
#[test]
fn missing_context_is_not_an_authoritative_default() {
    let (s, _, c) = fixture();
    assert!(replay_top_position_publication_at(&c, s, target(6), None).is_err());
}
#[test]
fn older_access_origin_is_explicit_observed_context_not_reconstructed_input() {
    let (s, c, mut out) = publication(true);
    let p = out.top_position.as_mut().unwrap();
    let mut h = p.raw.latest.unwrap().header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    let old = settings();
    assert!(old.revision() < s.revision());
    h.sample.source.settings_revision = old.revision();
    h.sample.source.settings_fingerprint = old.fingerprint();
    h.sample.event_time_us = p.raw.assessed_at_us;
    h.sample.receive_time_us = p.raw.assessed_at_us;
    let q = TopTraderPositionQuality {
        kind: K::AccessRejected,
        assessment_sequence: 1,
        assessed_at_us: p.raw.assessed_at_us,
        request_sequence: Some(1),
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: None,
    };
    h.limitations = q.limitations();
    assert!(q.matches_header(&h));
    p.access_origin = Some(TopTraderPositionQualityFact {
        header: h,
        details: q,
    });
    p.access_blocked = true;
    p.raw.availability = A::Unavailable;
    p.raw.limitations.insert(LimitationCode::SourceUnavailable);
    p.raw
        .limitations
        .insert(LimitationCode::CredentialUnavailable);
    p.change = qualify(p.change.series, &p.raw, p.change.application_ordinal);
    let ctx = TopTraderPositionPublicationContext::from_snapshot(&out)
        .expect("separate observed origin lost");
    let p = replay_top_position_publication_at(&c, s, target(6), Some(&ctx)).unwrap();
    assert!(!p.access_origin_reconstructed);
    assert!(p.publication.change.series.value.is_none());
    assert_eq!(p.publication, out.top_position.unwrap().as_ref().clone());
}
#[test]
fn foreign_current_settings_cannot_create_publication_context() {
    let (_, _, mut out) = publication(true);
    out.settings_revision += 1;
    assert!(TopTraderPositionPublicationContext::from_snapshot(&out).is_none());
}
#[test]
fn changed_provider_bits_report_a_raw_divergence() {
    let (s, c, out) = publication(true);
    let mut ctx = TopTraderPositionPublicationContext::from_snapshot(&out).unwrap();
    ctx.publication
        .raw
        .latest
        .as_mut()
        .unwrap()
        .details
        .long_position_fraction = -0.0;
    let err = replay_top_position_publication_at(&c, s, target(6), Some(&ctx)).unwrap_err();
    assert!(
        err.first_divergent_input.contains("raw/"),
        "{}",
        err.first_divergent_input
    );
}

#[test]
fn blocked_access_stays_unavailable_with_a_newer_ingress_generation() {
    let (s, c, mut out) = publication(true);
    let p = out.top_position.as_mut().unwrap();
    let mut origin = p.raw.quality.unwrap();
    let old = settings();
    assert!(old.revision() < s.revision());
    origin.header.sample.source.settings_revision = old.revision();
    origin.header.sample.source.settings_fingerprint = old.fingerprint();
    origin.details.kind = K::AccessRejected;
    origin.details.request_sequence = Some(1);
    origin.details.telemetry = None;
    origin.header.limitations = origin.details.limitations();
    assert!(origin.details.matches_header(&origin.header));
    p.access_origin = Some(origin);
    p.access_blocked = true;
    p.gate.ingress_generation = 2;
    apply_publication_gate(&mut p.raw, p.gate);
    p.raw.availability = A::Unavailable;
    p.raw.limitations.insert(LimitationCode::SourceUnavailable);
    p.raw
        .limitations
        .insert(LimitationCode::CredentialUnavailable);
    p.change = qualify(p.change.series, &p.raw, p.change.application_ordinal);
    let context = TopTraderPositionPublicationContext::from_snapshot(&out)
        .expect("access veto lost to future-ingress warmup");
    let replay = replay_top_position_publication_at(&c, s, target(6), Some(&context)).unwrap();
    assert_eq!(replay.publication.raw.availability, A::Unavailable);
    assert!(replay.publication.change.series.value.is_none());
    assert_eq!(
        replay.publication,
        out.top_position.unwrap().as_ref().clone()
    );
}

#[test]
fn blocked_without_origin_is_unavailable_observed_context_never_reconstructed_access() {
    let (s, c, mut out) = publication(true);
    let p = out.top_position.as_mut().unwrap();
    p.access_blocked = true;
    p.access_origin = None;
    p.raw.availability = A::Unavailable;
    p.raw.limitations.insert(LimitationCode::SourceUnavailable);
    p.raw
        .limitations
        .insert(LimitationCode::CredentialUnavailable);
    p.change = qualify(p.change.series, &p.raw, p.change.application_ordinal);
    let context = TopTraderPositionPublicationContext {
        schema_version: 1,
        published_at_us: out.published_at_us,
        publication: p.as_ref().clone(),
    };
    let result = replay_top_position_publication_at(&c, s, target(6), Some(&context))
        .expect("unknown access provenance must remain unavailable observed context");
    assert!(
        !result.access_origin_reconstructed,
        "missing original access cannot become reconstructed proof"
    );
    assert_eq!(result.publication.raw.availability, A::Unavailable);
    assert!(result.publication.change.series.value.is_none());
    assert!(TopTraderPositionPublicationContext::from_snapshot(&out).is_some());
}

#[test]
fn publication_propagates_input_origin_but_its_own_errors_are_structural() {
    use crate::observation::replay_origin::LocalReplayOrigin as Origin;
    let (s, mut c, out) = publication(true);
    let ctx = TopTraderPositionPublicationContext::from_snapshot(&out).unwrap();
    c.records[4].metrics[0].value = Some(9.0);
    c.records.swap(0, 4);
    let result =
        replay_top_position_publication_located(&c, s.clone(), target(6), Some(&ctx)).unwrap_err();
    assert_eq!(
        result.error,
        replay_top_position_publication_at(&c, s, target(6), Some(&ctx)).unwrap_err()
    );
    assert_eq!(result.origin, Some(Origin::Record(0)));
    let (s, c, out) = publication(true);
    let mut ctx = TopTraderPositionPublicationContext::from_snapshot(&out).unwrap();
    ctx.publication.raw.reported_receipts += 1;
    let result =
        replay_top_position_publication_located(&c, s.clone(), target(6), Some(&ctx)).unwrap_err();
    assert_eq!(result.origin, None);
    assert_eq!(
        replay_top_position_publication_located(&c, s, target(6), None)
            .unwrap_err()
            .origin,
        None
    );
}

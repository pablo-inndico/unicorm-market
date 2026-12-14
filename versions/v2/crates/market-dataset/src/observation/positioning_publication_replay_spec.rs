//! Heap-only publication reconstruction; no workers, files, sockets or provider IO.
use super::GlobalAccountPublicationContext as Context;
use super::replay_global_account_publication_at as replay;
use super::*;
use crate::{BaseCaptureRunId, GlobalAccountRecordContext, ObservationRecord};
use v2_market_observation::{
    positioning::{
        GLOBAL_ACCOUNT_PERIOD_US as P, GlobalAccountRatioDetails,
        quality::{
            GlobalAccountQuality, GlobalAccountQualityKind as K, GlobalAccountSamplerTelemetry,
        },
        state::GlobalAccountState,
    },
    *,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
fn fixture_at(
    extra_age: u64,
) -> (
    SharedSettingsSnapshot,
    ObservationFamilyCapture,
    GlobalAccountReplayTarget,
    Context,
    QualifiedGlobalAccountChangeSnapshot,
) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let mut owner = GlobalAccountState::new(s.clone());
    let mut rows = Vec::new();
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    for (n, end, ratio) in [(1, P, 1.0), (2, 2 * P, 4.0)] {
        let input = Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                ObservationFamily::GlobalAccountRatio,
                ProviderSampleIdentity::new(source, 0, end, end + 10).unwrap(),
                [],
            ),
            ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
                long_short_ratio: ratio,
                long_account_fraction: 0.0,
                short_account_fraction: 1.0,
                period_us: P,
                period_end_us: end,
                request_started_us: end + 1,
                request_sequence: n,
            }),
        );
        append(&mut owner, &s, &mut rows, input, end + 20);
    }
    let at = 2 * P + 25;
    let quality = GlobalAccountQuality {
        assessment_sequence: 1,
        assessed_at_us: at,
        kind: K::Healthy,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: Some(GlobalAccountSamplerTelemetry {
            last_request_sequence: 2,
            requests: 2,
            rate_limits: 0,
            queue_capacity: 2,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 0,
        }),
    };
    let mut header = rows[1].observation.header;
    header.data_class = DataClass::QualityMetadata;
    header.sample.source.provenance = IdentityProvenance::RouteConfigured;
    header.sample.event_time_us = at;
    header.sample.receive_time_us = at;
    header.limitations = quality.limitations();
    append(
        &mut owner,
        &s,
        &mut rows,
        Observation::new(header, ObservationPayload::GlobalAccountQuality(quality)),
        at,
    );
    let target = GlobalAccountReplayTarget {
        assessed_at_us: at + 5 + extra_age,
        source_generation: 1,
        application_ordinal: Some(3),
    };
    let (raw, change) = owner.snapshot_pair(target.assessed_at_us).unwrap();
    let context = Context {
        schema_version: 1,
        published_at_us: target.assessed_at_us + 10,
        application_ordinal: Some(3),
        raw,
        gate: GlobalAccountPublicationGate {
            ingress_generation: 1,
            ingress_authoritative: true,
        },
    };
    let capture = ObservationFamilyCapture {
        base_capture_run_id: Some(BaseCaptureRunId::new("publication-unit").unwrap()),
        records: rows,
        ..Default::default()
    };
    (s, capture, target, context, change)
}
fn fixture() -> (
    SharedSettingsSnapshot,
    ObservationFamilyCapture,
    GlobalAccountReplayTarget,
    Context,
    QualifiedGlobalAccountChangeSnapshot,
) {
    fixture_at(0)
}
fn details(c: &mut Context) -> &mut GlobalAccountRatioDetails {
    &mut c.raw.latest.as_mut().unwrap().details
}
fn append(
    owner: &mut GlobalAccountState,
    s: &SharedSettingsSnapshot,
    rows: &mut Vec<ObservationRecord>,
    input: TypedObservation,
    at: u64,
) {
    assert!(owner.apply(input, s, at));
    let change = owner.change_snapshot(at).unwrap();
    rows.push(ObservationRecord::with_global_account(
        input,
        change.as_metric(),
        GlobalAccountRecordContext {
            application_ordinal: change.application_ordinal.unwrap(),
            admitted_at_us: at,
        },
    ));
}
fn expected_gate(c: &mut Context, pending: bool, loss: bool) {
    if pending {
        c.gate.ingress_generation = 2;
        c.raw.availability = ObservationAvailability::Warming;
        c.raw.limitations.insert(LimitationCode::SourceUnavailable);
    }
    if loss {
        c.gate.ingress_authoritative = false;
        c.raw.availability = ObservationAvailability::Unavailable;
        c.raw.limitations.insert(LimitationCode::AdmissionLoss);
    }
}
#[test]
fn healthy_publication_matches_owner_with_separate_publication_and_assessment_clocks() {
    let (s, capture, target, context, expected) = fixture();
    assert!(context.published_at_us > target.assessed_at_us);
    assert_eq!(
        replay(&capture, s, target, Some(&context))
            .unwrap()
            .unwrap(),
        expected
    );
}
#[test]
fn publication_replays_pending_generation_loss_and_both_gate_precedence() {
    for (pending, loss) in [(true, false), (false, true), (true, true)] {
        let (s, capture, target, mut context, _) = fixture();
        expected_gate(&mut context, pending, loss);
        let owner = super::super::positioning_replay::replay_global_account_family_at(
            &capture,
            s.clone(),
            target,
        )
        .unwrap()
        .unwrap();
        assert_eq!(owner.series.value, Some(3.0));
        let actual = replay(&capture, s, target, Some(&context))
            .unwrap()
            .unwrap();
        assert_eq!(actual.series.value, None);
        assert_eq!(actual.availability, context.raw.availability);
        assert_eq!(actual.series.current, owner.series.current);
        assert_eq!(actual.application_ordinal, Some(3));
    }
}
#[test]
fn context_requires_explicit_gate_and_exact_snapshot_binding_without_recording_authority() {
    let (s, _, target, context, change) = fixture();
    let mut snapshot =
        ObservationSnapshot::empty(s.revision(), s.fingerprint(), context.published_at_us);
    snapshot.global_account = Some(context.raw);
    snapshot.global_account_change = Some(change);
    assert!(Context::from_snapshot(&snapshot).is_none());
    snapshot.global_account_publication_gate = Some(context.gate);
    assert_eq!(Context::from_snapshot(&snapshot), Some(context));
    snapshot.settings_fingerprint ^= 1;
    assert!(Context::from_snapshot(&snapshot).is_none());
    snapshot.settings_fingerprint ^= 1;
    let mut wrong_clock = change;
    wrong_clock.series.assessed_at_us += 1;
    snapshot.global_account_change = Some(wrong_clock);
    assert!(Context::from_snapshot(&snapshot).is_none());
    snapshot.global_account_change = Some(change);
    snapshot.published_at_us = target.assessed_at_us - 1;
    assert!(Context::from_snapshot(&snapshot).is_none());
}
#[test]
fn publication_rejects_missing_context_and_wrong_schema_ordinal_identity_or_clocks() {
    let (s, capture, target, context, _) = fixture();
    assert!(replay(&capture, s.clone(), target, None).is_err());
    let mut cases = [context; 8];
    cases[0].schema_version += 1;
    cases[1].application_ordinal = Some(2);
    cases[2].raw.settings_revision += 1;
    cases[3].raw.settings_fingerprint ^= 1;
    cases[4].raw.source_generation += 1;
    cases[5].raw.assessed_at_us += 1;
    cases[6].published_at_us = target.assessed_at_us - 1;
    cases[7].application_ordinal = None;
    for context in cases {
        assert!(replay(&capture, s.clone(), target, Some(&context)).is_err());
    }
}
#[test]
fn publication_compares_every_raw_field_including_float_bits_quality_counters_and_ages() {
    let (s, capture, target, context, _) = fixture();
    let mut cases = [context; 15];
    details(&mut cases[0]).long_account_fraction = -0.0;
    details(&mut cases[1]).short_account_fraction = 0.9;
    details(&mut cases[2]).long_short_ratio = 5.0;
    cases[3].raw.quality = None;
    let quality = cases[4].raw.quality.as_mut().unwrap();
    quality.details.assessment_sequence += 1;
    cases[5].raw.request_watermark += 1;
    cases[6].raw.reported_receipts += 1;
    cases[7].raw.distinct_periods += 1;
    cases[8].raw.unknown_lineage_overflows += 1;
    cases[9].raw.provider_age_us = None;
    cases[10].raw.receipt_age_us = None;
    cases[11].raw.quality_age_us = None;
    cases[12].raw.schema_version += 1;
    cases[13]
        .raw
        .latest
        .as_mut()
        .unwrap()
        .header
        .sample
        .receive_time_us += 1;
    cases[14]
        .raw
        .limitations
        .insert(LimitationCode::RecorderLoss);
    for (index, context) in cases.iter().enumerate() {
        assert!(
            replay(&capture, s.clone(), target, Some(context)).is_err(),
            "raw field case {index} was accepted"
        );
    }
}
#[test]
fn supplied_gate_cannot_promote_unavailable_output_or_skip_prefix_validation() {
    let (s, mut capture, target, context, _) = fixture();
    let mut forged = context;
    forged.gate.ingress_authoritative = false;
    assert!(replay(&capture, s.clone(), target, Some(&forged)).is_err());
    forged = context;
    expected_gate(&mut forged, true, true);
    forged.raw.availability = ObservationAvailability::Authoritative;
    assert!(replay(&capture, s.clone(), target, Some(&forged)).is_err());
    let (stale_s, stale_capture, stale_target, mut stale, expected) = fixture_at(3 * P);
    assert!(expected.series.value.is_none());
    let actual = replay(&stale_capture, stale_s.clone(), stale_target, Some(&stale))
        .unwrap()
        .unwrap();
    assert_eq!(
        actual, expected,
        "healthy ingress cannot restore a stale owner's number"
    );
    stale.raw.availability = ObservationAvailability::Authoritative;
    assert!(replay(&stale_capture, stale_s, stale_target, Some(&stale)).is_err());
    capture.records[1].metrics[0].value = Some(99.0);
    let error = replay(&capture, s.clone(), target, Some(&context)).unwrap_err();
    assert!(error.first_divergent_input.ends_with("metric/value"));
    capture.records.remove(0);
    assert!(replay(&capture, s, target, Some(&context)).is_err());
}

#[test]
fn publication_propagates_input_origin_but_its_own_errors_are_structural() {
    use crate::observation::replay_origin::LocalReplayOrigin as Origin;
    let (s, mut c, t, ctx, _) = fixture();
    c.records[1].metrics[0].value = Some(9.0);
    c.records.swap(0, 1);
    let result =
        replay_global_account_publication_located(&c, s.clone(), t, Some(&ctx)).unwrap_err();
    assert_eq!(result.error, replay(&c, s, t, Some(&ctx)).unwrap_err());
    assert_eq!(result.origin, Some(Origin::Record(0)));
    let (s, c, t, mut ctx, _) = fixture();
    ctx.raw.reported_receipts += 1;
    let result =
        replay_global_account_publication_located(&c, s.clone(), t, Some(&ctx)).unwrap_err();
    assert_eq!(result.origin, None);
    assert_eq!(
        replay_global_account_publication_located(&c, s, t, None)
            .unwrap_err()
            .origin,
        None
    );
}

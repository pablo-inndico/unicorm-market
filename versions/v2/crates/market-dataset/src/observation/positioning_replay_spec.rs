use super::*;
use crate::observation::{BaseCaptureRunId, GlobalAccountRecordContext, ObservationRecord};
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
fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    SettingsPort::new().apply(c).unwrap()
}
fn fact(
    s: &SharedSettingsSnapshot,
    sequence: u64,
    end: u64,
    received: u64,
    ratio: f64,
) -> TypedObservation {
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
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::GlobalAccountRatio,
            ProviderSampleIdentity::new(source, 0, end, received).unwrap(),
            [],
        ),
        ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
            long_short_ratio: ratio,
            long_account_fraction: 0.4,
            short_account_fraction: 0.6,
            period_us: P,
            period_end_us: end,
            request_started_us: received - 1,
            request_sequence: sequence,
        }),
    )
}
fn quality(s: &SharedSettingsSnapshot, at: u64, sequence: u64, kind: K) -> TypedObservation {
    let q = GlobalAccountQuality {
        assessment_sequence: sequence,
        assessed_at_us: at,
        kind,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: u64::from(kind == K::UnknownLineage),
        sampler_reason: None,
        telemetry: (kind == K::Healthy).then_some(GlobalAccountSamplerTelemetry {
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
    let mut h = fact(s, 1, at, at + 1, 1.0).header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    h.sample.receive_time_us = at;
    h.limitations = q.limitations();
    assert!(q.matches_header(&h));
    Observation::new(h, ObservationPayload::GlobalAccountQuality(q))
}
fn append(
    o: &mut GlobalAccountState,
    s: &SharedSettingsSnapshot,
    rows: &mut Vec<ObservationRecord>,
    input: TypedObservation,
    at: u64,
) {
    assert!(o.apply(input, s, at));
    let v = o.change_snapshot(at).unwrap();
    rows.push(ObservationRecord::with_global_account(
        input,
        v.as_metric(),
        GlobalAccountRecordContext {
            application_ordinal: v.application_ordinal.unwrap(),
            admitted_at_us: at,
        },
    ));
}
fn fixture() -> (
    SharedSettingsSnapshot,
    GlobalAccountState,
    ObservationFamilyCapture,
) {
    let s = settings();
    let mut o = GlobalAccountState::new(s.clone());
    let mut rows = Vec::new();
    for (input, at) in [
        (quality(&s, P, 1, K::Starting), P),
        (fact(&s, 1, P, P + 10, 1.0), P + 20),
        (fact(&s, 2, 2 * P, 2 * P + 10, 4.0), 2 * P + 20),
        (quality(&s, 2 * P + 25, 2, K::Healthy), 2 * P + 25),
        (fact(&s, 3, 2 * P, 2 * P + 28, 6.0), 2 * P + 30),
        (fact(&s, 4, P, 2 * P + 29, 2.0), 2 * P + 30),
    ] {
        append(&mut o, &s, &mut rows, input, at);
    }
    (
        s,
        o,
        ObservationFamilyCapture {
            base_capture_run_id: Some(BaseCaptureRunId::new("global-replay-unit").unwrap()),
            records: rows,
            ..Default::default()
        },
    )
}
fn target(n: u64) -> GlobalAccountReplayTarget {
    GlobalAccountReplayTarget {
        assessed_at_us: 2 * P + 30,
        source_generation: 1,
        application_ordinal: Some(n),
    }
}
#[test]
fn replay_preserves_rich_period_revisions_and_intermediate_equal_clock_boundary() {
    let (s, o, capture) = fixture();
    let end = replay_global_account_family_at(&capture, s.clone(), target(6))
        .unwrap()
        .unwrap();
    assert_eq!(end, o.change_snapshot(2 * P + 30).unwrap());
    assert_eq!(end.series.value, Some(2.0));
    let middle = replay_global_account_family_at(&capture, s, target(5))
        .unwrap()
        .unwrap();
    assert_eq!(middle.series.value, Some(5.0));
    assert_eq!(middle.series.previous.unwrap().revision, 1);
    assert_eq!(middle.series.current.unwrap().revision, 2);
}
#[test]
fn replay_reports_exact_first_divergent_metric_instead_of_installing_it() {
    let (s, _, mut capture) = fixture();
    capture.records[4].metrics[0].value = Some(9.0);
    let e = replay_global_account_family_at(&capture, s, target(6)).unwrap_err();
    assert_eq!(e.first_divergent_input, "global-account/1/5/metric/value");
}
#[test]
fn replay_requires_complete_application_prefix_without_gaps_or_duplicates() {
    let (s, _, original) = fixture();
    for index in [0, 2, 4] {
        let mut c = original.clone();
        c.records.remove(index);
        assert!(replay_global_account_family_at(&c, s.clone(), target(6)).is_err());
    }
    let mut c = original;
    c.records.push(c.records[2].clone());
    assert!(replay_global_account_family_at(&c, s, target(6)).is_err());
}
#[test]
fn replay_rejects_missing_context_even_when_raw_legacy_remains_readable() {
    let (s, _, mut c) = fixture();
    c.records[1].global_account_change = None;
    c.records[1].metrics = Box::new([]);
    assert!(super::super::encode_segment(&c.records).is_ok());
    assert!(replay_global_account_family_at(&c, s, target(6)).is_err());
}
#[test]
fn replay_excludes_future_inputs_and_requires_the_exact_requested_boundary() {
    let (s, _, c) = fixture();
    let mut t = target(6);
    t.assessed_at_us -= 1;
    assert!(replay_global_account_family_at(&c, s.clone(), t).is_err());
    assert!(replay_global_account_family_at(&c, s.clone(), target(7)).is_err());
    t = target(6);
    t.application_ordinal = None;
    assert!(replay_global_account_family_at(&c, s.clone(), t).is_err());
    let mut t = target(2);
    t.assessed_at_us = P + 20;
    let v = replay_global_account_family_at(&c, s, t).unwrap().unwrap();
    assert!(v.series.value.is_none());
    assert_eq!(v.series.distinct_periods, 1);
}
#[test]
fn replay_rejects_foreign_settings_or_any_known_capture_loss() {
    let (s, _, mut c) = fixture();
    let mut candidate = s.candidate().clone();
    candidate.leverage += 1.0;
    let foreign = SettingsPort::new().apply(candidate).unwrap();
    assert!(replay_global_account_family_at(&c, foreign, target(6)).is_err());
    c.lineage_overflow = 1;
    assert!(replay_global_account_family_at(&c, s.clone(), target(6)).is_err());
    c.lineage_overflow = 0;
    c.base_capture_run_id = None;
    assert!(replay_global_account_family_at(&c, s, target(6)).is_err());
}
#[test]
fn replay_applies_operational_loss_and_assessment_age_without_future_healing() {
    let (s, mut o, mut c) = fixture();
    append(
        &mut o,
        &s,
        &mut c.records,
        quality(&s, 2 * P + 31, 3, K::UnknownLineage),
        2 * P + 31,
    );
    let mut t = target(7);
    t.assessed_at_us += 1;
    let lost = replay_global_account_family_at(&c, s.clone(), t)
        .unwrap()
        .unwrap();
    assert_eq!(lost, o.change_snapshot(t.assessed_at_us).unwrap());
    assert!(lost.series.value.is_none());
    assert!(lost.limitations.contains(LimitationCode::AdmissionLoss));
    let mut input = fact(&s, 5, 2 * P, 2 * P + 40, 7.0);
    input.header.sample.source.source_generation = 2;
    append(&mut o, &s, &mut c.records, input, 2 * P + 41);
    let t = GlobalAccountReplayTarget {
        assessed_at_us: 2 * P + 45,
        source_generation: 2,
        application_ordinal: Some(1),
    };
    let reset = replay_global_account_family_at(&c, s.clone(), t)
        .unwrap()
        .unwrap();
    assert_eq!(reset, o.change_snapshot(t.assessed_at_us).unwrap());
    assert_eq!(reset.series.distinct_periods, 1);
    assert!(reset.series.previous.is_none());
    let (_, _, before) = fixture();
    let mut t = target(6);
    t.assessed_at_us += 3 * P;
    let stale = replay_global_account_family_at(&before, s, t)
        .unwrap()
        .unwrap();
    assert!(stale.series.value.is_none());
}

#[test]
fn replay_accepts_cold_settings_replacement_without_restarting_source_or_rebasing_prefix() {
    let (old, warm, _) = fixture();
    assert_eq!(
        warm.change_snapshot(2 * P + 30).unwrap().series.value,
        Some(2.0)
    );
    let port = SettingsPort::new();
    let prior = port.apply(old.candidate().clone()).unwrap();
    let mut candidate = prior.candidate().clone();
    candidate.leverage += 1.0;
    let new = port.apply(candidate).unwrap();
    assert!(new.revision() > old.revision());
    let mut cold = GlobalAccountState::new(new.clone());
    let mut rows = Vec::new();
    // The transport generation and request sequence continue; this owner is new.
    append(
        &mut cold,
        &new,
        &mut rows,
        fact(&new, 5, P, 2 * P + 31, 6.0),
        2 * P + 35,
    );
    append(
        &mut cold,
        &new,
        &mut rows,
        fact(&new, 6, 2 * P, 2 * P + 32, 12.0),
        2 * P + 36,
    );
    let mut c = ObservationFamilyCapture {
        base_capture_run_id: Some(BaseCaptureRunId::new("replacement-unit").unwrap()),
        records: rows,
        ..Default::default()
    };
    let t = GlobalAccountReplayTarget {
        assessed_at_us: 2 * P + 40,
        source_generation: 1,
        application_ordinal: Some(2),
    };
    let result = replay_global_account_family_at(&c, new.clone(), t)
        .unwrap()
        .unwrap();
    assert_eq!(result, cold.change_snapshot(t.assessed_at_us).unwrap());
    assert_eq!(result.series.value, Some(1.0));
    c.records.remove(0);
    assert!(replay_global_account_family_at(&c, new, t).is_err());
}

#[test]
fn located_error_keeps_physical_index_through_owner_sort_and_legacy_diagnostic() {
    use crate::observation::replay_origin::LocalReplayOrigin as Origin;
    let (s, _, mut c) = fixture();
    c.records[4].metrics[0].value = Some(9.0);
    c.records.swap(0, 4);
    let result = replay_global_account_pair_located(&c, s.clone(), target(6)).unwrap_err();
    assert_eq!(
        result.error,
        replay_global_account_pair_at(&c, s, target(6)).unwrap_err()
    );
    assert_eq!(result.origin, Some(Origin::Record(0)));
}
#[test]
fn located_error_distinguishes_duplicate_and_missing_context_physical_rows() {
    use crate::observation::replay_origin::LocalReplayOrigin as Origin;
    let (s, _, mut c) = fixture();
    c.records.push(c.records[2].clone());
    let result = replay_global_account_pair_located(&c, s, target(6)).unwrap_err();
    assert_eq!(result.origin, Some(Origin::Record(6)));
    let (s, _, mut c) = fixture();
    c.records[1].global_account_change = None;
    let result = replay_global_account_pair_located(&c, s, target(6)).unwrap_err();
    assert_eq!(result.origin, Some(Origin::Record(1)));
}

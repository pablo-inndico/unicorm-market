use super::{rebind::*, *};
use crate::observation_pipeline::{
    linked_recorder_supervisor::LinkedRecorderState,
    mapper::ObservationWorkItem,
    open_interest_audit::{CaptureBinding, settings_mismatch_from_row},
};
use crate::observation_pipeline::{
    open_interest_audit::{
        CaptureBindingAuthority, OpenInterestAuditIngress, OpenInterestAuditReceiver,
    },
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
};
use std::sync::{Arc, RwLock};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn owner(s: &SharedSettingsSnapshot) -> (OpenInterestOwner, OpenInterestAuditReceiver) {
    let (audit, receiver) =
        OpenInterestAuditIngress::bounded(16, CaptureBindingAuthority::default());
    let supervisor = Arc::new(OpenInterestHistorySupervisor::start().unwrap());
    (
        OpenInterestOwner::new(s, Arc::new(RwLock::new(None)), supervisor, audit),
        receiver,
    )
}
fn replay(r: &OpenInterestOwner, accepted: u64) -> OpenInterestRebind<'static> {
    OpenInterestRebind {
        current_status: r.current_status.clone(),
        history_supervisor: r.history_supervisor.clone(),
        audit: r.audit.clone(),
        clock: accepted.into(),
    }
}
#[test]
fn restored_absolute_audit_baseline_counts_only_next_delta_once() {
    let s = settings();
    let (mut r, _receiver) = owner(&s);
    r.sync_audit_totals(5, 0, 0);
    let state = OpenInterestShellState::try_from((&r, &s, 100)).unwrap();
    assert_eq!(state.audit_accounted, 5);
    assert_eq!(state.history.received_rows, 5);
    let mut restored = OpenInterestOwner::try_from((state, &s, 100, replay(&r, 8))).unwrap();
    r.sync_audit_totals(8, 0, 0);
    restored.sync_audit_totals(8, 0, 0);
    assert_eq!(
        restored.history.received_rows, r.history.received_rows,
        "restoring must not recount the already-accounted five rows"
    );
    assert_eq!(restored.audit_accounted, r.audit_accounted);
    restored.sync_audit_totals(8, 0, 0);
    assert_eq!(restored.history.received_rows, 8);
}

#[test]
fn equal_deserialized_settings_rebinds_to_collaborators_canonical_arc_for_next_quality() {
    let port = SettingsPort::new();
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.historical_open_interest_sampler = true;
    let s = port.apply(c).unwrap();
    let canonical = Arc::new((*s).clone());
    assert!(!Arc::ptr_eq(&s, &canonical));
    let (r, _rx) = owner(&s);
    let frame = OpenInterestShellState::try_from((&r, &canonical, 100)).unwrap();
    assert!(
        Arc::ptr_eq(&frame.settings, &s),
        "capture retains actual owner settings"
    );
    let mut b = OpenInterestOwner::try_from((frame, &canonical, 100, replay(&r, 0))).unwrap();
    let status =
        crate::observation_pipeline::open_interest_source::supervisor::HistorySupervisorStatus {
            settings: Some(canonical.clone()),
            enabled: true,
            generation: 7,
            ..Default::default()
        };
    super::super::quality::apply_history_source(&mut b.history, &b.settings, Some(status));
    assert_eq!(
        b.history.source_generation, 7,
        "next canonical collaborator status must not be silently ignored"
    );
    assert!(Arc::ptr_eq(&b.settings, &canonical));
}

fn frame(r: &OpenInterestOwner, s: &SharedSettingsSnapshot, cut: u64) -> OpenInterestShellState {
    OpenInterestShellState::try_from((r, s, cut)).unwrap()
}
fn exact(a: &OpenInterestOwner, b: &OpenInterestOwner, s: &SharedSettingsSnapshot, cut: u64) {
    let (x, y) = (frame(a, s, cut), frame(b, s, cut));
    assert_eq!(x, y);
    for (a, b) in [
        (
            x.domain.selected_mark.map(|v| v.1),
            y.domain.selected_mark.map(|v| v.1),
        ),
        (
            x.domain.current.map(|v| v.open_interest_base),
            y.domain.current.map(|v| v.open_interest_base),
        ),
        (
            x.domain.snapshot.relative_change.value,
            y.domain.snapshot.relative_change.value,
        ),
        (
            x.domain.snapshot.marked_quote_amount.value,
            y.domain.snapshot.marked_quote_amount.value,
        ),
    ] {
        assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));
    }
}
fn publish(audit: &OpenInterestAuditIngress, s: &SharedSettingsSnapshot, sequence: u64) {
    let row = v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 2.0,
        provider_reported_value: 100.0,
        period_end_us: 10,
        request_started_us: 11,
        received_at_us: 12,
        source_revision: s.revision() + 1,
        source_fingerprint: s.fingerprint(),
        sampler_generation: 1,
        request_sequence: sequence,
    };
    let (disposition, lineage) = settings_mismatch_from_row(&row).unwrap();
    assert_eq!(
        audit.try_publish_settings_mismatch(disposition, lineage),
        crate::observation_pipeline::ingress::IngressOutcome::Accepted
    );
}
fn item(
    s: &SharedSettingsSnapshot,
    n: u64,
    time: u64,
    mark: bool,
    value: f64,
) -> ObservationWorkItem {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(s.pair().as_str()).unwrap(),
        if mark {
            SourceRoute::MarkPrice
        } else {
            SourceRoute::CurrentOpenInterest
        },
        IdentityProvenance::PayloadVerified,
        1,
        s.revision(),
        s.fingerprint(),
    );
    ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                if mark {
                    ObservationFamily::ReferencePrice
                } else {
                    ObservationFamily::CurrentOpenInterest
                },
                ProviderSampleIdentity::new(source, n, time, time).unwrap(),
                [],
            ),
            if mark {
                ObservationPayload::ReferencePrice {
                    mark_price: value,
                    index_price: None,
                    estimated_settle_price: None,
                    funding_rate: None,
                    next_funding_time_us: None,
                }
            } else {
                ObservationPayload::CurrentOpenInterest {
                    open_interest_base: value,
                    requested_cadence_us: s.candidate().open_interest_poll_us,
                    observed_cadence_us: None,
                    rate_limited: false,
                }
            },
        ),
        settings: s.clone(),
        admitted_at_us: 0,
        capture_binding: CaptureBinding::unbound(),
    }
}

#[test]
fn actual_live_publication_advances_once_without_polling_receiver_or_rebasing_baseline() {
    let s = settings();
    let (mut r, rx) = owner(&s);
    publish(&r.audit, &s, 1);
    r.sync_audit_totals(rx.accepted(), rx.dropped(), rx.unbound());
    let saved = frame(&r, &s, 100);
    publish(&r.audit, &s, 2);
    let pending = rx.pending();
    let live = OpenInterestRebind {
        clock: (&rx).into(),
        ..replay(&r, 0)
    };
    let mut b = OpenInterestOwner::try_from((saved, &s, 100, live)).unwrap();
    assert_eq!(
        rx.pending(),
        pending,
        "validation cannot poll queued audit work"
    );
    assert_eq!(b.audit_accounted, 1);
    assert!(Arc::ptr_eq(&b.current_status, &r.current_status));
    assert!(Arc::ptr_eq(&b.history_supervisor, &r.history_supervisor));
    for _ in 0..2 {
        r.sync_audit_totals(rx.accepted(), rx.dropped(), rx.unbound());
        b.sync_audit_totals(rx.accepted(), rx.dropped(), rx.unbound());
        exact(&r, &b, &s, 100);
    }
    assert_eq!(b.history.received_rows, 2);
}

#[test]
fn wrong_installed_ingress_or_too_low_live_and_logical_clocks_fail_closed() {
    let s = settings();
    let (mut r, rx) = owner(&s);
    let (other, other_rx) = owner(&s);
    let saved = frame(&r, &s, 100);
    let wrong = OpenInterestRebind {
        audit: other.audit.clone(),
        clock: (&rx).into(),
        ..replay(&r, 0)
    };
    assert!(OpenInterestOwner::try_from((saved.clone(), &s, 100, wrong)).is_err());
    let wrong = OpenInterestRebind {
        clock: (&other_rx).into(),
        ..replay(&r, 0)
    };
    assert!(OpenInterestOwner::try_from((saved, &s, 100, wrong)).is_err());
    r.sync_audit_totals(5, 0, 0);
    let saved = frame(&r, &s, 100);
    for absolute in [0, 4] {
        assert!(
            OpenInterestOwner::try_from((saved.clone(), &s, 100, replay(&r, absolute))).is_err()
        );
    }
    let low = OpenInterestRebind {
        clock: (&rx).into(),
        ..replay(&r, 0)
    };
    assert!(OpenInterestOwner::try_from((saved.clone(), &s, 100, low)).is_err());
    let mut b = OpenInterestOwner::try_from((saved, &s, 100, replay(&r, 5))).unwrap();
    b.sync_audit_totals(6, 0, 0);
    assert_eq!(b.history.received_rows, 6);
}

#[test]
fn independent_owner_clock_cached_history_and_backward_core_assessment_are_not_refreshed() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.current_open_interest_bridge = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let (mut r, _rx) = owner(&s);
    for input in [
        item(&s, 1, 10, false, 10.0),
        item(&s, 2, 20, false, 12.0),
        item(&s, 1, 21, true, 100.0),
    ] {
        r.apply(&input, 30, None, LinkedRecorderState::RecordingDisabled);
    }
    r.refresh(90);
    r.refresh(40);
    r.sync_audit_totals(5, 0, 0);
    r.history.last_receive_time_us = 10;
    r.history.age_us = 7;
    let saved = frame(&r, &s, 100);
    assert_eq!(saved.assessed_at_us, 90);
    assert_eq!(saved.domain.snapshot.marked_quote_amount.observed_at_us, 40);
    assert_eq!(saved.domain.snapshot.history.received_rows, 0);
    assert_eq!(saved.history.received_rows, 5);
    assert_eq!(saved.history.age_us, 7);
    let mut b = OpenInterestOwner::try_from((saved.clone(), &s, 100, replay(&r, 5))).unwrap();
    assert_eq!(
        frame(&b, &s, 100),
        saved,
        "neither history nor age may be refreshed at export cut"
    );
    for input in [item(&s, 3, 31, false, 14.0), item(&s, 2, 20, false, 13.0)] {
        let a = r.apply(&input, 92, None, LinkedRecorderState::RecordingDisabled);
        let result = b.apply(&input, 92, None, LinkedRecorderState::RecordingDisabled);
        assert_eq!(a.continue_pipeline, result.continue_pipeline);
        assert_eq!(a.metrics, result.metrics);
        assert_eq!(a.context, result.context);
        exact(&r, &b, &s, 100);
    }
}

#[test]
fn disabled_owner_mark_and_history_reset_with_saturated_audit_baseline_remain_legal() {
    let s = settings();
    let (mut r, _rx) = owner(&s);
    r.apply(
        &item(&s, 1, 10, true, 100.0),
        20,
        None,
        LinkedRecorderState::RecordingDisabled,
    );
    assert!(!r.enabled);
    r.sync_audit_totals(u64::MAX, 0, 0);
    super::super::quality::apply_history_source(&mut r.history, &s, None);
    assert_eq!(r.history.received_rows, 0);
    assert_eq!(r.audit_accounted, u64::MAX);
    let saved = frame(&r, &s, 100);
    assert!(saved.domain.selected_mark.is_some());
    let mut b = OpenInterestOwner::try_from((saved, &s, 100, replay(&r, u64::MAX))).unwrap();
    b.sync_audit_totals(u64::MAX, u64::MAX, u64::MAX);
    r.sync_audit_totals(u64::MAX, u64::MAX, u64::MAX);
    exact(&r, &b, &s, 100);
    assert_eq!(b.history.received_rows, 0);
}

#[test]
fn full_owner_ledger_keeps_stale_capture_and_independent_raw_bits_without_counter_equations() {
    use super::super::history::HistoricalClassification;
    use v2_market_dataset::BaseCaptureRunId;
    let s = settings();
    let (mut r, _rx) = owner(&s);
    let capture = BaseCaptureRunId::new("old-a").unwrap();
    let mut input = item(&s, 1, 10, false, 0.0).observation;
    input.header.family = ObservationFamily::HistoricalOpenInterest;
    input.header.sample.source.route = SourceRoute::HistoricalOpenInterest;
    input.payload = ObservationPayload::HistoricalOpenInterest {
        open_interest_compatibility_base: -0.0,
        provider_reported_value: 0.0,
        provider_value_unit: ProviderReportedValueUnit::Unspecified,
        period: HistoricalOpenInterestPeriod::FiveMinutes,
        request_started_us: 10,
        request_sequence: 1,
        late_by_us: 0,
    };
    // Seed the actual ledger with the same classify->commit admission control used by its owner.
    let HistoricalClassification::Candidate(tuple) =
        r.history_ledger
            .classify(input, s.revision(), s.fingerprint(), Some(&capture))
    else {
        panic!("candidate");
    };
    r.history_ledger.commit(tuple);
    let saved = frame(&r, &s, 100);
    assert_eq!(saved.history.persisted_rows, 0);
    let b = OpenInterestOwner::try_from((saved.clone(), &s, 100, replay(&r, 0))).unwrap();
    assert_eq!(frame(&b, &s, 100), saved);
    assert_eq!(saved.history_ledger.capture, Some(capture));
    assert_eq!(
        saved.history_ledger.retained[0].unwrap().open_interest_bits,
        (-0.0f64).to_bits()
    );
    assert_eq!(
        saved.history_ledger.retained[0]
            .unwrap()
            .provider_value_bits,
        0.0f64.to_bits()
    );
}

#[test]
fn malformed_scope_policy_owner_clock_history_and_ledger_reject_before_owner_exposure() {
    let s = settings();
    let (r, _rx) = owner(&s);
    let good = frame(&r, &s, 100);
    type Mutate = fn(&mut OpenInterestShellState);
    for mutate in [
        |x: &mut OpenInterestShellState| x.schema_version += 1,
        |x| x.enabled = !x.enabled,
        |x| x.policy.freshness_us += 1,
        |x| x.assessed_at_us = 101,
        |x| x.domain.schema_version += 1,
        |x| x.history.source_queue_depth = 1,
        |x| x.history.last_receive_time_us = 101,
        |x| x.history.observed_cadence_us = Some(0),
        |x| x.history.limitations = LimitationSet::from_bits(1 << 63),
        |x| x.history_ledger.retained_len = 31,
    ] as [Mutate; 10]
    {
        let mut bad = good.clone();
        mutate(&mut bad);
        assert!(OpenInterestOwner::try_from((bad, &s, 100, replay(&r, 0))).is_err());
    }
    let mut changed = s.candidate().clone();
    changed.observation_policy.reference_queue_capacity += 1;
    let changed = SettingsPort::new().apply(changed).unwrap();
    assert!(OpenInterestOwner::try_from((good, &changed, 100, replay(&r, 0))).is_err());
}

#[test]
fn owner_clock_cannot_precede_current_retained_activity() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.current_open_interest_bridge = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let (mut r, _rx) = owner(&s);
    r.apply(
        &item(&s, 1, 20, false, 2.0),
        20,
        None,
        LinkedRecorderState::RecordingDisabled,
    );
    let mut bad = frame(&r, &s, 100);
    bad.assessed_at_us = 19;
    assert!(
        OpenInterestOwner::try_from((bad, &s, 100, replay(&r, 0))).is_err(),
        "owner clock must cover current retained activity"
    );
}

#[test]
fn owner_clock_must_cover_old_marked_input_retained_through_actual_overflow() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.current_open_interest_bridge = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let (mut r, _rx) = owner(&s);
    r.apply(
        &item(&s, 1, 20, false, 2.0),
        20,
        None,
        LinkedRecorderState::RecordingDisabled,
    );
    r.apply(
        &item(&s, 1, 80, true, 100.0),
        90,
        None,
        LinkedRecorderState::RecordingDisabled,
    );
    let mut earlier = item(&s, 1, 30, true, f64::MAX);
    earlier.observation.header.sample.source.source_generation = 2;
    r.apply(&earlier, 40, None, LinkedRecorderState::RecordingDisabled);
    let saved = frame(&r, &s, 100);
    assert_eq!(saved.domain.selected_mark.unwrap().0.receive_time_us, 30);
    assert_eq!(saved.domain.snapshot.marked_quote_amount.observed_at_us, 40);
    assert!(
        saved
            .domain
            .snapshot
            .marked_quote_amount
            .limitations
            .contains(LimitationCode::ArithmeticOverflow)
    );
    assert_eq!(
        saved
            .domain
            .snapshot
            .marked_inputs
            .unwrap()
            .mark
            .unwrap()
            .receive_time_us,
        80
    );
    let valid = OpenInterestOwner::try_from((saved.clone(), &s, 100, replay(&r, 0))).unwrap();
    exact(&r, &valid, &s, 100);
    let mut forged = saved;
    forged.assessed_at_us = 50;
    assert!(
        OpenInterestOwner::try_from((forged, &s, 100, replay(&r, 0))).is_err(),
        "old marked input alone exceeds forged owner clock"
    );
}

#[test]
fn later_independent_current_quality_and_history_metadata_are_not_owner_activity_clock() {
    let s = settings();
    let (mut r, _rx) = owner(&s);
    let mut quality = CurrentOpenInterestQuality::unavailable();
    quality.last_sample_us = 80;
    r.reducer.set_current_quality(quality);
    r.history.last_receive_time_us = 90;
    let saved = frame(&r, &s, 100);
    assert_eq!(saved.assessed_at_us, 0);
    let b = OpenInterestOwner::try_from((saved, &s, 100, replay(&r, 0))).unwrap();
    exact(&r, &b, &s, 100);
}

#[test]
fn fixed_owner_header_retains_actual_complete_settings_without_serialized_collaborators() {
    assert!(std::mem::size_of::<OpenInterestShellState>() < 16384);
    let s = settings();
    let (r, _rx) = owner(&s);
    let saved = frame(&r, &s, 0);
    assert!(Arc::ptr_eq(&saved.settings, &r.settings));
    assert!(Arc::ptr_eq(&saved.history_ledger.settings, &r.settings));
    let b = OpenInterestOwner::try_from((saved, &s, 0, replay(&r, 0))).unwrap();
    exact(&r, &b, &s, 0);
}

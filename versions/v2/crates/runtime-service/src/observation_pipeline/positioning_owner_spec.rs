//! Actual owner dispatch/publication with recording OFF and no exchange I/O.
use super::*;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress},
    mapper,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::sync::{RwLock, atomic::AtomicBool};
use v2_market_observation::{
    DataClass, IdentityProvenance, MarketFamily, Observation, ObservationAvailability as A,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity,
    SourceRoute, VenueId,
    positioning::{
        GlobalAccountRatioDetails,
        quality::{
            GlobalAccountQuality, GlobalAccountQualityKind as K, GlobalAccountSamplerTelemetry,
        },
    },
};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};
#[path = "positioning_owner_load_fixture.rs"]
mod load_fixture;
#[path = "positioning_recording_isolation_spec.rs"]
mod recording_isolation;
fn owner(enabled: bool) -> OwnerState {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.global_account_ratio_sampler = enabled;
    c.observation_policy.sampled_queue_capacity = 1;
    let settings = SettingsPort::new().apply(c).unwrap();
    let authority = CaptureBindingAuthority::default();
    let (ingress, receiver) =
        ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        authority.clone(),
        ingress.publication_gate(),
    );
    let context = ObservationOwnerContext {
        recording_root: None,
        base_recorder_status: None,
        current_open_interest_status: Arc::new(RwLock::new(None)),
        history_supervisor: Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
        audit_ingress: audit,
        audit_receiver,
        capture_authority: authority,
    };
    OwnerState::new(
        receiver,
        ingress,
        settings,
        ObservationCache::new(),
        Arc::new(AtomicBool::new(true)),
        context,
    )
}
fn observation(
    s: &SharedSettingsSnapshot,
    quality: bool,
) -> v2_market_observation::TypedObservation {
    let now = crate::now_us() - 1_000;
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::GlobalAccountRatio,
        if quality {
            IdentityProvenance::RouteConfigured
        } else {
            IdentityProvenance::PayloadVerified
        },
        1,
        s.revision(),
        s.fingerprint(),
    );
    let q = GlobalAccountQuality {
        assessment_sequence: 1,
        assessed_at_us: now,
        kind: K::Healthy,
        request_sequence: None,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
        unknown_lineage_overflows: 0,
        sampler_reason: None,
        telemetry: Some(GlobalAccountSamplerTelemetry {
            last_request_sequence: 1,
            requests: 1,
            rate_limits: 0,
            queue_capacity: 32,
            queue_depth: 0,
            queue_high_water: 1,
            dropped_outputs: 0,
            backoff_us: 0,
        }),
    };
    let header = ObservationHeader::new(
        if quality {
            DataClass::QualityMetadata
        } else {
            DataClass::ProviderAggregateSample
        },
        ObservationFamily::GlobalAccountRatio,
        ProviderSampleIdentity::new(source, 0, now, now).unwrap(),
        if quality {
            q.limitations()
        } else {
            Default::default()
        }
        .iter(),
    );
    Observation::new(
        header,
        if quality {
            ObservationPayload::GlobalAccountQuality(q)
        } else {
            ObservationPayload::GlobalAccountRatioDetails(GlobalAccountRatioDetails {
                long_short_ratio: 2.0,
                long_account_fraction: 0.6,
                short_account_fraction: 0.3,
                period_us: 300_000_000,
                period_end_us: now,
                request_started_us: now - 1,
                request_sequence: 1,
            })
        },
    )
}
fn process(state: &mut OwnerState, value: v2_market_observation::TypedObservation) {
    let item = mapper::direct_work_item(value, &state.settings).unwrap();
    assert_eq!(state.ingress.try_publish(item), IngressOutcome::Accepted);
    state.current = state.receiver.try_next();
    assert!(state.current.is_some());
    assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
}
#[test]
fn actual_owner_counts_only_facts_and_publishes_same_scope_without_recording() {
    let mut state = owner(true);
    let fact = observation(&state.settings, false);
    process(&mut state, fact);
    let quality = observation(&state.settings, true);
    process(&mut state, quality);
    let index = usize::from(ObservationFamily::GlobalAccountRatio.code() - 1);
    assert_eq!(state.families[index].observed, 1);
    assert_eq!(
        state.families[index].last_receive_time_us,
        fact.header.sample.receive_time_us
    );
    assert_eq!(state.families[index].last_sequence, 0);
    state.publish();
    let snapshot = state.cache.try_snapshot().unwrap();
    let global = snapshot.global_account.unwrap();
    assert_eq!(global.availability, A::Authoritative);
    assert_eq!(global.reported_receipts, 1);
    assert_eq!(global.distinct_periods, 1);
    assert_eq!(
        snapshot.families[index].telemetry.freshness_us,
        global.provider_age_us.unwrap()
    );
    assert_eq!(global.settings_revision, state.settings.revision());
    assert_eq!(global.settings_fingerprint, state.settings.fingerprint());
    assert!(state.recorder.recorder.is_none());
    let appendix =
        crate::observation_pipeline::status::encode_operator_appendix(&snapshot, None, 65_536)
            .unwrap();
    assert!(!appendix.is_empty());
    let hex = appendix.split(':').nth(2).unwrap();
    let bytes = hex
        .as_bytes()
        .chunks_exact(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    let text = String::from_utf8(bytes).unwrap();
    let fields = text
        .split(';')
        .find(|s| s.starts_with("ga1,"))
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    assert_eq!(fields.len(), 39);
    assert_eq!(fields[16], 2.0f64.to_bits().to_string());
    assert_eq!(fields[24], "BTCUSDT");
}
#[test]
fn actual_ingress_loss_revokes_only_published_global_value_authority() {
    let mut state = owner(true);
    let fact = observation(&state.settings, false);
    process(&mut state, fact);
    let item =
        mapper::direct_work_item(observation(&state.settings, true), &state.settings).unwrap();
    assert_eq!(
        state.ingress.try_publish(item.clone()),
        IngressOutcome::Accepted
    );
    assert_eq!(state.ingress.try_publish(item), IngressOutcome::Full);
    state.publish();
    let snapshot = state.cache.try_snapshot().unwrap();
    assert_eq!(
        snapshot.global_account.unwrap().availability,
        A::Unavailable
    );
    assert!(snapshot.global_account.unwrap().latest.is_some());
    assert_eq!(snapshot.families[0].observed, 0);
}
#[test]
fn disabled_actual_owner_preserves_optional_absence() {
    let mut state = owner(false);
    state.publish();
    let snapshot = state.cache.try_snapshot().unwrap();
    assert!(snapshot.global_account.is_none());
    assert!(
        crate::observation_pipeline::status::encode_operator_appendix(&snapshot, None, 65_536)
            .is_some()
    );
}

#[test]
fn active_f1_refuses_a_composite_capture_that_omits_its_state() {
    use crate::observation_pipeline::owner::continuation::{ParentCapture, ParentCaptureError};
    let state = owner(true);
    assert!(matches!(
        ParentCapture::try_from(&state),
        Err(ParentCaptureError::Invalid(
            "parent.f1_continuation_unsupported"
        ))
    ));
}

#[test]
fn publication_uses_one_assessment_for_generic_and_specialized_freshness() {
    use crate::observation_pipeline::{
        family_state::initial_families, positioning_owner::apply_publication,
    };
    use v2_market_observation::{LimitationCode as L, positioning::state::GlobalAccountState};
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    let settings = SettingsPort::new().apply(c).unwrap();
    let mut fact = observation(&settings, false);
    let budget = settings
        .candidate()
        .observation_policy
        .global_account_ratio_stale_after_us;
    if let ObservationPayload::GlobalAccountRatioDetails(ref mut v) = fact.payload {
        v.period_end_us = fact.header.sample.receive_time_us - budget - 1;
        fact.header.sample.event_time_us = v.period_end_us;
    }
    let now = crate::now_us();
    let mut owner = GlobalAccountState::new(settings.clone());
    assert!(owner.apply(fact, &settings, now));
    let mut snapshot = owner.snapshot(now);
    assert_eq!(snapshot.unwrap().availability, A::Stale);
    let mut family = initial_families(&settings).remove(usize::from(
        ObservationFamily::GlobalAccountRatio.code() - 1,
    ));
    family.availability = A::Authoritative;
    let (ingress, _receiver) = ObservationIngress::bounded(settings);
    let telemetry = ingress.snapshot();
    apply_publication(
        &mut snapshot,
        &mut family,
        telemetry
            .family(ObservationFamily::GlobalAccountRatio)
            .unwrap(),
    );
    assert_eq!(family.availability, A::Stale);
    assert!(family.limitations.contains(&L::StaleInput));
    family.limitations = Box::new([L::RecorderLoss]);
    family.availability = A::Partial;
    apply_publication(
        &mut snapshot,
        &mut family,
        telemetry
            .family(ObservationFamily::GlobalAccountRatio)
            .unwrap(),
    );
    assert_eq!(family.availability, A::Stale);
    assert!(family.limitations.contains(&L::RecorderLoss));
    assert!(!snapshot.unwrap().limitations.contains(L::RecorderLoss));
    snapshot.as_mut().unwrap().availability = A::Unavailable;
    family.availability = A::Partial;
    apply_publication(
        &mut snapshot,
        &mut family,
        telemetry
            .family(ObservationFamily::GlobalAccountRatio)
            .unwrap(),
    );
    assert_eq!(family.availability, A::Unavailable);
    assert!(family.limitations.contains(&L::RecorderLoss));
}

//! Actual owner unit, ingress and marked timer path with recording disabled.
use super::*;
use crate::observation_pipeline::{
    ingress::{IngressOutcome, ObservationIngress, liquidation_item_for_test as item},
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::sync::{RwLock, atomic::AtomicBool};
use v2_market_observation::{LimitationCode as L, ObservationAvailability as A, ObservationFamily};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
struct Fixture {
    state: OwnerState,
    _history: Arc<OpenInterestHistorySupervisor>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        super::super::shutdown_spec::shutdown(&mut self.state);
    }
}
fn fixture() -> Fixture {
    fixture_with_recording(false)
}
fn fixture_with_recording(recording: bool) -> Fixture {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = true;
    c.observation_policy.companion_recording_enabled = recording;
    c.observation_policy.liquidation_queue_capacity = 1;
    let settings = SettingsPort::new().apply(c).unwrap();
    let authority = CaptureBindingAuthority::default();
    let (ingress, receiver) =
        ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        authority.clone(),
        ingress.publication_gate(),
    );
    let history = Arc::new(OpenInterestHistorySupervisor::start().unwrap());
    let context = ObservationOwnerContext {
        recording_root: None,
        base_recorder_status: None,
        current_open_interest_status: Arc::new(RwLock::new(None)),
        history_supervisor: history.clone(),
        audit_ingress: audit,
        audit_receiver,
        capture_authority: authority,
    };
    let state = OwnerState::new(
        receiver,
        ingress,
        settings,
        ObservationCache::new(),
        Arc::new(AtomicBool::new(true)),
        context,
    );
    Fixture {
        state,
        _history: history,
    }
}
fn consume(state: &mut OwnerState) {
    state.current = state.receiver.try_next();
    assert!(state.current.is_some());
    assert!(state.process_current_unit(&mut |_| {}) == ProcessingDisposition::Continue);
}
#[test]
fn actual_accepted_rich_ingress_reaches_reducer_with_same_full_settings() {
    let mut f = fixture();
    let s = f.state.settings.clone();
    let now = crate::now_us() - 1000;
    assert_eq!(
        f.state.ingress.try_publish(item(&s, 1, now)),
        IngressOutcome::Accepted
    );
    consume(&mut f.state);
    let v = f.state.liquidation.view().unwrap();
    assert_eq!(v.sides[1].notional, Some(200.0));
    assert_eq!(v.retained_samples, 1);
    assert_eq!(v.source.unwrap().settings_fingerprint, s.fingerprint());
    assert_eq!(f.state.families[3].observed, 1);
    assert!(f.state.recorder.recorder.is_none());
}
#[test]
fn actual_recording_off_queue_loss_revokes_numbers_without_touching_another_family() {
    let mut f = fixture();
    let s = f.state.settings.clone();
    let now = crate::now_us() - 1000;
    let others = f.state.families[0].clone();
    assert_eq!(
        f.state.ingress.try_publish(item(&s, 1, now)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        f.state.ingress.try_publish(item(&s, 1, now + 1)),
        IngressOutcome::Full
    );
    consume(&mut f.state);
    let v = f.state.liquidation.view().unwrap();
    assert_eq!(v.sides[1].notional, None);
    assert!(v.limitations.contains(L::AdmissionLoss));
    assert_eq!(v.retained_samples, 1);
    assert_eq!(f.state.families[0], others);
    assert!(f.state.drain_losses(&mut |_| {}));
    assert!(
        f.state
            .liquidation
            .view()
            .unwrap()
            .limitations
            .contains(L::AdmissionLoss)
    );
}
#[test]
fn timer_mutation_is_inside_failure_marker_and_expiry_changes_no_provider_count() {
    let mut f = fixture();
    let s = f.state.settings.clone();
    let now = crate::now_us() - 1000;
    f.state.ingress.try_publish(item(&s, 1, now));
    consume(&mut f.state);
    let observed = f.state.families[3].observed;
    f.state.refresh_unit(
        now + s.candidate().liquidation_freshness_us + 1,
        &mut |_| {},
    );
    assert_eq!(f.state.liquidation.view().unwrap().availability, A::Stale);
    let expire = now + s.operation_profile().policy.fast_window_us;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.state.refresh_unit(expire, &mut |p| {
            if p == OwnerPoint::BeforeTimer {
                panic!("controlled marked liquidation timer interruption");
            }
        })
    }));
    assert!(result.is_err());
    assert!(f.state.timer_active);
    assert_eq!(f.state.liquidation.view().unwrap().retained_samples, 0);
    assert_eq!(f.state.families[3].observed, observed);
    f.state
        .recover_panic(result.unwrap_err(), "marked liquidation timer interrupted");
    assert!(!f.state.timer_active);
    assert!(f.state.failed);
}

#[test]
fn interrupted_timer_cannot_close_its_retained_liquidation_recorder_as_complete() {
    use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderSet, read_observation_family};
    let mut f = fixture_with_recording(true);
    let s = f.state.settings.clone();
    let root = std::env::temp_dir().join(format!(
        "v2-liquidation-marked-timer-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    assert!(!root.exists());
    let id = BaseCaptureRunId::new("liquidation-marked-timer").unwrap();
    let recorder =
        Arc::new(ObservationRecorderSet::start(root.clone(), s.clone(), id.clone(), 4, 2).unwrap());
    f.state.recorder.recorder = Some(recorder.clone());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.state.refresh_unit(crate::now_us(), &mut |point| {
            if point == OwnerPoint::BeforeTimer {
                panic!("controlled retained liquidation recorder interruption");
            }
        });
    }));
    assert!(result.is_err());
    assert!(Arc::ptr_eq(
        f.state.timer_recorder.as_ref().unwrap(),
        &recorder
    ));
    f.state.recover_panic(
        result.unwrap_err(),
        "retained liquidation timer interrupted",
    );
    f.state.recorder.recorder = None;
    let result = Arc::try_unwrap(recorder).ok().unwrap().close();
    assert!(
        result.is_err(),
        "interrupted liquidation accounting must prevent COMPLETE"
    );
    let stored = read_observation_family(
        &root,
        &id,
        s.revision(),
        s.fingerprint(),
        ObservationFamily::ForcedLiquidation,
    )
    .unwrap();
    assert!(
        stored.incomplete.is_some(),
        "actual liquidation capture must retain incomplete metadata"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn newer_loss_does_not_discard_an_already_accepted_older_raw_fact() {
    let mut f = fixture();
    let s = f.state.settings.clone();
    let now = crate::now_us() - 1000;
    assert_eq!(
        f.state.ingress.try_publish(item(&s, 1, now)),
        IngressOutcome::Accepted
    );
    let lost = item(&s, 2, now + 1);
    assert!(f.state.ingress.record_scoped_liquidation_loss(
        crate::observation_pipeline::mapper::loss_from_observation(&lost.observation),
        lost.observation.header.sample.source,
        &s
    ));
    f.state.refresh_unit(now + 2, &mut |_| {});
    consume(&mut f.state);
    assert_eq!(
        f.state.families[3].observed, 1,
        "original raw acceptance must survive derived generation retirement"
    );
    let v = f.state.liquidation.view().unwrap();
    assert_eq!(
        v.retained_samples, 0,
        "old raw input cannot enter replacement derived state"
    );
    assert!(v.limitations.contains(L::AdmissionLoss));
}

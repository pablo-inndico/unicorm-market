use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};
#[test]
fn every_capture_transition_survives_off_on_coalescing() {
    let authority = CaptureAuthority::default();
    let first = authority.observe(true);
    assert!(authority.allows_io(first));
    let off = authority.observe(false);
    let on = authority.observe(true);
    assert_ne!(first, off);
    assert_ne!(off, on);
    assert_ne!(first, on);
    assert!(!authority.matches(first));
    assert!(!authority.allows_io(off));
    assert!(authority.allows_io(on));
    assert_eq!(authority.observe(true), on);
}
#[test]
fn capture_epoch_exhaustion_is_sticky_and_cannot_reopen_io() {
    let authority = CaptureAuthority {
        state: AtomicU64::new(FAILED - 1),
    };
    authority.observe(false);
    assert_ne!(authority.token() & FAILED, 0);
    assert!(!authority.allows_io(authority.observe(true)));
}
#[test]
fn plan_gate_and_capture_epoch_jointly_linearize_admission() {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.global_account_ratio_sampler = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let authority = CaptureAuthority::default();
    let plan = PositioningPlan::new(s, authority.observe(true), None);
    let lease = plan.enter(&authority).expect("current authorized plan");
    authority.observe(false);
    assert!(plan.enter(&authority).is_none());
    drop(lease);
    plan.data_gate.close();
    assert!(plan.enter(&authority).is_none());
}

use super::super::{
    controller::Controller,
    controller_fixture::{self as fixture, FakeFactory},
    retirement::{Disposition, RETIREMENT_CAPACITY, RetirementLedger, TerminalEntry},
};
use crate::observation_pipeline::ingress::{ObservationIngress, ObservationReceiver};
use v2_market_observation::ObservationPayload;
fn setup(
    capacity: usize,
) -> (
    Controller,
    FakeFactory,
    Arc<CaptureAuthority>,
    v2_runtime_core::SharedSettingsSnapshot,
    ObservationReceiver,
) {
    let (_, s) = fixture::settings(capacity);
    let authority = Arc::new(CaptureAuthority::default());
    let factory = FakeFactory::default();
    let (ingress, rx) = ObservationIngress::bounded(s.clone());
    let plan = PositioningPlan::new(s.clone(), authority.observe(true), Some(ingress));
    let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
    controller.update_target(plan);
    (controller, factory, authority, s, rx)
}
fn drain(
    rx: &mut ObservationReceiver,
) -> Vec<crate::observation_pipeline::mapper::ObservationWorkItem> {
    let mut out = Vec::new();
    while let Some(v) = rx.try_next() {
        out.push(v);
    }
    out
}
#[test]
fn controller_starts_only_when_capture_is_enabled_and_delivers_original_data() {
    let (mut c, f, _, s, mut rx) = setup(32);
    c.tick(1_000);
    assert_eq!(f.counters().0, 1);
    drain(&mut rx);
    let req = f.emit(1_100, 2.5).unwrap();
    for n in 0..4 {
        c.tick(1_101 + n);
    }
    let items = drain(&mut rx);
    let data = items
        .iter()
        .find(|i| {
            matches!(
                i.observation.payload,
                ObservationPayload::GlobalAccountRatioDetails(_)
            )
        })
        .unwrap();
    assert!(Arc::ptr_eq(&data.settings, &s));
    assert_eq!(
        data.observation.header.sample.source.settings_revision,
        req.source_revision
    );
}
#[test]
fn controller_retains_one_pending_item_when_ingress_is_full_without_polling_it_away() {
    let (mut c, f, _, _, mut rx) = setup(1);
    c.tick(1_000);
    assert_eq!(f.counters().0, 1);
    f.emit(1_100, 2.0).unwrap();
    for n in 0..4 {
        c.tick(1_101 + n);
    }
    assert_eq!(c.pending_count(), 1);
    let polls = f.counters().2;
    c.tick(1_110);
    assert_eq!(f.counters().2, polls);
    drain(&mut rx);
    for n in 0..4 {
        c.tick(1_120 + n);
    }
    let items = drain(&mut rx);
    assert_eq!(
        items
            .iter()
            .filter(|i| matches!(
                i.observation.payload,
                ObservationPayload::GlobalAccountRatioDetails(_)
            ))
            .count(),
        1
    );
}
#[test]
fn control_off_retires_pending_before_custody_certification() {
    let (mut c, f, a, s, mut rx) = setup(1);
    c.tick(1_000);
    assert_eq!(f.counters().0, 1);
    let request = f.emit(1_100, 2.0).unwrap();
    for n in 0..4 {
        c.tick(1_101 + n);
    }
    assert_eq!(c.pending_count(), 1);
    let (ingress, _) = ObservationIngress::bounded(s.clone());
    c.update_target(PositioningPlan::new(s, a.observe(false), Some(ingress)));
    for n in 0..4 {
        c.tick(1_120 + n);
    }
    assert_eq!(f.counters().1, 1);
    assert!(c.summary().complete);
    assert_eq!(c.summary().unknown_incidents, 0);
    assert!(c.ledger().entries().any(|e| e.request == request));
    drain(&mut rx);
}
#[test]
fn retirement_window_is_fixed_and_never_overwrites_unclassified_entries() {
    let mut ledger = RetirementLedger::new();
    assert!(ledger.begin(3));
    let request = super::super::fixture::request(1);
    let entry = TerminalEntry {
        request,
        disposition: Disposition::SettingsSuperseded,
        request_started_us: None,
        received_at_us: None,
        period_end_us: None,
    };
    assert!(!ledger.begin(4));
    for ordinal in 1..=RETIREMENT_CAPACITY {
        let mut unique = entry;
        unique.request.request_sequence = ordinal as u64;
        assert!(ledger.append(unique));
    }
    let mut overflow = entry;
    overflow.request.request_sequence = RETIREMENT_CAPACITY as u64 + 1;
    assert!(!ledger.append(overflow));
    ledger.finish(0, false);
    assert!(!ledger.summary().complete);
    assert_eq!(ledger.entries().count(), RETIREMENT_CAPACITY);
    assert!(ledger.begin(4));
    let fixed = std::mem::size_of::<Controller>()
        + RETIREMENT_CAPACITY * std::mem::size_of::<Option<TerminalEntry>>()
        + std::mem::size_of::<super::super::supervisor::Shared>()
        + std::mem::size_of::<super::super::supervisor::Mailbox>()
        + 3 * super::super::ARC_OVERHEAD;
    println!("F1 bounded metadata sizeof sum bytes: {fixed}");
    assert!(fixed <= 65_536);
}

fn permanent_ack_failure_case(poison: bool) {
    let (mut c, f, _, _, mut rx) = setup(32);
    c.tick(1_000);
    drain(&mut rx);
    let request = f.emit(1_100, 2.5).unwrap();
    let response = *f.state.lock().unwrap().outputs.front().unwrap();
    let custody = c.custody();
    c.tick_observed(1_101, &mut || {
        if poison {
            let _ = std::panic::catch_unwind(|| {
                let _guard = custody.state.lock().unwrap();
                panic!("controlled acknowledgement poison");
            });
        } else {
            custody.acknowledge_response(&response).unwrap();
        }
    });
    for now in 1_102..1_106 {
        c.tick(now);
    }
    assert_eq!(
        drain(&mut rx)
            .iter()
            .filter(|i| matches!(
                i.observation.payload,
                ObservationPayload::GlobalAccountRatioDetails(_)
            ))
            .count(),
        1
    );
    assert_eq!(f.counters().1, 1, "permanent ack error must stop F1");
    assert!(
        c.ledger()
            .entries()
            .any(|e| e.request == request && e.disposition == Disposition::Accepted)
    );
    assert!(c.summary().classified);
    assert!(!c.summary().complete);
}
#[test]
fn permanent_ack_identity_failure_retires_without_republishing() {
    permanent_ack_failure_case(false);
}
#[test]
fn permanent_ack_poison_failure_retires_without_republishing() {
    permanent_ack_failure_case(true);
}

#[test]
fn exactly_ninety_eight_known_bindings_retire_completely_without_false_unknown() {
    let (mut c, f, _, s, mut rx) = setup(32);
    c.tick(1_000);
    drain(&mut rx);
    let started = f.state.lock().unwrap().latest.clone().unwrap();
    for ordinal in 1..=RETIREMENT_CAPACITY {
        let mut request = super::super::fixture::request(ordinal as u64);
        request.sampler_generation = started.generation;
        let p = started.custody.bind(request).unwrap();
        request.source_revision = p.source_revision;
        request.source_fingerprint = p.source_fingerprint;
        assert_eq!(p.source_revision, s.revision());
        started
            .custody
            .request_failed(request, super::super::GlobalAccountRequestFailure::Timeout);
    }
    let summary = c.stop();
    assert!(
        summary.complete,
        "all98 known bindings were drained: {summary:?}"
    );
    assert_eq!(summary.known, RETIREMENT_CAPACITY);
    assert_eq!(summary.unknown_incidents, 0);
}

#[test]
fn poisoned_custody_cannot_hide_behind_a_new_settings_arc() {
    let (mut c, factory, authority, settings, _) = setup(4);
    c.tick(1000);
    let custody = c.custody();
    let _ = std::panic::catch_unwind(|| {
        let _guard = custody.state.lock().unwrap();
        panic!("controlled custody poison before Apply");
    });
    let mut candidate = settings.candidate().clone();
    candidate.leverage = 2.0;
    let next = SettingsPort::new().apply(candidate).unwrap();
    let (ingress, _rx) = ObservationIngress::bounded(next.clone());
    c.update_target(PositioningPlan::new(next, authority.token(), Some(ingress)));
    c.tick(1001);
    assert_eq!(factory.counters().1, 1, "poison is permanent, not Busy");
    assert!(c.summary().classified);
    assert!(!c.summary().complete);
}

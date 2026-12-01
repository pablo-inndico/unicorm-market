use super::{ObservationOwner, OwnerInputs, startup::StartupPoint};
use crate::observation_pipeline::{
    cleanup::{ActorMonitor, CleanupRoot, ManagedActor, PayloadGate},
    completion::{JoinDisposition, OwnerCompletion, ledger::CompletionLedger},
    ingress::ObservationIngress,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    owner_context::ObservationOwnerContext,
    status::ObservationCache,
};
use std::{
    sync::{Arc, RwLock, mpsc},
    time::{Duration, Instant},
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

struct Fixture {
    actor: ManagedActor,
    child: ActorMonitor,
    completion: Arc<OwnerCompletion>,
    ingress: Option<ObservationIngress>,
    audit: Option<OpenInterestAuditIngress>,
    gate: PayloadGate,
}

fn start(recording: bool, observe: impl FnMut(StartupPoint) + Send + 'static) -> Fixture {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = recording;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let authority = CaptureBindingAuthority::default();
    let (ingress, receiver) =
        ObservationIngress::bounded_linked(settings.clone(), None, authority.clone());
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        authority.clone(),
        ingress.publication_gate(),
    );
    let (completion, publisher) = OwnerCompletion::pair(settings.clone(), CompletionLedger::new());
    let deadline = Instant::now() + Duration::from_secs(2);
    let (parent, child) = loop {
        if let Ok(root) = CleanupRoot::global()
            && let Some(pair) = root.reserve_pair()
        {
            break pair;
        }
        assert!(Instant::now() < deadline, "native startup fixture capacity");
        std::thread::yield_now();
    };
    let child_monitor = child.monitor();
    let gate = PayloadGate::new();
    let inputs = OwnerInputs {
        top_account_access: Default::default(),
        top_position_access: Default::default(),
        receiver,
        ingress: ingress.clone(),
        settings,
        cache: ObservationCache::new(),
        completion: completion.clone(),
        context: ObservationOwnerContext {
            recording_root: recording.then(std::env::temp_dir),
            base_recorder_status: None,
            current_open_interest_status: Arc::new(RwLock::new(None)),
            history_supervisor: Arc::new(OpenInterestHistorySupervisor::start().unwrap()),
            audit_ingress: audit.clone(),
            audit_receiver,
            capture_authority: authority,
        },
    };
    let actor = ObservationOwner::start_observed(
        inputs,
        parent,
        child,
        gate.try_acquire().unwrap(),
        [ingress.release_probe(), audit.release_probe()],
        publisher,
        observe,
    )
    .unwrap();
    Fixture {
        actor,
        child: child_monitor,
        completion,
        ingress: Some(ingress),
        audit: Some(audit),
        gate,
    }
}

fn wait_until(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "native startup recovery did not converge"
        );
        std::thread::yield_now();
    }
}

#[test]
fn every_partial_startup_unwind_keeps_both_roles_and_both_payload_fences() {
    for recording in [false, true] {
        for phase in [
            StartupPoint::DomainsReady,
            StartupPoint::ChildStored,
            StartupPoint::SnapshotStored,
            StartupPoint::OwnerStored,
        ] {
            let mut fixture = start(recording, move |point| {
                if point == phase {
                    panic!("controlled partial startup unwind");
                }
            });
            wait_until(|| fixture.actor.receipt().read().is_some());
            let parent = fixture.actor.receipt().read().unwrap();
            assert!(matches!(parent, JoinDisposition::Joined(exit) if exit.cleanup_complete()));
            assert!(parent.result().is_err());
            let child = fixture.child.receipt().read().unwrap();
            assert!(match child {
                JoinDisposition::Joined(exit) => exit.cleanup_complete(),
                JoinDisposition::NotSpawned(_) => true,
            });
            assert!(!fixture.completion.finished());
            assert!(fixture.gate.try_acquire().is_none());
            drop(fixture.ingress.take());
            assert!(
                !fixture.completion.finished(),
                "audit source still owns payload"
            );
            drop(fixture.audit.take());
            wait_until(|| fixture.completion.finished());
            wait_until(|| {
                if let Some(permit) = fixture.gate.try_acquire() {
                    permit.release();
                    true
                } else {
                    false
                }
            });
            assert!(fixture.completion.read().unwrap().result().is_err());
        }
    }
}

struct ReleaseOnDrop(Option<mpsc::Sender<()>>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

#[test]
fn detected_startup_failure_precedes_opaque_drop_and_never_claims_native_join() {
    struct BlockingDrop(mpsc::Sender<()>, mpsc::Receiver<()>);
    impl Drop for BlockingDrop {
        fn drop(&mut self) {
            let _ = self.0.send(());
            let _ = self.1.recv_timeout(Duration::from_secs(5));
        }
    }
    let (entered, wait_entered) = mpsc::channel();
    let (resume, wait_resume) = mpsc::channel();
    let release = ReleaseOnDrop(Some(resume));
    let mut payload = Some(BlockingDrop(entered, wait_resume));
    let mut fixture = start(true, move |point| {
        if point == StartupPoint::ChildStored {
            std::panic::panic_any(payload.take().unwrap());
        }
    });
    wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(fixture.completion.failure().has_failure());
    assert!(fixture.actor.receipt().read().is_none());
    assert!(!fixture.completion.finished());
    drop(fixture.ingress.take());
    drop(fixture.audit.take());
    assert!(fixture.gate.try_acquire().is_none());
    drop(release);
    wait_until(|| fixture.completion.finished());
    assert!(fixture.actor.receipt().read().is_some());
}

use super::*;
use crate::observation_pipeline::completion::{
    OwnerCompletion, ReleaseProbe,
    ledger::{CompletionLedger, LedgerRead},
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

#[test]
fn joined_but_unrecovered_child_cannot_authorize_parent_completion_or_payload_release() {
    let root = CleanupRoot::isolated(2);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let ledger = CompletionLedger::new();
    let (status, publisher) = OwnerCompletion::pair(settings, ledger.clone());
    let gate = PayloadGate::new();
    let permit = gate.try_acquire().unwrap();
    let (probe_a, release_a) = ReleaseProbe::pair();
    let (probe_b, release_b) = ReleaseProbe::pair();
    release_a.publish_after_teardown();
    release_b.publish_after_teardown();
    let (parent, child) = root.reserve_pair().unwrap();
    let child = child
        .spawn(jobs::JobPolicy::Leaf, |_| {
            ActorExit::incomplete(BoundedFailure::new("child returned without recovery"))
        })
        .unwrap();
    let parent = parent
        .spawn(
            jobs::JobPolicy::owner(publisher, &child, permit, [probe_a, probe_b]),
            |_| ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test()),
        )
        .unwrap();
    spin(&root, || {
        parent.receipt().read().is_some() && child.receipt().read().is_some()
    });
    // Both native handles really joined. Additional scanner turns cannot turn
    // an incomplete child's immutable outcome into proof of recovered resources.
    for _ in 0..4 {
        root.step();
    }
    let finished = status.finished();
    let wrongly_released = gate.try_acquire();
    let counters = match ledger.try_snapshot() {
        LedgerRead::Ready(snapshot) => snapshot,
        LedgerRead::Delayed => panic!("isolated completion ledger cannot be busy"),
    };
    assert!(
        !finished,
        "actual child join was mistaken for completed child recovery"
    );
    assert!(
        wrongly_released.is_none(),
        "incomplete child released the single payload permit"
    );
    assert!(
        status.read().is_none(),
        "terminal parent disposition was fabricated"
    );
    assert_eq!(counters.completed_owners, 0);
    assert_eq!(counters.detected_failed_owners, 1);
}

#[test]
fn reserved_child_monitor_precedes_parent_spawn_and_pre_spawn_stop_is_not_reset() {
    let root = CleanupRoot::isolated(2);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (status, publisher) = OwnerCompletion::pair(settings, CompletionLedger::new());
    let gate = PayloadGate::new();
    let (probe_a, release_a) = ReleaseProbe::pair();
    let (probe_b, release_b) = ReleaseProbe::pair();
    release_a.publish_after_teardown();
    release_b.publish_after_teardown();
    let (mut parent, child) = root.reserve_pair().unwrap();
    let publication = crate::observation_pipeline::ingress::gate::PublicationGate::default();
    parent.bind_gate(publication.clone());
    let monitor = child.monitor();
    monitor.request_stop();
    let policy = jobs::JobPolicy::from_reserved_child(
        publisher,
        &monitor,
        gate.try_acquire().unwrap(),
        [probe_a, probe_b],
    );
    let expected = monitor.clone();
    let parent = parent
        .spawn(policy, move |_| {
            let child = child
                .spawn(jobs::JobPolicy::Leaf, |running| {
                    ActorExit::after_cleanup(
                        if running.load(Ordering::Acquire) {
                            Err(BoundedFailure::new("pre-spawn stop reset"))
                        } else {
                            Ok(())
                        },
                        RecoveryWitness::for_test(),
                    )
                })
                .unwrap();
            assert!(Arc::ptr_eq(expected.receipt(), child.receipt()));
            while expected.receipt().read().is_none() {
                std::thread::yield_now();
            }
            ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
        })
        .unwrap();
    spin(&root, || status.finished());
    assert!(status.read().unwrap().result().is_ok());
    assert!(!monitor.is_running());
    parent.request_stop();
    assert!(
        publication.is_closed(),
        "bound small parent control did not close admission"
    );
    gate.try_acquire().unwrap().release();
    assert_eq!(root.free_slots(), 2);
}

#[test]
fn cancelled_parent_after_allocation_requires_child_disposition_and_both_real_destruction_fences() {
    use crate::observation_pipeline::{
        ingress::ObservationIngress,
        open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    };
    let root = CleanupRoot::isolated(2);
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
    let (audit, audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        4,
        CaptureBindingAuthority::default(),
        ingress.publication_gate(),
    );
    let (completion, publisher) = OwnerCompletion::pair(settings, CompletionLedger::new());
    let gate = PayloadGate::new();
    let (mut parent, child) = root.reserve_pair().unwrap();
    parent.bind_gate(ingress.publication_gate());
    let child_monitor = child.monitor();
    let parent_receipt = parent.receipt();
    let policy = jobs::JobPolicy::from_reserved_child(
        publisher,
        &child_monitor,
        gate.try_acquire().unwrap(),
        [ingress.release_probe(), audit.release_probe()],
    );
    // Exactly model failed native spawn destroying its closure: no actor exists,
    // but the child reservation and already allocated receivers must be owned.
    let failure = parent.spawn_with_factory(policy, move |_| {
        drop((receiver, audit_receiver, child));
        Err(std::io::Error::other(
            "controlled native parent spawn failure",
        ))
    });
    assert!(failure.is_err());
    spin(&root, || {
        parent_receipt.read().is_some() && child_monitor.receipt().read().is_some()
    });
    assert!(matches!(
        parent_receipt.read(),
        Some(JoinDisposition::NotSpawned(Err(_)))
    ));
    assert!(!completion.finished());
    assert!(gate.try_acquire().is_none());
    drop(ingress);
    root.step();
    assert!(
        !completion.finished(),
        "cancelled audit allocation is still source-owned"
    );
    drop(audit);
    spin(&root, || completion.finished());
    assert!(matches!(
        completion.read(),
        Some(JoinDisposition::NotSpawned(Err(_)))
    ));
    gate.try_acquire().unwrap().release();
    assert_eq!(root.free_slots(), 2);
}

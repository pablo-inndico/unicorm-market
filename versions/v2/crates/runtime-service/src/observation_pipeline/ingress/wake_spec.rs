use super::*;
use std::sync::mpsc::{self, TryRecvError};

#[test]
fn notification_before_binding_is_retained_until_owner_checks() {
    let wake = OwnerWake::default();
    wake.notify();
    wake.bind_current().unwrap();
    assert!(wake.take_pending(), "pre-bind notification was lost");
    assert!(!wake.take_pending());
}

#[test]
fn repeated_notifications_coalesce_into_one_pending_hint() {
    let wake = OwnerWake::default();
    for _ in 0..10_000 {
        wake.notify();
    }
    assert!(
        wake.take_pending(),
        "accepted hints must survive coalescing"
    );
    assert!(
        !wake.take_pending(),
        "a hint is not a count or an unbounded backlog"
    );
}

#[test]
fn binding_is_idempotent_on_the_actual_owner() {
    let wake = OwnerWake::default();
    assert_eq!(wake.bind_current(), Ok(()));
    assert_eq!(wake.bind_current(), Ok(()));
    assert_eq!(wake.owner.get().unwrap().id(), thread::current().id());
}

#[test]
fn accepted_send_preserves_payload_and_notifies() {
    let wake = Arc::new(OwnerWake::default());
    let (sender, receiver) = mpsc::sync_channel(1);
    let sender = WakeSender::new(sender, wake.clone());
    assert_eq!(sender.try_send(41), Ok(()));
    assert!(
        wake.take_pending(),
        "successful admission did not signal the owner"
    );
    assert_eq!(receiver.try_recv(), Ok(41));
    assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
}

#[test]
fn full_send_returns_original_item_without_false_hint() {
    let wake = Arc::new(OwnerWake::default());
    let (sender, receiver) = mpsc::sync_channel(1);
    let sender = WakeSender::new(sender, wake.clone());
    assert_eq!(sender.try_send(1), Ok(()));
    wake.take_pending();
    assert_eq!(sender.try_send(2), Err(TrySendError::Full(2)));
    assert!(
        !wake.take_pending(),
        "full admission invented accepted work"
    );
    assert_eq!(receiver.try_recv(), Ok(1));
}

#[test]
fn disconnected_send_returns_original_item_without_false_hint() {
    let wake = Arc::new(OwnerWake::default());
    let (sender, receiver) = mpsc::sync_channel(1);
    let sender = WakeSender::new(sender, wake.clone());
    drop(receiver);
    assert_eq!(sender.try_send(97), Err(TrySendError::Disconnected(97)));
    assert!(!wake.take_pending());
}

#[test]
fn pending_hint_survives_native_token_consumed_by_other_code() {
    let wake = OwnerWake::default();
    wake.bind_current().unwrap();
    wake.notify();
    // Unknown library code can consume a native token before final preparation.
    thread::park_timeout(std::time::Duration::ZERO);
    assert!(
        wake.take_pending(),
        "native token cannot replace the persistent hint"
    );
    assert!(!wake.take_pending());
}

#[test]
fn maintenance_policy_keeps_existing_canonical_microseconds() {
    assert_eq!(MAINTENANCE_WAIT_US, 1_000);
    assert!(!OwnerWake::default().take_pending());
}

mod integration {
    use super::*;
    use crate::observation_pipeline::ingress::liquidation_loss::spec::{item, settings};
    use crate::observation_pipeline::ingress::{
        IngressOutcome, ObservationIngress, gate::PublicationGate,
    };

    #[test]
    fn direct_gate_close_notifies_without_claiming_publisher_completion() {
        let wake = Arc::new(OwnerWake::default());
        let gate = PublicationGate::with_wake(&wake);
        let lease = gate.try_enter().unwrap();
        gate.close();
        assert!(
            wake.take_pending(),
            "direct cleanup gate close did not signal owner"
        );
        assert!(!gate.is_closed_and_idle());
        drop(lease);
        assert!(gate.is_closed_and_idle());
    }

    #[test]
    fn last_closed_publisher_notifies_again_after_close_hint_is_consumed() {
        let wake = Arc::new(OwnerWake::default());
        let gate = PublicationGate::with_wake(&wake);
        let first = gate.try_enter().unwrap();
        let last = gate.try_enter().unwrap();
        gate.close();
        wake.take_pending();
        drop(first);
        assert!(
            !wake.take_pending(),
            "nonfinal release invented completion hint"
        );
        drop(last);
        assert!(
            wake.take_pending(),
            "last closed publisher failed to re-notify"
        );
        assert!(gate.is_closed_and_idle());
    }

    #[test]
    fn open_lease_release_never_invents_close_notification() {
        let wake = Arc::new(OwnerWake::default());
        let gate = PublicationGate::with_wake(&wake);
        drop(gate.try_enter().unwrap());
        assert!(!wake.take_pending());
        assert!(!gate.is_closed());
    }

    #[test]
    fn actual_ingress_acceptance_signals_its_receiver_and_keeps_full_snapshot() {
        let settings = settings(true, 2);
        let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
        assert_eq!(
            ingress.try_publish(item(&settings, 1, 100)),
            IngressOutcome::Accepted
        );
        assert!(
            receiver.wake.take_pending(),
            "actual family sender is not wired to owner"
        );
        let received = receiver.try_next().unwrap();
        assert!(Arc::ptr_eq(&settings, &received.settings));
        assert!(receiver.try_next().is_none());
    }

    #[test]
    fn actual_ingress_close_signals_its_receiver_without_buffer_mutation() {
        let (ingress, mut receiver) = ObservationIngress::bounded(settings(true, 2));
        ingress.close();
        assert!(
            receiver.wake.take_pending(),
            "global gate is not wired to owner"
        );
        assert!(ingress.publishers_finished());
        assert!(receiver.try_next().is_none());
    }

    #[test]
    fn new_activation_has_independent_pending_hint_and_owner_binding() {
        let settings = settings(true, 2);
        let (_old_ingress, old) = ObservationIngress::bounded(settings.clone());
        let (_new_ingress, new) = ObservationIngress::bounded(settings);
        assert!(!Arc::ptr_eq(&old.wake, &new.wake));
        old.wake.notify();
        assert!(old.wake.take_pending());
        assert!(!new.wake.take_pending());
        old.bind_owner().unwrap();
        assert!(new.wake.owner.get().is_none());
    }
}

mod close_spec {
    use super::*;
    use crate::observation_pipeline::ingress::gate::PublicationGate;

    #[test]
    fn repeated_close_stays_quiet_but_last_closed_publisher_signals() {
        let wake = Arc::new(OwnerWake::default());
        let gate = PublicationGate::with_wake(&wake);
        let lease = gate.try_enter().unwrap();
        gate.close();
        assert!(wake.take_pending(), "first close must notify");
        gate.close();
        assert!(
            !wake.take_pending(),
            "repeated close would self-wake shutdown forever"
        );
        assert!(!gate.is_closed_and_idle());
        drop(lease);
        assert!(
            wake.take_pending(),
            "last closed publisher must still notify"
        );
        assert!(gate.is_closed_and_idle());
    }
}

use super::*;
use ledger::{CompletionLedger, LedgerRead};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}

#[test]
fn owner_failure_survives_late_success_and_replacement_with_exact_settings_arc() {
    let settings = settings();
    let ledger = CompletionLedger::new();
    let (owner, mut publisher) = OwnerCompletion::pair(settings.clone(), ledger.clone());
    owner.record_failure(BoundedFailure::new("whole cleanup deadline"));
    assert!(publisher.try_publish_detected());
    assert!(!owner.finished());
    let joined = JoinDisposition::Joined(ActorExit::after_cleanup(
        Ok(()),
        RecoveryWitness::for_test(),
    ));
    assert!(publisher.try_complete(joined));
    assert!(owner.finished());
    assert_eq!(
        owner.read().unwrap().result(),
        Err(BoundedFailure::new("whole cleanup deadline"))
    );
    assert!(publisher.try_complete(joined));
    let (healthy, mut next) = OwnerCompletion::pair(settings.clone(), ledger.clone());
    assert!(next.try_complete(joined));
    assert!(healthy.read().unwrap().result().is_ok());
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("coherent ledger unavailable");
    };
    assert_eq!(snapshot.completed_owners, 2);
    assert_eq!(snapshot.joined_owners, 2);
    assert_eq!(snapshot.not_spawned_owners, 0);
    assert_eq!(snapshot.detected_failed_owners, 1);
    assert_eq!(snapshot.failed_completed_owners, 1);
    let first = snapshot.first_failure.unwrap();
    assert!(Arc::ptr_eq(&first.settings, &settings));
    assert_eq!(first.reason.as_str(), "whole cleanup deadline");
}

#[test]
fn owner_publisher_defers_without_publishing_finished_when_ledger_is_contended() {
    let ledger = CompletionLedger::new();
    let (owner, mut publisher) = OwnerCompletion::pair(settings(), ledger.clone());
    let cancelled = JoinDisposition::NotSpawned(Err(BoundedFailure::new("spawn failed")));
    ledger.with_lock_for_test(|| {
        assert!(!publisher.try_complete(cancelled));
        assert!(!owner.finished());
        assert!(owner.read().is_none());
        assert!(matches!(ledger.try_snapshot(), LedgerRead::Delayed));
    });
    assert!(publisher.try_complete(cancelled));
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("ledger unavailable");
    };
    assert_eq!(
        snapshot.joined_owners, 0,
        "NotSpawned cannot become a fake native join"
    );
    assert_eq!(snapshot.not_spawned_owners, 1);
    assert_eq!(snapshot.failed_completed_owners, 1);
}

#[test]
fn actual_join_without_recovery_witness_remains_pending_with_failure() {
    let ledger = CompletionLedger::new();
    let (owner, mut publisher) = OwnerCompletion::pair(settings(), ledger.clone());
    assert!(
        !publisher.try_complete(JoinDisposition::Joined(ActorExit::incomplete(
            BoundedFailure::new("recovery pending")
        )))
    );
    assert!(owner.failure().has_failure());
    assert!(!owner.finished());
    assert!(owner.read().is_none());
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("ledger unavailable");
    };
    assert_eq!(snapshot.completed_owners, 0);
}

#[test]
fn poisoned_ledger_is_recovered_as_explicit_failure_without_faking_success() {
    let ledger = CompletionLedger::new();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || ledger.with_lock_for_test(|| panic!("controlled ledger poison"))
        ))
        .is_err()
    );
    let (owner, mut publisher) = OwnerCompletion::pair(settings(), ledger.clone());
    assert!(publisher.try_complete(JoinDisposition::NotSpawned(Ok(()))));
    assert_eq!(
        owner.read().unwrap().result(),
        Err(BoundedFailure::new("owner completion ledger poisoned"))
    );
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("owned poisoned ledger must remain readable");
    };
    assert!(snapshot.poisoned);
    assert_eq!(snapshot.completed_owners, 1);
    assert_eq!(snapshot.failed_completed_owners, 1);
    assert_eq!(snapshot.detected_failed_owners, 1);
}

#[test]
fn ledger_counters_saturate_and_replacements_do_not_accumulate_owner_history() {
    let settings = settings();
    let ledger = CompletionLedger::new();
    ledger.seed_saturated_for_test(settings.clone());
    for index in 0..1_000 {
        let (owner, mut publisher) = OwnerCompletion::pair(settings.clone(), ledger.clone());
        let reason = BoundedFailure::new("later failure");
        let outcome = if index % 2 == 0 {
            JoinDisposition::NotSpawned(Err(reason))
        } else {
            JoinDisposition::Joined(ActorExit::after_cleanup(
                Err(reason),
                RecoveryWitness::for_test(),
            ))
        };
        assert!(publisher.try_complete(outcome));
        owner.record_failure(BoundedFailure::new("too late"));
        assert_eq!(owner.read().unwrap().result(), Err(reason));
    }
    let LedgerRead::Ready(snapshot) = ledger.try_snapshot() else {
        panic!("ledger unavailable");
    };
    assert_eq!(snapshot.completed_owners, u64::MAX);
    assert_eq!(snapshot.joined_owners, u64::MAX);
    assert_eq!(snapshot.not_spawned_owners, u64::MAX);
    assert_eq!(snapshot.detected_failed_owners, u64::MAX);
    assert_eq!(snapshot.failed_completed_owners, u64::MAX);
    let first = snapshot.first_failure.unwrap();
    assert_eq!(first.reason.as_str(), "original");
    assert!(Arc::ptr_eq(&first.settings, &settings));
    assert!(std::mem::size_of::<ledger::LedgerSnapshot>() <= 4_096);
}
#[test]
fn diagnostic_coherence_rejects_inconsistent_counters_but_not_a_retained_previous_failure() {
    use super::ledger::{FirstOwnerFailure, LedgerSnapshot};
    let mut snapshot = LedgerSnapshot::default();
    assert!(snapshot.is_coherent());
    snapshot.completed_owners = 1;
    assert!(!snapshot.is_coherent());
    snapshot.joined_owners = 1;
    assert!(snapshot.is_coherent());
    snapshot.detected_failed_owners = 1;
    assert!(!snapshot.is_coherent());
    snapshot.first_failure = Some(FirstOwnerFailure {
        settings: v2_runtime_core::SettingsPort::new()
            .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
            .unwrap(),
        reason: super::BoundedFailure::new("original retired owner's failure"),
    });
    assert!(
        snapshot.is_coherent(),
        "past failure is diagnostic, not a global family veto"
    );
    snapshot.poisoned = true;
    assert!(!snapshot.is_coherent());
}

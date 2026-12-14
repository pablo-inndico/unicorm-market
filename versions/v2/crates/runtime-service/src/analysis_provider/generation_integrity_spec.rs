//! New-only native generation proofs; artificial clocks, original saved Settings.
use super::*;
#[path = "../book_analysis/learning/repair_fixture_spec.rs"]
mod fixture;
use fixture::{START, World};
#[path = "generation_integrity_spec/pending.rs"]
mod pending;

fn warm() -> (World, u64) {
    let mut w = World::new();
    let mut at = START;
    for i in 0..=25 {
        at = w.tick(i, true);
    }
    assert_eq!(w.s.fingerprint(), 9736351449346336694);
    (w, at)
}
fn finish(w: &mut World, at: u64, complete: bool, applied: u64, observed: u64) {
    w.owner.begin();
    w.owner
        .finish_publication(&w.stage, at, complete, applied, observed);
}
fn loss(w: &mut World, at: u64) {
    drop(w.reader.revoke());
    w.stage.observe_loss(at, 1);
    *w.native.try_write().unwrap() = w.stage.snapshot().clone();
}

#[test]
fn native_generation_integrity_deferred_work_preserves_lineage_clocks_and_full_settings() {
    let (mut w, _) = warm();
    let at = w.tick(26, true);
    let before = w.reader.read(&w.s, at).unwrap();
    let epoch = w.owner.epoch;
    for _ in 0..100 {
        finish(&mut w, at, false, 0, 0);
        assert!(w.reader.read(&w.s, at).is_none());
    }
    assert_eq!(
        w.owner.epoch, epoch,
        "work retries are not new source losses"
    );
    finish(&mut w, at + 1, true, 0, 0);
    let after = w.reader.read(&w.s, at + 1).unwrap();
    assert!(Arc::ptr_eq(&after.input.settings, &w.s));
    assert!(Arc::ptr_eq(w.stage.settings_snapshot().unwrap(), &w.s));
    let foreign = Arc::new((*w.s).clone());
    assert!(w.reader.read(&foreign, at + 1).is_none());
    let old = before.input.evidence.as_ref().unwrap();
    let new = after.input.evidence.as_ref().unwrap();
    let a = &old.executed.as_ref().unwrap().current;
    let b = &new.executed.as_ref().unwrap().current;
    assert_eq!(a.current.generation, b.current.generation);
    assert_eq!(a.current.sequence, b.current.sequence);
    assert_eq!(a.event_at_us, b.event_at_us);
    assert_eq!(a.received_at_us, b.received_at_us);
    assert_eq!(a.calculated_at_us, b.calculated_at_us);
    assert!(Arc::ptr_eq(
        old.liquidity.as_ref().unwrap().previous.as_ref().unwrap(),
        new.liquidity.as_ref().unwrap().previous.as_ref().unwrap(),
    ));
    assert_eq!(old.snapshot.generated_at_us, new.snapshot.generated_at_us);
}

#[test]
fn native_generation_integrity_pending_loss_advances_once_but_keeps_lineages_cleared() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    loss(&mut w, at + 1);
    for i in 0..20 {
        let observed = at + 10 + i * 10;
        pending::observe_without_ack(&mut w, observed);
        finish(&mut w, observed + 2, true, 0, 0);
        assert!(w.owner.flow.last.is_none());
        assert!(w.owner.pair.last.is_none());
        assert!(w.reader.read(&w.s, at + 1).is_none());
    }
    assert_eq!(
        w.owner.epoch,
        epoch + 1,
        "one persistent boundary must advance once"
    );
    let next = w.tick(26, true);
    let read = w.reader.read(&w.s, next).unwrap();
    assert!(read.input.context.is_some());
    assert!(read.input.evidence.as_ref().unwrap().executed.is_none());
    assert_eq!(w.owner.epoch, epoch + 1);
}

#[test]
fn native_generation_integrity_distinct_unacknowledged_losses_remain_distinct() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    for boundary in 1..=2 {
        loss(&mut w, at + boundary);
        for _ in 0..10 {
            finish(&mut w, at + boundary, true, 0, 0);
        }
        assert_eq!(w.owner.epoch, epoch + boundary);
    }
}

#[test]
fn native_generation_integrity_acknowledgement_cannot_hide_a_new_native_loss() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    loss(&mut w, at + 1);
    w.owner.prepare_loss_scan();
    w.owner.losses_drained();
    finish(&mut w, at + 1, true, 0, 0);
    assert_eq!(w.owner.epoch, epoch + 1);
    assert!(w.owner.flow.last.is_none());
    assert!(w.owner.pair.previous.is_none());
    assert!(w.reader.read(&w.s, at + 1).is_none());
}

#[test]
fn native_generation_integrity_unknown_overflow_remains_conservative_and_idempotent() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    for _ in 0..10 {
        finish(&mut w, at + 1, true, 0, 1);
        assert!(w.owner.flow.last.is_none());
        assert!(w.owner.pair.last.is_none());
        assert!(w.reader.read(&w.s, at + 1).is_none());
    }
    assert_eq!(w.owner.epoch, epoch + 1);
}

#[test]
fn native_generation_integrity_late_applied_overflow_cannot_bridge_a_calculator_reset() {
    let (mut w, at) = warm();
    loss(&mut w, at + 1);
    finish(&mut w, at + 1, true, 0, 0);
    w.tick(26, true);
    assert!(w.owner.flow.last.is_some());
    let epoch = w.owner.epoch;
    // A native overflow reset after persistent loss was already acknowledged.
    w.stage.observe_loss(at + 5_000_001, 1);
    *w.native.try_write().unwrap() = w.stage.snapshot().clone();
    finish(&mut w, at + 5_000_001, true, 1, 1);
    assert!(
        w.owner.flow.last.is_none(),
        "a reset receipt revokes the old flow start"
    );
    assert!(w.owner.pair.last.is_none());
    assert_eq!(w.owner.epoch, epoch + 1);
}

#[test]
fn native_generation_integrity_metadata_contention_never_changes_source_epoch() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    let shared = w.reader.shared.clone();
    let held = shared.metadata.try_write().unwrap();
    for _ in 0..100 {
        finish(&mut w, at, true, 0, 0);
    }
    assert!(w.reader.read(&w.s, at).is_none());
    assert_eq!(w.owner.epoch, epoch);
    drop(held);
    assert!(
        w.reader.read(&w.s, at).is_none(),
        "failed metadata write must leave a fence mismatch"
    );
    finish(&mut w, at + 1, true, 0, 0);
    assert!(w.reader.read(&w.s, at + 1).is_some());
}

#[test]
fn native_generation_integrity_raw_book_replacement_keeps_real_pair_epochs() {
    let mut w = World::new();
    for i in 0..=23 {
        w.tick(i, true);
    }
    let epoch = w.owner.epoch;
    let at = w.tick(24, true);
    let first = w.reader.read(&w.s, at).unwrap();
    assert!(first.input.evidence.as_ref().unwrap().liquidity.is_none());
    assert_eq!(
        w.owner.epoch, epoch,
        "a book replacement alone is not a flow reset"
    );
    w.tick(25, true);
    let at = w.tick(26, true);
    let second = w.reader.read(&w.s, at).unwrap();
    let pair = second
        .input
        .evidence
        .as_ref()
        .unwrap()
        .liquidity
        .as_ref()
        .unwrap();
    assert_eq!(pair.current.current.generation, 3);
    assert_eq!(pair.previous.as_ref().unwrap().current.generation, 3);
    assert_eq!(
        second
            .input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .current
            .generation,
        1
    );
}

#[test]
fn native_generation_integrity_legacy_unknown_work_remains_fail_closed() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    for _ in 0..10 {
        w.owner.begin();
        w.owner.finish(&w.stage, at, false);
        assert!(w.reader.read(&w.s, at).is_none());
    }
    assert_eq!(w.owner.epoch, epoch + 1);
    assert!(w.owner.flow.last.is_none());
}

#[test]
fn native_generation_integrity_overflow_application_recovery_and_next_episode() {
    let (mut w, at) = warm();
    let epoch = w.owner.epoch;
    finish(&mut w, at, true, 0, 1);
    pending::observe_without_ack(&mut w, at + 10);
    finish(&mut w, at + 12, true, 0, 1);
    assert!(w.owner.flow.last.is_none());
    assert_eq!(w.owner.epoch, epoch + 1);
    pending::observe_without_ack(&mut w, at + 20);
    w.stage.observe_loss(at + 23, 1);
    *w.native.try_write().unwrap() = w.stage.snapshot().clone();
    finish(&mut w, at + 23, true, 1, 1);
    assert!(w.owner.flow.last.is_none());
    assert_eq!(
        w.owner.epoch,
        epoch + 1,
        "applying the open overflow must not double-count it"
    );
    pending::observe_without_ack(&mut w, at + 30);
    finish(&mut w, at + 32, true, 1, 1);
    assert!(w.reader.read(&w.s, at + 32).is_some());
    assert!(w.owner.flow.last.is_some());
    finish(&mut w, at + 33, true, 1, 2);
    assert_eq!(w.owner.epoch, epoch + 2);
    assert!(w.owner.flow.last.is_none());
}

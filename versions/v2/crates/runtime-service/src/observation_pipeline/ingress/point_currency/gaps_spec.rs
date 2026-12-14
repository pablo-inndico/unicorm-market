use super::*;
use crate::observation_pipeline::ingress::point_currency::{PointCurrency, PointRole};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn control() -> Arc<PointCurrency> {
    Arc::new(PointCurrency::new(
        SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap(),
    ))
}
#[test]
fn epoch_gaps_and_unknown_gaps_have_distinct_relevant_ordinals() {
    let gaps = EpochGaps::default();
    assert_eq!(gaps.prepare(6).unwrap().ordinal, 0);
    assert!(gaps.observe(6, 1, 100, 200));
    assert_eq!(gaps.prepare(7).unwrap().ordinal, 0);
    assert_eq!(gaps.read(6).unwrap().ordinal, 1);
    gaps.observe_unknown(2, 0, 300);
    assert_eq!(
        gaps.read(7).unwrap(),
        GapRead {
            ordinal: 2,
            receive_us: 0,
            unclocked_detection_us: 300
        }
    );
}
#[test]
fn out_of_order_writers_never_rollback_ordinals_or_receive_boundaries() {
    let gaps = EpochGaps::default();
    gaps.prepare(7).unwrap();
    assert!(gaps.observe(7, 9, 100, 200));
    assert!(gaps.observe(7, 8, 80, 200));
    gaps.observe_unknown(12, 0, 300);
    gaps.observe_unknown(11, 0, 250);
    assert_eq!(
        gaps.read(7).unwrap(),
        GapRead {
            ordinal: 12,
            receive_us: 100,
            unclocked_detection_us: 300
        }
    );
}
#[test]
fn old_lease_prevents_reuse_and_cannot_mutate_a_newer_epoch_slot() {
    let gaps = EpochGaps::default();
    gaps.prepare(6).unwrap();
    let cell = gaps.cell(6);
    let lease = cell.enter().unwrap();
    assert!(
        gaps.prepare(14).is_none(),
        "replacement is one bounded attempt"
    );
    cell.boundary.observe(1, 100, 200);
    drop(lease);
    assert_eq!(gaps.prepare(14).unwrap().ordinal, 0);
    assert!(
        gaps.prepare(6).is_none(),
        "an old epoch cannot replace a new one"
    );
    assert!(gaps.observe(14, 2, 300, 400));
    assert_eq!(gaps.read(14).unwrap().ordinal, 2);
}
#[test]
fn current_epoch_loss_busy_slot_uses_unknown_fallback_and_stale_loss_does_not() {
    let scope = control();
    scope.capture_scoped_gap(PointRole::Mark, 6).unwrap();
    let lease = scope.rows[0].gaps.cell(6).enter().unwrap();
    assert!(scope.capture_scoped_gap(PointRole::Mark, 14).is_none());
    scope
        .begin(PointRole::Mark)
        .record_gap_for_epoch(14, 100, 200, 0);
    drop(lease);
    assert_eq!(scope.capture_scoped_gap(PointRole::Mark, 14), Some((1, 1)));
    scope
        .begin(PointRole::Mark)
        .record_gap_for_epoch(6, 110, 200, 0);
    assert_eq!(
        scope.capture_scoped_gap(PointRole::Mark, 14),
        Some((1, 1)),
        "stale gap cannot become unknown veto"
    );
}
#[test]
fn old_epoch_write_cannot_revoke_new_epoch_even_when_lifetime_frontier_changes() {
    let scope = control();
    scope.capture_scoped_gap(PointRole::Mark, 6).unwrap();
    let old_write = scope.begin(PointRole::Mark);
    let old_cell = scope.rows[0].gaps.cell(6);
    let old_lease = old_cell.enter().unwrap();
    let bound = scope.capture_scoped_gap(PointRole::Mark, 7).unwrap();
    scope.begin(PointRole::Mark).commit_data(7);
    // Legal interleaving: source6 passed its scope check before source7 bound.
    let ordinal = scope.rows[0].gap_revision.fetch_add(1, Ordering::SeqCst) + 1;
    old_cell.boundary.observe(ordinal, 100, 200);
    drop(old_lease);
    drop(old_write);
    let read = PointCurrency::snapshot_with(&scope, || ()).0;
    let row = read.role(PointRole::Mark).unwrap();
    assert_eq!((row.known_epoch, row.admitted_epoch), (7, 7));
    assert_eq!(row.gap_revision, 1);
    assert_eq!(row.scope_gap_revision, Some(bound.1));
    assert_eq!(row.gap_receive_time_us, 0);
}
#[test]
fn unreported_or_future_loss_receive_clock_uses_explicit_local_detection() {
    let gaps = EpochGaps::default();
    gaps.prepare(7).unwrap();
    assert!(gaps.observe(7, 1, 0, 200));
    assert!(gaps.observe(7, 2, 999, 300));
    assert_eq!(
        gaps.read(7).unwrap(),
        GapRead {
            ordinal: 2,
            receive_us: 0,
            unclocked_detection_us: 300
        }
    );
}
#[test]
fn active_counter_pressure_is_unavailable_without_overflow_or_replacement_wait() {
    let cell = Cell::default();
    cell.users.store(u64::MAX, Ordering::SeqCst);
    assert!(cell.enter().is_none());
    assert!(!cell.claim(1));
    assert_eq!(cell.users.load(Ordering::SeqCst), u64::MAX);
}

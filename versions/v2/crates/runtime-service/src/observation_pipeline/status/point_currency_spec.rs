//! Actual producer/admission/owner/publication composition, beyond pure reducer fixtures.
pub(in crate::observation_pipeline) mod fixture;

use crate::observation_pipeline::ingress::{AdmissionPhase, IngressOutcome};
use fixture::Harness;
use v2_market_observation::*;

#[test]
fn real_owners_qualify_both_arrival_orders_and_independent_epochs() {
    for mark_first in [true, false] {
        let mut h = Harness::new();
        if mark_first {
            h.send(true, 3, 1);
            h.send(false, 7, 2);
        } else {
            h.send(false, 7, 1);
            h.send(true, 3, 2);
        }
        h.send(false, 7, 3);
        let snapshot = h.publish();
        assert!(
            snapshot
                .reference
                .unwrap()
                .mark_index_premium
                .metric
                .value
                .is_some()
        );
        let oi = snapshot.open_interest.unwrap();
        assert!(oi.relative_change.value.is_some() && oi.marked_quote_amount.value.is_some());
        let quality = snapshot.point_currency.as_ref().unwrap();
        assert_eq!(quality.mark.state, PointCurrencyState::Current);
        assert_eq!(quality.oi_current.state, PointCurrencyState::Current);
        assert_eq!(quality.mark.time_basis, PointTimeBasis::Unknown);
        assert_ne!(quality.mark.known_epoch, quality.oi_current.known_epoch);
    }
}
#[test]
fn actual_receiver_before_metadata_commit_is_unknown_then_recovers() {
    let mut h = Harness::new();
    h.send(true, 1, 1);
    h.send(false, 1, 2);
    h.send(false, 1, 3);
    let ingress = h.ingress.clone();
    let item = h.item(true, 2, 4);
    let mut observed = false;
    assert_eq!(
        ingress.try_publish_observed(item, |phase| {
            if phase == AdmissionPhase::AfterEnqueue {
                observed = true;
                h.receive();
                let snapshot = h.publish();
                assert!(
                    snapshot
                        .reference
                        .unwrap()
                        .mark_index_premium
                        .metric
                        .value
                        .is_none()
                );
                assert!(
                    snapshot
                        .open_interest
                        .unwrap()
                        .marked_quote_amount
                        .value
                        .is_none()
                );
                assert!(
                    snapshot
                        .open_interest
                        .unwrap()
                        .relative_change
                        .value
                        .is_some()
                );
            }
        }),
        IngressOutcome::Accepted
    );
    assert!(observed);
    let after = h.publish();
    assert!(
        after
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    assert!(
        after
            .open_interest
            .unwrap()
            .marked_quote_amount
            .value
            .is_some()
    );
}
#[test]
fn same_epoch_mark_recovers_only_with_a_new_post_gap_binding() {
    let mut h = Harness::new();
    h.send(true, 1, 1);
    h.send(false, 1, 2);
    h.send(false, 1, 3);
    assert_eq!(
        h.ingress.try_publish(h.item(true, 1, 4)),
        IngressOutcome::Accepted
    );
    let retry = h.item(true, 1, 5);
    assert_eq!(h.ingress.try_publish(retry.clone()), IngressOutcome::Full);
    h.receive();
    assert!(
        h.publish()
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none()
    );
    assert_eq!(h.ingress.try_publish(retry), IngressOutcome::Accepted);
    h.receive();
    assert!(
        h.publish()
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_none(),
        "retry must retain its old gap stamp"
    );
    h.send(true, 1, 6);
    let recovered = h.publish();
    assert!(
        recovered
            .reference
            .unwrap()
            .mark_index_premium
            .metric
            .value
            .is_some()
    );
    assert!(
        recovered
            .open_interest
            .unwrap()
            .relative_change
            .value
            .is_some()
    );
    assert!(
        recovered
            .open_interest
            .unwrap()
            .marked_quote_amount
            .value
            .is_some()
    );
    assert_eq!(
        h.ingress
            .snapshot()
            .family(ObservationFamily::ReferencePrice)
            .unwrap()
            .drops,
        1
    );
}
#[test]
fn real_oi_relative_needs_two_consecutive_post_gap_points() {
    let mut h = Harness::new();
    h.send(true, 4, 1);
    h.send(false, 9, 2);
    h.send(false, 9, 3);
    assert_eq!(
        h.ingress.try_publish(h.item(false, 9, 4)),
        IngressOutcome::Accepted
    );
    assert_eq!(
        h.ingress.try_publish(h.item(false, 9, 5)),
        IngressOutcome::Full
    );
    h.receive();
    h.send(false, 9, 6);
    let first = h.publish().open_interest.unwrap();
    assert!(first.relative_change.value.is_none());
    assert!(first.marked_quote_amount.value.is_some());
    h.send(false, 9, 7);
    assert!(
        h.publish()
            .open_interest
            .unwrap()
            .relative_change
            .value
            .is_some()
    );
    assert_eq!(
        h.ingress
            .snapshot()
            .family(ObservationFamily::CurrentOpenInterest)
            .unwrap()
            .drops,
        1
    );
}
#[test]
fn old_quality_cannot_overwrite_newer_data_or_snapshot_overlay() {
    use crate::observation_pipeline::{
        open_interest_source::current_status::CurrentOiStatus, point_transport,
    };
    let mut h = Harness::new();
    h.send(false, 2, 1);
    h.send(false, 2, 2);
    let old = fixture::source(&h.settings, 1);
    let status = fixture::quality_status(0, 99, true);
    let item = point_transport::oi_quality_item(
        &h.ingress,
        &status,
        &old,
        &h.settings,
        1,
        crate::now_us(),
    )
    .unwrap();
    let before = h.oi.snapshot(None,crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::RecordingDisabled).unwrap();
    h.oi.apply(&item,crate::now_us(),None,crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState::RecordingDisabled);
    *h.status.write().unwrap() = CurrentOiStatus::captured(status, old, h.settings.clone(), 1);
    let after = h.publish().open_interest.unwrap();
    assert_eq!(after.current_quality, before.current_quality);
    assert!(after.relative_change.value.is_some());
}
#[test]
fn cold_witnesses_cannot_certify_copied_raw_snapshots() {
    let mut h = Harness::new();
    h.send(true, 1, 1);
    h.send(false, 1, 2);
    h.send(false, 1, 3);
    let snapshot = h.publish();
    let read = h.ingress.snapshot();
    let cold =
        crate::observation_pipeline::reference_owner::ReferencePointWitness::new(&h.settings);
    assert!(
        !cold
            .qualify(
                &snapshot.reference.unwrap(),
                read.point_currency.as_ref(),
                &h.settings
            )
            .2
    );
    let cold = crate::observation_pipeline::open_interest_owner::OpenInterestPointWitness::new(
        &h.settings,
    );
    let (_, _, relative, marked, _) = cold.qualify(
        &snapshot.open_interest.unwrap(),
        read.point_currency.as_ref(),
        &h.settings,
    );
    assert!(!relative && !marked);
}

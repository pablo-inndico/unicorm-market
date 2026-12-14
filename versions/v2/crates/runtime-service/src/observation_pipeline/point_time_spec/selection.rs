//! Exact selected input quality; cold or mismatched proof cannot borrow another basis.
use super::{Harness, IngressOutcome, fixture};
use v2_market_observation::{PointCurrencyState, PointProducerKind, PointTimeBasis};
#[test]
fn cold_and_mismatched_reference_selection_preserves_exact_identity_without_borrowed_basis() {
    use crate::observation_pipeline::reference_owner::{
        ReferenceOwner, continuation::ReferenceShellState,
    };
    let mut h = Harness::new();
    let time = fixture::time_base();
    let item = fixture::mark_work(&h.ingress, &h.settings, Some(time), true, 101, time);
    assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
    h.receive();
    let raw = h.reference.snapshot().unwrap();
    let read = h.ingress.snapshot();
    for part in 0..4 {
        let mut changed = raw;
        match part {
            0 => {
                changed
                    .mark
                    .as_mut()
                    .unwrap()
                    .fact
                    .identity
                    .provider_sequence += 1
            }
            1 => changed.mark.as_mut().unwrap().fact.price += 1.0,
            2 => changed.mark_index_premium.metric.identity.window_us += 1,
            _ => changed.schema_version += 1,
        }
        let (quality, _, current) = h.reference.point_witness().qualify(
            &changed,
            read.point_currency.as_ref(),
            &h.settings,
        );
        assert!(!current);
        assert_eq!(quality.input, changed.mark.map(|v| v.fact.identity));
        assert_eq!(quality.state, PointCurrencyState::ContractMismatch);
        assert_eq!(quality.time_basis, PointTimeBasis::Unknown);
        assert_eq!(quality.producer, PointProducerKind::Unbound);
        assert!(quality.applied_gap_revision.is_none() && quality.known_epoch.is_none());
    }
    let cut = crate::now_us();
    let state = ReferenceShellState::try_from((&h.reference, &h.settings, cut)).unwrap();
    h.reference = ReferenceOwner::try_from((state, &h.settings, cut)).unwrap();
    let snapshot = h.publish();
    let quality = snapshot.point_currency.as_ref().unwrap();
    assert_eq!(quality.mark.input, raw.mark.map(|v| v.fact.identity));
    assert_eq!(quality.mark.state, PointCurrencyState::NoWitness);
    assert_eq!(quality.mark.time_basis, PointTimeBasis::Unknown);
}

#[test]
fn oi_cold_selection_and_word_identity_or_schema_mismatch_do_not_borrow_time_basis() {
    use crate::observation_pipeline::{
        linked_recorder_supervisor::LinkedRecorderState,
        open_interest_owner::OpenInterestPointWitness,
    };
    let mut h = Harness::new();
    let time = fixture::time_base();
    let mark = fixture::mark_work(&h.ingress, &h.settings, Some(time), true, 101, time);
    assert_eq!(h.ingress.try_publish(mark), IngressOutcome::Accepted);
    h.receive();
    for (seq, quantity) in [(1, 10.0), (2, 12.0)] {
        let item = fixture::oi_work(
            &h.ingress,
            &h.settings,
            true,
            seq,
            quantity,
            time + seq * 1_000,
        );
        assert_eq!(h.ingress.try_publish(item), IngressOutcome::Accepted);
        h.receive();
    }
    let raw =
        h.oi.snapshot(None, LinkedRecorderState::RecordingDisabled)
            .unwrap();
    let read = h.ingress.snapshot();
    let cold = OpenInterestPointWitness::new(&h.settings);
    let (current, previous, relative, marked, mark) =
        cold.qualify(&raw, read.point_currency.as_ref(), &h.settings);
    assert!(!relative && !marked);
    for (quality, selected) in [
        (current, raw.current.map(|v| v.identity)),
        (previous, raw.relative_inputs.unwrap().previous),
        (mark, raw.marked_inputs.unwrap().mark),
    ] {
        assert_eq!(quality.input, selected);
        assert!(selected.is_some());
        assert_eq!(quality.state, PointCurrencyState::NoWitness);
        assert_eq!(quality.time_basis, PointTimeBasis::Unknown);
        assert_eq!(quality.producer, PointProducerKind::Unbound);
    }
    for part in 0..3 {
        let mut changed = raw;
        match part {
            0 => changed.current.as_mut().unwrap().identity.provider_sequence += 1,
            1 => changed.current.as_mut().unwrap().open_interest_base += 1.0,
            _ => changed.schema_version += 1,
        }
        let (quality, _, relative, marked, _) =
            h.oi.point_witness()
                .qualify(&changed, read.point_currency.as_ref(), &h.settings);
        assert!(!relative && !marked);
        assert_eq!(quality.input, changed.current.map(|v| v.identity));
        assert_eq!(quality.state, PointCurrencyState::ContractMismatch);
        assert_eq!(quality.time_basis, PointTimeBasis::Unknown);
        assert_eq!(quality.producer, PointProducerKind::Unbound);
        assert!(quality.applied_gap_revision.is_none());
    }
}

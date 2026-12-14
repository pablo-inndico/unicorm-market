use super::{ObservationCache, ObservationCacheRead, ObservationSnapshotState, publish_snapshot};
use crate::observation_pipeline::linked_recorder_supervisor::LinkedRecorderState as R;
use v2_market_observation::{LimitationCode as L, ObservationAvailability as A, *};

mod fixture;
mod point_pending_spec;
use fixture::*;

fn affected(id: MetricId, family: ObservationFamily) -> bool {
    use MetricId::*;
    use ObservationFamily::*;
    match family {
        ExecutedTrade => matches!(
            id,
            RpiExecutedQuantity | RpiExecutedShare | SpotPerpetualBasis
        ),
        ReferencePrice => matches!(id, MarkIndexPremium | OpenInterestMarkedQuoteAmount),
        CurrentOpenInterest => matches!(id, OpenInterestChange | OpenInterestMarkedQuoteAmount),
        _ => false,
    }
}

#[test]
fn each_real_saturated_dependency_revokes_only_its_declared_online_metrics() {
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::ReferencePrice,
        ObservationFamily::CurrentOpenInterest,
    ] {
        let f = Fixture::new();
        let before = f.publish(R::RecordingDisabled);
        assert_eq!(values(&before).len(), 6);
        assert!(
            values(&before)
                .iter()
                .all(|m| m.value.is_some() && m.availability == A::Authoritative)
        );
        f.saturate(family);
        let after = f.publish(R::RecordingDisabled);
        for (old, new) in values(&before).into_iter().zip(values(&after)) {
            if affected(old.identity.metric, family) {
                assert_eq!(
                    new.value, None,
                    "{:?} survived {:?} loss",
                    new.identity.metric, family
                );
                assert_eq!(new.availability, A::Partial);
                assert!(new.limitations.contains(L::AdmissionLoss));
                assert_eq!(new.identity, old.identity);
                assert_eq!(new.observed_at_us, old.observed_at_us);
            } else {
                assert_eq!(new, old);
            }
        }
        facts_same(&before, &after);
    }
}

#[test]
fn combined_trade_reference_and_oi_loss_masks_compose_without_cross_family_spread() {
    let families = [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::ReferencePrice,
        ObservationFamily::CurrentOpenInterest,
    ];
    for mask in 0u8..8 {
        let f = Fixture::new();
        let before = f.publish(R::RecordingDisabled);
        for (index, family) in families.iter().enumerate() {
            if mask & (1 << index) != 0 {
                f.saturate(*family);
            }
        }
        let after = f.publish(R::RecordingDisabled);
        for (old, current) in values(&before).into_iter().zip(values(&after)) {
            let veto = families.iter().enumerate().any(|(index, family)| {
                mask & (1 << index) != 0 && affected(old.identity.metric, *family)
            });
            assert_eq!(
                current.value.is_none(),
                veto,
                "mask {mask}, {:?}",
                old.identity.metric
            );
            if !veto {
                assert_eq!(current, old);
            }
        }
        facts_same(&before, &after);
    }
}

#[test]
fn recorder_only_failures_never_revoke_healthy_online_metric_authority() {
    let f = Fixture::new();
    let baseline = f.publish(R::RecordingDisabled);
    for failure in [
        R::BaseCaptureUnavailable,
        R::RecorderStartFailed,
        R::RecorderUnavailable,
        R::RecorderSaturated,
    ] {
        let failed = f.publish(failure);
        assert_eq!(values(&failed), values(&baseline));
        assert!(
            failed
                .families
                .iter()
                .filter(|row| row.observed > 0)
                .all(|row| row.limitations.contains(&L::RecorderLoss))
        );
        facts_same(&baseline, &failed);
    }
}

#[test]
fn unrelated_provider_sampler_loss_leaves_live_metrics_and_fixed_boundaries_exact() {
    for family in [
        ObservationFamily::FundingPolicy,
        ObservationFamily::ProviderBasis,
    ] {
        let f = Fixture::new();
        let before = f.publish(R::RecordingDisabled);
        assert!(
            before
                .reference
                .unwrap()
                .periods
                .latest_reconciliation
                .unwrap()
                .metric
                .value
                .is_some()
        );
        f.lose_unrelated(family);
        let after = f.publish(R::RecordingDisabled);
        assert_eq!(values(&before), values(&after));
        facts_same(&before, &after);
    }
}

#[test]
fn admission_loss_preserves_earlier_stale_unavailable_warming_and_partial_reasons() {
    for availability in [A::Stale, A::Unavailable, A::Warming, A::Partial] {
        let mut f = Fixture::new();
        for metric in &mut f.metrics {
            metric.availability = availability;
            metric.limitations.insert(L::StaleInput);
        }
        let reference = f.reference_view.as_mut().unwrap();
        for metric in [
            &mut reference.spot_perpetual_basis.metric,
            &mut reference.mark_index_premium.metric,
            &mut f.oi_view.relative_change,
            &mut f.oi_view.marked_quote_amount,
        ] {
            metric.availability = availability;
            metric.limitations.insert(L::StaleInput);
        }
        for family in [
            ObservationFamily::ExecutedTrade,
            ObservationFamily::ReferencePrice,
            ObservationFamily::CurrentOpenInterest,
        ] {
            f.saturate(family);
        }
        let after = f.publish(R::RecordingDisabled);
        for metric in values(&after) {
            assert_eq!(metric.value, None);
            assert_eq!(metric.availability, availability);
            assert!(metric.limitations.contains(L::StaleInput));
            assert!(metric.limitations.contains(L::AdmissionLoss));
        }
    }
}

#[test]
fn publication_veto_never_mutates_owners_or_a_previously_held_publication() {
    let f = Fixture::new();
    let held = f.publish(R::RecordingDisabled);
    let original = (*held).clone();
    let (rpi, reference, oi) = (
        f.rpi.metrics().to_vec(),
        f.reference.snapshot(),
        f.oi.snapshot(),
    );
    f.saturate(ObservationFamily::ExecutedTrade);
    let after = f.publish(R::RecordingDisabled);
    assert_eq!(after.metrics[0].value, None);
    assert_eq!(*held, original);
    assert_eq!(f.rpi.metrics(), rpi);
    assert_eq!(f.reference.snapshot(), reference);
    assert_eq!(f.oi.snapshot(), oi);
}

#[test]
fn repeated_publication_and_drained_loss_lineage_cannot_restore_authority() {
    let f = Fixture::new();
    f.saturate(ObservationFamily::ReferencePrice);
    let first = f.publish(R::RecordingDisabled);
    assert_eq!(
        first.reference.unwrap().mark_index_premium.metric.value,
        None
    );
    assert_eq!(f.ingress.take_losses().len(), 1);
    let second = f.publish(R::RecordingDisabled);
    assert_eq!(values(&second), values(&first));
    facts_same(&first, &second);
    assert_eq!(
        second.reference.unwrap().periods,
        first.reference.unwrap().periods
    );
}

mod publication_spec;

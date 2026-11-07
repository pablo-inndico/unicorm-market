//! Fixed semantic evidence; retained contribution rows are checked then released.
use super::super::OwnerState;
use crate::observation_pipeline::{
    family_state::continuation::FamilyContinuationState,
    open_interest_owner::continuation::OpenInterestShellState,
    reference_owner::continuation::ReferenceShellState,
    rpi_trade::continuation::{RpiShellCapture, RpiShellState},
};
use std::sync::Arc;
use v2_market_observation::{LimitationCode, ObservationAvailability};

#[derive(Clone, Debug)]
pub(super) struct Oracle {
    pub families: FamilyContinuationState,
    pub rpi: RpiShellState,
    pub reference: ReferenceShellState,
    pub oi: OpenInterestShellState,
}

pub(super) fn capture(owner: &OwnerState, n: u64) -> Oracle {
    let settings = &owner.settings;
    let cut = crate::now_us();
    let mut rows = RpiShellCapture::try_from((&owner.rpi_trade, settings, cut)).unwrap();
    let rpi = rows.state.clone();
    let h = rpi.domain.unwrap();
    let retained = n.min(262144);
    assert_eq!(
        (
            h.capacity,
            h.retained_samples,
            h.covered_non_rpi,
            h.missing_non_rpi
        ),
        (262144, retained as usize, retained as usize, 0)
    );
    assert_eq!(
        (h.total_quantity.to_bits(), h.rpi_quantity.to_bits()),
        (
            (retained as f64).to_bits(),
            (retained as f64 * 0.25).to_bits()
        )
    );
    assert_eq!(
        (h.last_sequence, h.last_receive_time_us, h.overflow_until_us),
        (Some(n), n, 0)
    );
    let evicted = n - retained;
    assert_eq!(
        h.capacity_loss_until_us,
        if evicted == 0 {
            0
        } else {
            h.window_us + evicted
        }
    );
    for sequence in (n - retained + 1)..=n {
        let row = rows.next().unwrap().unwrap();
        assert_eq!(row.receive_time_us, sequence);
        assert_eq!(row.total_quantity.to_bits(), 1.0f64.to_bits());
        assert_eq!(row.rpi_quantity.map(f64::to_bits), Some(0.25f64.to_bits()));
        assert!(!row.missing_provider_quantity);
    }
    assert!(
        rows.next().is_none(),
        "complete original stream including terminal check"
    );
    let result = Oracle {
        families: FamilyContinuationState::try_from((owner.families.as_slice(), settings, cut))
            .unwrap(),
        rpi,
        reference: ReferenceShellState::try_from((&owner.reference, settings, cut)).unwrap(),
        oi: OpenInterestShellState::try_from((&owner.open_interest, settings, cut)).unwrap(),
    };
    for shared in [
        &result.families.settings,
        &result.rpi.settings,
        &result.reference.settings,
        &result.oi.settings,
        &result.oi.history_ledger.settings,
    ] {
        assert!(
            Arc::ptr_eq(shared, settings),
            "complete original Settings Arc"
        );
    }
    let family = &result.families.rows[0];
    assert_eq!(
        (
            family.generation,
            family.last_sequence,
            family.observed,
            family.lost,
            family.last_receive_time_us
        ),
        (1, n, n, 0, n)
    );
    assert_eq!(family.coverage.unwrap().retained_samples, retained as usize);
    assert_eq!(family.coverage.unwrap().complete_samples, retained as usize);
    assert_eq!(family.availability, ObservationAvailability::Authoritative);
    assert_eq!(family.limitations_len, 0);
    assert_eq!(result.reference.next_admission_ordinal, n + 1);
    let perpetual = result.reference.domain.perpetual.unwrap();
    assert_eq!(perpetual.admission.admission_ordinal, n);
    assert_eq!(perpetual.fact.price.to_bits(), 100.0f64.to_bits());
    assert_eq!(
        perpetual.fact.identity,
        super::fixture::prepared(settings, n..=n)[0]
            .observation
            .header
            .sample
    );
    assert!(!result.oi.enabled);
    assert!(
        literal(&result),
        "complete generated scalar and cache shape"
    );
    result
}

pub(super) fn times(o: &Oracle) -> Option<[u64; 6]> {
    let r = &o.reference;
    let admission = r.domain.last_admission?;
    let t = admission.admission_time_us;
    let c = r.latest?;
    if r.domain.perpetual?.admission != admission
        || r.domain.periods.last_admission? != admission
        || r.domain.periods.checkpoints.latest_perpetual?.admission != admission
        || c.latest_admission? != admission
        || c.perpetual_trade?.admission != admission
        || [
            c.published_at_us,
            c.spot_perpetual_basis.metric.observed_at_us,
            c.mark_index_premium.metric.observed_at_us,
            c.periods.published_at_us,
        ] != [t; 4]
        || o.oi.assessed_at_us > t
    {
        return None;
    }
    let telemetry = o.families.rows[0].telemetry;
    if telemetry.queue_age_us > telemetry.queue_age_max_us
        || telemetry.processing_latency_us > telemetry.processing_latency_max_us
    {
        return None;
    }
    Some([
        o.oi.assessed_at_us,
        t,
        telemetry.queue_age_us,
        telemetry.queue_age_max_us,
        telemetry.processing_latency_us,
        telemetry.processing_latency_max_us,
    ])
}

pub(super) fn literal(o: &Oracle) -> bool {
    use v2_market_observation::{
        LimitationSet, PerpetualTradePriceFact, ProviderBasisBoundaryCheckpoint,
    };
    let (Some(h), Some(metrics), Some(c)) = (o.rpi.domain, o.rpi.latest, o.reference.latest) else {
        return false;
    };
    let d = &o.reference.domain;
    let quantity = h.retained_samples as f64;
    let loss = h.capacity_loss_until_us != 0;
    let expected_limits =
        LimitationSet::from_codes(loss.then_some(LimitationCode::ReducerCapacityLoss));
    let fact = |p: PerpetualTradePriceFact| {
        p.price.to_bits() == 100.0f64.to_bits() && p.quantity.to_bits() == 1.0f64.to_bits()
    };
    let checkpoint = |p: &ProviderBasisBoundaryCheckpoint| {
        p.spot.is_none()
            && p.basis.metric.value.is_none()
            && p.perpetual.is_none_or(|v| fact(v.fact))
    };
    h.total_quantity.to_bits() == quantity.to_bits()
        && h.rpi_quantity.to_bits() == (quantity * 0.25).to_bits()
        && metrics
            .iter()
            .zip([quantity * 0.25, 0.25])
            .all(|(metric, value)| {
                metric.value.map(f64::to_bits) == (!loss).then_some(value.to_bits())
                    && metric.observed_at_us == h.last_receive_time_us
                    && metric.limitations == expected_limits
                    && metric.availability
                        == if loss {
                            ObservationAvailability::Partial
                        } else {
                            ObservationAvailability::Authoritative
                        }
            })
        && [
            d.perpetual,
            d.periods.checkpoints.latest_perpetual,
            c.perpetual_trade,
        ]
        .into_iter()
        .all(|p| p.is_some_and(|v| fact(v.fact)))
        && [
            d.spot.is_none(),
            d.mark.is_none(),
            d.index.is_none(),
            d.settlement.is_none(),
            d.funding.is_none(),
            d.funding_policy.is_none(),
            d.funding_policy_quality.is_none(),
            d.provider_basis_quality.is_none(),
            d.periods.checkpoints.latest_spot.is_none(),
            c.spot_trade.is_none(),
            c.mark.is_none(),
            c.index.is_none(),
            c.estimated_settlement.is_none(),
            c.current_funding.is_none(),
            c.funding_policy.is_none(),
            c.funding_policy_quality.is_none(),
            c.provider_basis_quality.is_none(),
            c.spot_perpetual_basis.metric.value.is_none(),
            c.mark_index_premium.metric.value.is_none(),
            c.periods.latest.is_none(),
            c.periods.latest_reconciliation.is_none(),
        ]
        .into_iter()
        .all(|v| v)
        && d.periods.retained.iter().all(Option::is_none)
        && d.periods
            .checkpoints
            .frozen
            .iter()
            .flatten()
            .all(checkpoint)
        && c.periods.checkpoints.iter().flatten().all(checkpoint)
        && o.oi.domain.is_genuinely_empty()
        && o.oi.domain.snapshot.relative_change.value.is_none()
        && o.oi.domain.snapshot.marked_quote_amount.value.is_none()
}

pub(super) fn equivalent(a: &Oracle, b: &Oracle) -> bool {
    if !literal(a) || !literal(b) {
        return false;
    }
    let (Some(at), Some(_)) = (times(a), times(b)) else {
        return false;
    };
    // A comparison copy aligns ONLY the enumerated local times after link validation.
    // Both original captures (and every provider timestamp) remain unmodified.
    let mut b = b.clone();
    b.oi.assessed_at_us = at[0];
    let t = at[1];
    let r = &mut b.reference;
    r.domain.last_admission.as_mut().unwrap().admission_time_us = t;
    r.domain
        .perpetual
        .as_mut()
        .unwrap()
        .admission
        .admission_time_us = t;
    r.domain
        .periods
        .last_admission
        .as_mut()
        .unwrap()
        .admission_time_us = t;
    r.domain
        .periods
        .checkpoints
        .latest_perpetual
        .as_mut()
        .unwrap()
        .admission
        .admission_time_us = t;
    let c = r.latest.as_mut().unwrap();
    c.published_at_us = t;
    c.latest_admission.as_mut().unwrap().admission_time_us = t;
    c.perpetual_trade
        .as_mut()
        .unwrap()
        .admission
        .admission_time_us = t;
    c.spot_perpetual_basis.metric.observed_at_us = t;
    c.mark_index_premium.metric.observed_at_us = t;
    c.periods.published_at_us = t;
    let v = &mut b.families.rows[0].telemetry;
    [
        v.queue_age_us,
        v.queue_age_max_us,
        v.processing_latency_us,
        v.processing_latency_max_us,
    ] = [at[2], at[3], at[4], at[5]];
    a.families == b.families && a.rpi == b.rpi && a.reference == b.reference && a.oi == b.oi
}

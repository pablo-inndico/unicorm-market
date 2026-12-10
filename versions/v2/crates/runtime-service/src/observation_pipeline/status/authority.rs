//! Capture and apply the existing qualification once; numeric reducers stay upstream.
use super::super::ingress::ObservationIngressSnapshot;
use v2_market_observation::*;

pub(super) fn metrics_with_qualification(
    input: &[MetricSnapshot],
    rpi_fact: Option<TypedObservation>,
    ingress: &ObservationIngressSnapshot,
    published_at_us: u64,
) -> (Box<[MetricSnapshot]>, RpiPublicationQualification) {
    let mut metrics = input.to_vec().into_boxed_slice();
    let lost = ingress
        .trade_currency
        .is_some_and(|state| state.loss_for_fact(rpi_fact));
    let current = ingress
        .trade_currency
        .is_some_and(|state| state.authorizes(rpi_fact))
        && rpi_fact.is_some_and(|fact| fact.header.sample.receive_time_us <= published_at_us);
    let trade = TradePublicationQualification { current, lost };
    let mut owner_stale = [false; 2];
    for metric in &mut metrics {
        let index = match metric.identity.metric {
            MetricId::RpiExecutedQuantity => 0,
            MetricId::RpiExecutedShare => 1,
            _ => continue,
        };
        owner_stale[index] = metric.availability == ObservationAvailability::Stale;
        trade.apply(metric);
    }
    (
        metrics,
        RpiPublicationQualification {
            input: rpi_fact.map(|f| f.header.sample),
            trade,
            owner_stale,
        },
    )
}

pub(super) fn reference_with_qualification(
    input: Option<ReferenceObservationSnapshot>,
    witness: Option<&super::super::reference_owner::ReferenceTradeWitness>,
    ingress: &ObservationIngressSnapshot,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    point_current: bool,
    published_at_us: u64,
) -> (
    Option<ReferenceObservationSnapshot>,
    Option<ReferencePublicationQualification>,
) {
    let Some(mut snapshot) = input else {
        return (None, None);
    };
    let unknown = ingress.trade_currency.is_none();
    let lost = ingress.trade_currency.is_some_and(|state| {
        [
            snapshot.spot_trade.map(|v| v.fact.identity.source),
            snapshot.perpetual_trade.map(|v| v.fact.identity.source),
        ]
        .into_iter()
        .flatten()
        .any(|source| state.loss_for_price_source(source))
    });
    // Preserve the old short-circuit order: no witness read after a known loss.
    let current = !lost
        && !unknown
        && witness.is_some_and(|proof| proof.current(&snapshot, ingress.trade_currency, settings))
        && snapshot
            .spot_trade
            .is_none_or(|f| f.fact.identity.receive_time_us <= published_at_us)
        && snapshot
            .perpetual_trade
            .is_none_or(|f| f.fact.identity.receive_time_us <= published_at_us);
    let gate = ReferencePublicationQualification {
        basis: TradePublicationQualification { current, lost },
        premium_current: point_current,
    };
    gate.basis.apply(&mut snapshot.spot_perpetual_basis.metric);
    if !point_current {
        suppress_point(&mut snapshot.mark_index_premium.metric, false)
    }
    (Some(snapshot), Some(gate))
}

pub(super) fn open_interest_with_qualification(
    input: Option<OpenInterestObservationSnapshot>,
    relative_current: bool,
    marked_current: bool,
    quality_blocked: bool,
) -> (
    Option<OpenInterestObservationSnapshot>,
    Option<OpenInterestPublicationQualification>,
) {
    let Some(mut snapshot) = input else {
        return (None, None);
    };
    let gate = OpenInterestPublicationQualification {
        relative_current,
        marked_current,
        quality_blocked,
    };
    gate.apply(&mut snapshot.relative_change, false);
    gate.apply(&mut snapshot.marked_quote_amount, true);
    (Some(snapshot), Some(gate))
}

pub(super) fn degrade(family: &mut FamilySnapshot, limitation: LimitationCode) {
    family.availability = ObservationAvailability::Partial;
    let mut limitations = family.limitations.to_vec();
    if !limitations.contains(&limitation) {
        limitations.push(limitation);
        limitations.sort_by_key(|v| v.code());
    }
    family.limitations = limitations.into_boxed_slice();
}

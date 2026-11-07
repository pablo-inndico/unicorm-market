mod rows;

use std::fmt::Write;

use rows::{
    DirectRow, ProviderRow, ROW_SCHEMA, append_direct, append_metric, append_provider,
    append_quality, family_state,
};
use v2_market_observation::{
    DataClass, FamilySnapshot, LimitationSet, ObservationAvailability, ObservationFamily,
    ReferenceObservationSnapshot,
};

pub(super) fn append_section(
    target: &mut String,
    snapshot: &ReferenceObservationSnapshot,
    families: &[FamilySnapshot],
) -> Option<()> {
    let mut body = String::with_capacity(2_048);
    write!(
        body,
        "1,{},{},{}",
        snapshot.settings_revision, snapshot.settings_fingerprint, snapshot.published_at_us
    )
    .ok()?;
    let trade_state = family_state(families, ObservationFamily::ExecutedTrade);
    append_direct(
        &mut body,
        1,
        snapshot.spot_trade.map(|value| DirectRow {
            identity: value.fact.identity,
            price: value.fact.price,
            quantity: value.fact.quantity,
            side: value.fact.side,
            limitations: value.fact.limitations,
        }),
        snapshot.published_at_us,
        trade_state,
    )?;
    append_direct(
        &mut body,
        2,
        snapshot.perpetual_trade.map(|value| DirectRow {
            identity: value.fact.identity,
            price: value.fact.price,
            quantity: value.fact.quantity,
            side: value.fact.side,
            limitations: value.fact.limitations,
        }),
        snapshot.published_at_us,
        trade_state,
    )?;
    let reference_state = family_state(families, ObservationFamily::ReferencePrice);
    append_provider(
        &mut body,
        1,
        snapshot
            .mark
            .map(|value| ProviderRow::one(value.fact.identity, value.fact.price)),
        snapshot.published_at_us,
        reference_state,
    )?;
    append_provider(
        &mut body,
        2,
        snapshot
            .index
            .map(|value| ProviderRow::one(value.fact.identity, value.fact.price)),
        snapshot.published_at_us,
        reference_state,
    )?;
    append_provider(
        &mut body,
        3,
        snapshot
            .estimated_settlement
            .map(|value| ProviderRow::one(value.fact.identity, value.fact.price)),
        snapshot.published_at_us,
        reference_state,
    )?;
    append_provider(
        &mut body,
        4,
        snapshot.current_funding.map(|value| ProviderRow {
            identity: value.fact.identity,
            values: [value.fact.funding_rate, None, None, None, None],
            aux: [
                value.fact.next_funding_time_us.unwrap_or_default(),
                u64::from(value.fact.next_funding_time_us.is_some()),
            ],
            limitations: LimitationSet::default(),
        }),
        snapshot.published_at_us,
        reference_state,
    )?;
    append_provider(
        &mut body,
        5,
        snapshot.funding_policy.map(|value| ProviderRow {
            identity: value.fact.identity,
            values: [
                Some(value.fact.adjusted_rate_cap),
                Some(value.fact.adjusted_rate_floor),
                None,
                None,
                None,
            ],
            aux: [u64::from(value.fact.funding_interval_hours), 0],
            limitations: LimitationSet::default(),
        }),
        snapshot.published_at_us,
        family_state(families, ObservationFamily::FundingPolicy),
    )?;
    append_provider(
        &mut body,
        6,
        snapshot.periods.latest.map(|value| ProviderRow {
            identity: value.identity,
            values: [
                Some(value.basis_rate),
                Some(value.absolute_basis),
                Some(value.index_price),
                Some(value.futures_price),
                value.annualized_basis_rate,
            ],
            aux: [
                value.period_start_us,
                value.provider_period_revision.unwrap_or_default(),
            ],
            limitations: value.limitations,
        }),
        snapshot.published_at_us,
        family_state(families, ObservationFamily::ProviderBasis),
    )?;
    append_metric(
        &mut body,
        snapshot.spot_perpetual_basis.metric,
        snapshot.published_at_us,
    )?;
    append_metric(
        &mut body,
        snapshot.mark_index_premium.metric,
        snapshot.published_at_us,
    )?;
    if let Some(value) = snapshot.periods.latest_reconciliation {
        append_metric(&mut body, value.metric, snapshot.published_at_us)?;
    } else {
        write!(
            body,
            ";m,10,{ROW_SCHEMA},{},8,bps,300000000,0,0,0,0,{},-",
            DataClass::V2DerivedMetric.code(),
            ObservationAvailability::Unavailable.code(),
        )
        .ok()?;
    }
    append_quality(
        &mut body,
        ObservationFamily::FundingPolicy,
        snapshot.funding_policy_quality.map(|value| value.fact),
        snapshot.published_at_us,
    )?;
    append_quality(
        &mut body,
        ObservationFamily::ProviderBasis,
        snapshot.provider_basis_quality.map(|value| value.fact),
        snapshot.published_at_us,
    )?;
    let mut hexadecimal = String::with_capacity(body.len() * 2);
    for byte in body.bytes() {
        write!(hexadecimal, "{byte:02x}").ok()?;
    }
    write!(target, ";ref1,{},{}", body.len(), hexadecimal).ok()
}

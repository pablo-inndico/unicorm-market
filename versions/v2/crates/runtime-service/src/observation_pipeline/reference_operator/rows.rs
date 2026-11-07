use std::fmt::Write;

use v2_market_observation::{
    DataClass, FamilyCoverage, FamilySnapshot, LimitationSet, MetricSnapshot,
    ObservationAvailability, ObservationFamily, ProviderSampleIdentity, ReferenceSourceQuality,
    TradeSide,
};

pub(super) const ROW_SCHEMA: u8 = 1;

#[derive(Clone, Copy)]
pub(super) struct FamilyState {
    availability: ObservationAvailability,
    coverage: Option<FamilyCoverage>,
    cadence_us: u64,
}

#[derive(Clone, Copy)]
pub(super) struct DirectRow {
    pub(super) identity: ProviderSampleIdentity,
    pub(super) price: f64,
    pub(super) quantity: f64,
    pub(super) side: TradeSide,
    pub(super) limitations: LimitationSet,
}

#[derive(Clone, Copy)]
pub(super) struct ProviderRow {
    pub(super) identity: ProviderSampleIdentity,
    pub(super) values: [Option<f64>; 5],
    pub(super) aux: [u64; 2],
    pub(super) limitations: LimitationSet,
}

impl ProviderRow {
    pub(super) fn one(identity: ProviderSampleIdentity, value: f64) -> Self {
        Self {
            identity,
            values: [Some(value), None, None, None, None],
            aux: [0, 0],
            limitations: LimitationSet::default(),
        }
    }
}

pub(super) fn append_direct(
    target: &mut String,
    kind: u8,
    row: Option<DirectRow>,
    published_at_us: u64,
    state: FamilyState,
) -> Option<()> {
    let (present, price, quantity, side, age, limitations, identity) =
        row.map_or((0, 0, 0, 0, 0, LimitationSet::default(), None), |row| {
            (
                1,
                row.price.to_bits(),
                row.quantity.to_bits(),
                match row.side {
                    TradeSide::Buy => 1,
                    TradeSide::Sell => 2,
                },
                published_at_us.saturating_sub(row.identity.receive_time_us),
                row.limitations,
                Some(row.identity),
            )
        });
    write!(
        target,
        ";d,{kind},{ROW_SCHEMA},{},{present},{price},{quantity},{side},{age},{},",
        DataClass::DirectMarketEvent.code(),
        state.cadence_us,
    )
    .ok()?;
    append_family_state(target, state)?;
    target.push(',');
    append_limitations(target, limitations)?;
    append_identity(target, identity)
}

pub(super) fn append_provider(
    target: &mut String,
    kind: u8,
    row: Option<ProviderRow>,
    published_at_us: u64,
    state: FamilyState,
) -> Option<()> {
    write!(
        target,
        ";p,{kind},{ROW_SCHEMA},{},{}",
        DataClass::ProviderAggregateSample.code(),
        u8::from(row.is_some())
    )
    .ok()?;
    for value in row.map_or([None; 5], |row| row.values) {
        write!(
            target,
            ",{},{}",
            u8::from(value.is_some()),
            value.unwrap_or_default().to_bits()
        )
        .ok()?;
    }
    let (aux, age, limitations, identity) =
        row.map_or(([0, 0], 0, LimitationSet::default(), None), |row| {
            (
                [row.aux[0], row.aux[1]],
                published_at_us.saturating_sub(row.identity.receive_time_us),
                row.limitations,
                Some(row.identity),
            )
        });
    write!(target, ",{},{},{age},{},", aux[0], aux[1], state.cadence_us).ok()?;
    append_family_state(target, state)?;
    target.push(',');
    append_limitations(target, limitations)?;
    append_identity(target, identity)
}

pub(super) fn append_metric(
    target: &mut String,
    row: MetricSnapshot,
    published_at_us: u64,
) -> Option<()> {
    write!(
        target,
        ";m,{},1,{},{},{},{},{},{},{},{},{},",
        row.identity.metric.code(),
        DataClass::V2DerivedMetric.code(),
        row.identity.formula.code(),
        row.identity.unit.code(),
        row.identity.window_us,
        u8::from(row.value.is_some()),
        row.value.unwrap_or_default().to_bits(),
        row.observed_at_us,
        published_at_us.saturating_sub(row.observed_at_us),
        row.availability.code()
    )
    .ok()?;
    append_limitations(target, row.limitations)
}

pub(super) fn append_quality(
    target: &mut String,
    family: ObservationFamily,
    row: Option<ReferenceSourceQuality>,
    published_at_us: u64,
) -> Option<()> {
    let present = u8::from(row.is_some());
    let (state, reason, requests, weight, rate_limits, depth, high_water, dropped, backoff, age) =
        row.map_or((0, 0, 0, 0, 0, 0, 0, 0, 0, 0), |value| {
            (
                value.state.code(),
                value.reason.code(),
                value.requests,
                value.provider_weight,
                value.rate_limits,
                value.queue_depth,
                value.queue_high_water,
                value.dropped_outputs,
                value.backoff_us,
                published_at_us.saturating_sub(value.identity.receive_time_us),
            )
        });
    write!(
        target,
        ";q,{},{ROW_SCHEMA},{},{present},{state},{reason},{requests},{weight},{rate_limits},{depth},{high_water},{dropped},{backoff},{age},",
        family.code(),
        DataClass::QualityMetadata.code(),
    )
    .ok()?;
    append_limitations(
        target,
        row.map_or(LimitationSet::default(), |value| value.limitations),
    )?;
    append_identity(target, row.map(|value| value.identity))
}

fn append_limitations(target: &mut String, values: LimitationSet) -> Option<()> {
    if values.is_empty() {
        target.push('-');
        return Some(());
    }
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            target.push('.');
        }
        write!(target, "{}", value.code()).ok()?;
    }
    Some(())
}

fn append_identity(target: &mut String, value: Option<ProviderSampleIdentity>) -> Option<()> {
    let Some(value) = value else {
        target.push_str(",0,0,-,0,0,0,0,0,0");
        return Some(());
    };
    let source = value.source;
    write!(
        target,
        ",{},{},{},{},{},{},{},{},{}",
        source.venue.code(),
        source.market_family.code(),
        source.pair.as_str(),
        source.route.code(),
        source.provenance.code(),
        source.source_generation,
        value.provider_sequence,
        value.event_time_us,
        value.receive_time_us
    )
    .ok()
}

pub(super) fn family_state(families: &[FamilySnapshot], family: ObservationFamily) -> FamilyState {
    families.iter().find(|value| value.family == family).map_or(
        FamilyState {
            availability: ObservationAvailability::Unavailable,
            coverage: None,
            cadence_us: 0,
        },
        |value| FamilyState {
            availability: value.availability,
            coverage: value.coverage,
            cadence_us: value.telemetry.observed_cadence_us.unwrap_or_default(),
        },
    )
}

fn append_family_state(target: &mut String, state: FamilyState) -> Option<()> {
    let (present, retained, complete) = state.coverage.map_or((0, 0, 0), |coverage| {
        (1, coverage.retained_samples, coverage.complete_samples)
    });
    write!(
        target,
        "{},{present},{retained},{complete}",
        state.availability.code()
    )
    .ok()
}

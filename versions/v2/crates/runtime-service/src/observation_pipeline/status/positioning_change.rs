//! Final source qualification only; persistence and rendering grant no authority.
use super::super::ingress::FamilyIngressSnapshot;
use std::fmt::Write;
use v2_market_observation::{
    FamilySnapshot, ObservationFamily,
    positioning::{
        change_qualification::{QualifiedGlobalAccountChangeSnapshot, qualify},
        snapshot::{GlobalAccountObservationSnapshot, GlobalAccountPublicationGate},
    },
};
type Pair = (
    Option<GlobalAccountObservationSnapshot>,
    Option<QualifiedGlobalAccountChangeSnapshot>,
    Option<GlobalAccountPublicationGate>,
);
pub(super) fn apply_publication(
    pair: &mut Pair,
    family: &mut FamilySnapshot,
    ingress: &FamilyIngressSnapshot,
) {
    if family.family != ObservationFamily::GlobalAccountRatio {
        return;
    }
    super::super::positioning_owner::apply_publication(&mut pair.0, family, ingress);
    match (&pair.0, &mut pair.1) {
        (Some(raw), Some(change)) => {
            pair.2 = Some(GlobalAccountPublicationGate {
                ingress_generation: ingress.generation,
                ingress_authoritative: ingress.authoritative,
            });
            *change = qualify(change.series, raw, change.application_ordinal);
        }
        (None, change) => {
            *change = None;
            pair.2 = None;
        }
        _ => {}
    }
}

/// Old sections own the budget; absent or unrepresentable GC1 never removes them.
pub(super) fn append_optional(
    payload: &mut String,
    snapshot: &v2_market_observation::ObservationSnapshot,
    limit: usize,
) {
    if payload.len() >= limit {
        return;
    }
    let (Some(raw), Some(change), Some(gate)) = (
        snapshot.global_account,
        snapshot.global_account_change,
        snapshot.global_account_publication_gate,
    ) else {
        return;
    };
    let series = change.series;
    let current = series.current.map(|p| p.fact);
    let tuple_bits = |f: v2_market_observation::positioning::snapshot::GlobalAccountFact| {
        let d = f.details;
        [
            d.long_short_ratio.to_bits(),
            d.long_account_fraction.to_bits(),
            d.short_account_fraction.to_bits(),
        ]
    };
    let same_bits = match (current, raw.latest) {
        (Some(a), Some(b)) => tuple_bits(a) == tuple_bits(b),
        (None, None) => true,
        _ => false,
    };
    let mut gated = raw;
    v2_market_observation::positioning::change_qualification::apply_publication_gate(
        &mut gated, gate,
    );
    if raw.schema_version != 1
        || series.schema_version != 1
        || series.identity.metric.code() != 6
        || series.identity.formula.code() != 6
        || series.identity.unit != v2_runtime_core::MeasurementUnit::Ratio
        || series.identity.window_us != 300_000_000
        || qualify(series, &raw, change.application_ordinal) != change
        || series.distinct_periods != raw.distinct_periods
        || current != raw.latest
        || !same_bits
        || gated.availability != raw.availability
        || gated.limitations != raw.limitations
        || raw.settings_revision != snapshot.settings_revision
        || raw.settings_fingerprint != snapshot.settings_fingerprint
        || raw.assessed_at_us > snapshot.published_at_us
    {
        return;
    }
    let bits = change
        .limitations
        .iter()
        .fold(0u64, |b, c| b | (1u64 << (c.code() - 1)));
    let mut section = String::with_capacity(320);
    let result = (|| {
        write!(
            section,
            ";gc1,1,{},{},{},{},",
            raw.settings_revision,
            raw.settings_fingerprint,
            series.assessed_at_us,
            series.source_generation
        )
        .ok()?;
        match change.application_ordinal {
            Some(n) => write!(section, "{n}").ok()?,
            None => section.push('-'),
        }
        write!(
            section,
            ",{},{},{},{},{},{},{},{},{},{}",
            series.identity.metric.code(),
            series.identity.formula.code(),
            series.identity.unit.code(),
            series.identity.window_us,
            change.availability.code(),
            bits,
            change.reason.code(),
            u8::from(series.value.is_some()),
            series.value.unwrap_or_default().to_bits(),
            series.distinct_periods
        )
        .ok()?;
        for period in [series.previous, series.current] {
            if let Some(p) = period {
                write!(
                    section,
                    ",1,{},{},{}",
                    p.fact.details.period_end_us,
                    p.revision,
                    p.fact.details.long_short_ratio.to_bits()
                )
                .ok()?;
            } else {
                section.push_str(",0,0,0,0");
            }
        }
        write!(
            section,
            ",{},{},{}",
            raw.latest
                .as_ref()
                .map_or("-", |f| f.header.sample.source.pair.as_str()),
            gate.ingress_generation,
            u8::from(gate.ingress_authoritative)
        )
        .ok()?;
        Some(())
    })();
    if result.is_some() && section.len() <= limit - payload.len() {
        payload.push_str(&section);
    }
}

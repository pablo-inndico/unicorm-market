//! F3 publication and optional operator projection; no formula or provider parsing.
use super::{ingress::FamilyIngressSnapshot, top_position_owner::TopPositionOwner};
use v2_market_observation::{
    FamilySnapshot, LimitationCode as L, ObservationAvailability as A, ObservationFamily,
    TopTraderPositionPublication,
    positioning::top_position::{
        change_qualification::qualify, snapshot::TopTraderPositionPublicationGate,
    },
};
pub(super) fn from_owner(
    owner: &TopPositionOwner,
    now: u64,
) -> Option<Box<TopTraderPositionPublication>> {
    let (raw, change) = owner.snapshot_pair(now)?;
    let (access_blocked, access_origin) = owner.access.snapshot();
    Some(Box::new(TopTraderPositionPublication {
        raw,
        change,
        gate: TopTraderPositionPublicationGate {
            ingress_generation: 0,
            ingress_authoritative: false,
        },
        access_origin,
        access_blocked,
    }))
}
pub(super) fn apply(
    p: &mut Option<Box<TopTraderPositionPublication>>,
    f: &mut FamilySnapshot,
    i: &FamilyIngressSnapshot,
) {
    if f.family != ObservationFamily::TopTraderPositionRatio {
        return;
    }
    let Some(p) = p else {
        return;
    };
    p.gate = TopTraderPositionPublicationGate {
        ingress_generation: i.generation,
        ingress_authoritative: i.authoritative,
    };
    let mut raw = Some(p.raw);
    super::top_position_owner::apply_publication(&mut raw, f, i);
    p.raw = raw.unwrap();
    if p.access_blocked {
        p.raw.availability = A::Unavailable;
        for limitation in [L::CredentialUnavailable, L::SourceUnavailable] {
            p.raw.limitations.insert(limitation);
        }
        f.availability = A::Unavailable;
        let additions = [L::CredentialUnavailable, L::SourceUnavailable];
        if additions.iter().any(|c| !f.limitations.contains(c)) {
            let mut limits = f.limitations.to_vec();
            for c in additions {
                if !limits.contains(&c) {
                    limits.push(c);
                }
            }
            limits.sort_by_key(|c| c.code());
            f.limitations = limits.into_boxed_slice();
        }
    }
    p.change = qualify(p.change.series, &p.raw, p.change.application_ordinal);
}
pub(super) fn append(
    output: &mut String,
    snapshot: &v2_market_observation::ObservationSnapshot,
    limit: usize,
) {
    use std::fmt::Write;
    let Some(p) = snapshot.top_position.as_deref() else {
        return;
    };
    let raw = &p.raw;
    let change = &p.change;
    if output.len() >= limit
        || raw.settings_revision != snapshot.settings_revision
        || raw.settings_fingerprint != snapshot.settings_fingerprint
        || raw.assessed_at_us > snapshot.published_at_us
        || change.series.identity.metric.code() != 8
        || change.series.identity.formula.code() != 6
    {
        return;
    }
    let fact = raw.latest;
    let details = fact.map(|f| f.details);
    let pair = fact
        .map(|f| f.header.sample.source.pair)
        .or_else(|| raw.quality.map(|q| q.header.sample.source.pair));
    let mut section = String::with_capacity(768);
    section.push_str(";tp1");
    macro_rules! cols {($($v:expr),*$(,)?)=>{$(if write!(section,",{}",$v).is_err(){return;})*};}
    cols!(
        1,
        raw.settings_revision,
        raw.settings_fingerprint,
        raw.assessed_at_us,
        raw.source_generation,
        raw.availability.code(),
        bits(raw.limitations),
        pair.as_ref().map_or("-", |p| p.as_str()),
        u8::from(fact.is_some()),
        details.map_or(0, |d| d.long_short_ratio.to_bits()),
        details.map_or(0, |d| d.long_position_fraction.to_bits()),
        details.map_or(0, |d| d.short_position_fraction.to_bits()),
        details.map_or(0, |d| d.period_us),
        details.map_or(0, |d| d.period_end_us),
        details.map_or(0, |d| d.request_started_us),
        fact.map_or(0, |f| f.header.sample.receive_time_us),
        details.map_or(0, |d| d.request_sequence),
        Optional(raw.provider_age_us),
        Optional(raw.receipt_age_us),
        Optional(raw.quality_age_us),
        raw.quality.map_or(0, |q| q.details.kind.code()),
        raw.reported_receipts,
        raw.distinct_periods,
        Optional(change.application_ordinal),
        change.availability.code(),
        u8::from(change.series.value.is_some()),
        change.series.value.unwrap_or_default().to_bits(),
        change.series.identity.metric.code(),
        change.series.identity.formula.code(),
        change.series.identity.unit.code(),
        change.series.identity.window_us,
        bits(change.limitations),
        change.reason.code(),
        p.gate.ingress_generation,
        u8::from(p.gate.ingress_authoritative),
        u8::from(p.access_blocked),
        u8::from(p.access_origin.is_some())
    );
    if let Some(o) = p.access_origin {
        let h = o.header;
        let s = h.sample.source;
        cols!(
            o.details.kind.code(),
            o.details.assessment_sequence,
            o.details.assessed_at_us,
            Optional(o.details.request_sequence),
            h.data_class.code(),
            h.family.code(),
            h.sample.provider_sequence,
            h.sample.event_time_us,
            h.sample.receive_time_us,
            bits(h.limitations),
            s.venue.code(),
            s.market_family.code(),
            s.pair.as_str(),
            s.route.code(),
            s.provenance.code(),
            s.source_generation,
            s.settings_revision,
            s.settings_fingerprint
        );
    } else {
        section.push_str(",0,0,0,0,0,0,0,0,0,0,0,0,-,0,0,0,0,0");
    }
    if section.len() <= limit - output.len() {
        output.push_str(&section);
    }
}
fn bits(l: v2_market_observation::LimitationSet) -> u64 {
    l.iter().fold(0, |b, c| b | (1u64 << (c.code() - 1)))
}
struct Optional(Option<u64>);
impl std::fmt::Display for Optional {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(v) => write!(f, "{v}"),
            None => f.write_str("-"),
        }
    }
}

pub(super) fn publish(
    p: &mut Option<Box<TopTraderPositionPublication>>,
    families: &mut [FamilySnapshot],
    ingress: &super::ingress::ObservationIngressSnapshot,
) {
    let Some(family) = families
        .iter_mut()
        .find(|f| f.family == ObservationFamily::TopTraderPositionRatio)
    else {
        *p = None;
        return;
    };
    let Some(input) = ingress.family(ObservationFamily::TopTraderPositionRatio) else {
        *p = None;
        return;
    };
    apply(p, family, input);
}

//! Conditional F3 final-publication proof. Never a runtime history prerequisite.
use super::{
    ObservationFamilyCapture, TopTraderPositionReplayError, TopTraderPositionReplayTarget,
};
use crate::observation::replay_origin::{LocalReplayOrigin as Origin, locate};
use v2_market_observation::{ObservationSnapshot, TopTraderPositionPublication};
use v2_runtime_core::SharedSettingsSnapshot;
/// Actual retained runtime context; jointly fabricated gates/inputs are not authenticated.
#[derive(Clone, Debug, PartialEq)]
pub struct TopTraderPositionPublicationContext {
    pub schema_version: u16,
    pub published_at_us: u64,
    pub publication: TopTraderPositionPublication,
}
/// Original access from older Settings is only observed context without input linkage.
#[derive(Clone, Debug, PartialEq)]
pub struct TopTraderPositionPublicationReplay {
    pub publication: TopTraderPositionPublication,
    pub access_origin_reconstructed: bool,
}
impl TopTraderPositionPublicationContext {
    /// Copy actual coherent runtime metadata; absence is never an assumed healthy gate.
    pub fn from_snapshot(s: &ObservationSnapshot) -> Option<Self> {
        let p = s.top_position.as_deref()?;
        let context = Self {
            schema_version: 1,
            published_at_us: s.published_at_us,
            publication: p.clone(),
        };
        (s.schema_version == v2_market_observation::OBSERVATION_SCHEMA_VERSION
            && s.settings_revision == p.raw.settings_revision
            && s.settings_fingerprint == p.raw.settings_fingerprint
            && context_valid(&context))
        .then_some(context)
    }
}
/// Reconstruct current owner inputs and compare the exact observed publication.
/// An older access origin is retained as observed context, not claimed as replayed input.
pub fn replay_top_position_publication_at(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
    context: Option<&TopTraderPositionPublicationContext>,
) -> Result<TopTraderPositionPublicationReplay, TopTraderPositionReplayError> {
    replay_top_position_publication_located(capture, settings, target, context).map_err(|e| e.error)
}

fn replay_top_position_publication_at_inner(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
    context: Option<&TopTraderPositionPublicationContext>,
    origin: &mut Option<Origin>,
) -> Result<TopTraderPositionPublicationReplay, TopTraderPositionReplayError> {
    let fail = |field: &str, reason: &str| TopTraderPositionReplayError {
        first_divergent_input: format!(
            "top-position/{}/{}/publication/{field}",
            target.source_generation,
            target.application_ordinal.unwrap_or(0)
        ),
        reason: reason.into(),
    };
    let c = context.ok_or_else(|| fail("context", "missing observed publication context"))?;
    let p = &c.publication;
    if c.schema_version != 1
        || c.published_at_us < target.assessed_at_us
        || p.raw.assessed_at_us != target.assessed_at_us
        || p.raw.source_generation != target.source_generation
        || p.raw.settings_revision != settings.revision()
        || p.raw.settings_fingerprint != settings.fingerprint()
        || p.change.application_ordinal != target.application_ordinal
        || !origin_valid(p, c.published_at_us)
    {
        return Err(fail(
            "context",
            "incompatible identity, boundary or access provenance",
        ));
    }
    let Some((mut raw, change)) =
        super::top_position_replay::replay_top_position_pair_located(capture, settings, target)
            .map_err(|e| {
                *origin = e.origin;
                e.error
            })?
    else {
        return Err(fail("owner", "no reconstructed owner"));
    };
    *origin = None;
    apply_gates(&mut raw, p.gate, p.access_blocked);
    if let Some(field) = raw_difference(&raw, &p.raw) {
        return Err(fail(
            &format!("raw/{field}"),
            "published raw differs from reconstructed inputs",
        ));
    }
    let change = v2_market_observation::positioning::top_position::change_qualification::qualify(
        change.series,
        &raw,
        change.application_ordinal,
    );
    if !same_change(&change, &p.change) {
        return Err(fail(
            "change",
            "published qualified change differs from reconstruction",
        ));
    }
    let linked = match p.access_origin {
        None => !p.access_blocked,
        Some(origin) => Some(origin) == raw.access_refusal,
    };
    Ok(TopTraderPositionPublicationReplay {
        publication: TopTraderPositionPublication {
            raw,
            change,
            gate: p.gate,
            access_origin: p.access_origin,
            access_blocked: p.access_blocked,
        },
        access_origin_reconstructed: linked,
    })
}
fn origin_valid(p: &TopTraderPositionPublication, cut: u64) -> bool {
    match p.access_origin {
      None=>true,
      Some(o)=>p.access_blocked&&o.details.kind==v2_market_observation::positioning::top_position::quality::TopTraderPositionQualityKind::AccessRejected
        &&o.details.assessed_at_us<=cut&&o.details.matches_header(&o.header),
    }
}
fn context_valid(c: &TopTraderPositionPublicationContext) -> bool {
    use v2_market_observation::positioning::top_position::change_qualification::qualify;
    let p = &c.publication;
    if c.schema_version != 1
        || p.raw.schema_version != 1
        || p.raw.source_generation == 0
        || p.raw.assessed_at_us == 0
        || c.published_at_us < p.raw.assessed_at_us
        || p.change.application_ordinal.is_none_or(|n| n == 0)
        || !origin_valid(p, c.published_at_us)
        || !same_change(
            &qualify(p.change.series, &p.raw, p.change.application_ordinal),
            &p.change,
        )
    {
        return false;
    }
    let mut gated = p.raw;
    apply_gates(&mut gated, p.gate, p.access_blocked);
    raw_difference(&gated, &p.raw).is_none()
}
fn apply_gates(
    raw:&mut v2_market_observation::positioning::top_position::snapshot::TopTraderPositionObservationSnapshot,
    gate:v2_market_observation::positioning::top_position::snapshot::TopTraderPositionPublicationGate,
    blocked: bool,
) {
    v2_market_observation::positioning::top_position::change_qualification::apply_publication_gate(
        raw, gate,
    );
    if blocked {
        raw.availability = v2_market_observation::ObservationAvailability::Unavailable;
        raw.limitations
            .insert(v2_market_observation::LimitationCode::SourceUnavailable);
        raw.limitations
            .insert(v2_market_observation::LimitationCode::CredentialUnavailable);
    }
}
fn fact_bits(
    f: v2_market_observation::positioning::top_position::TopTraderPositionFact,
) -> [u64; 3] {
    let d = f.details;
    [
        d.long_short_ratio.to_bits(),
        d.long_position_fraction.to_bits(),
        d.short_position_fraction.to_bits(),
    ]
}
fn same_change(
    a:&v2_market_observation::positioning::top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot,
    b:&v2_market_observation::positioning::top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot,
) -> bool {
    a == b
        && a.series.value.map(f64::to_bits) == b.series.value.map(f64::to_bits)
        && [a.series.previous, a.series.current]
            .into_iter()
            .zip([b.series.previous, b.series.current])
            .all(|(a, b)| a.map(|p| fact_bits(p.fact)) == b.map(|p| fact_bits(p.fact)))
}
fn raw_difference(
    a: &v2_market_observation::positioning::top_position::snapshot::TopTraderPositionObservationSnapshot,
    b: &v2_market_observation::positioning::top_position::snapshot::TopTraderPositionObservationSnapshot,
) -> Option<&'static str> {
    macro_rules! compare {
        ($($field:ident),+ $(,)?) => { $(if a.$field != b.$field { return Some(stringify!($field)); })+ };
    }
    compare!(
        schema_version,
        settings_revision,
        settings_fingerprint,
        source_generation,
        assessed_at_us,
        latest,
        quality,
        access_refusal,
        request_watermark,
        reported_receipts,
        distinct_periods,
        unknown_lineage_overflows,
        provider_age_us,
        receipt_age_us,
        quality_age_us,
        availability,
        limitations
    );
    if let (Some(a), Some(b)) = (a.latest, b.latest) {
        let a = a.details;
        let b = b.details;
        if [
            a.long_short_ratio.to_bits(),
            a.long_position_fraction.to_bits(),
            a.short_position_fraction.to_bits(),
        ] != [
            b.long_short_ratio.to_bits(),
            b.long_position_fraction.to_bits(),
            b.short_position_fraction.to_bits(),
        ] {
            return Some("latest/value_bits");
        }
    }
    None
}

#[cfg(test)]
use super::top_position_replay::fixture;
#[cfg(test)]
#[path = "top_position_publication_replay_spec.rs"]
mod spec;

pub(in crate::observation) fn replay_top_position_publication_located(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
    context: Option<&TopTraderPositionPublicationContext>,
) -> Result<
    TopTraderPositionPublicationReplay,
    crate::observation::replay_origin::LocatedReplayError<TopTraderPositionReplayError>,
> {
    locate(|origin| {
        replay_top_position_publication_at_inner(capture, settings, target, context, origin)
    })
}

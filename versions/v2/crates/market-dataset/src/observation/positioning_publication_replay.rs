//! Conditional publication proof from a retained snapshot, never an online dependency.
use super::{GlobalAccountReplayError, GlobalAccountReplayTarget, ObservationFamilyCapture};
use crate::observation::replay_origin::{LocalReplayOrigin as Origin, locate};
use v2_market_observation::{
    ObservationSnapshot,
    positioning::{
        change_qualification::{
            QualifiedGlobalAccountChangeSnapshot, apply_publication_gate, qualify,
        },
        snapshot::{GlobalAccountObservationSnapshot, GlobalAccountPublicationGate},
    },
};
use v2_runtime_core::SharedSettingsSnapshot;

/// Versioned observed publication context. Provenance must be an actual snapshot.
/// Consistency checks cannot authenticate jointly fabricated raw data and gates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobalAccountPublicationContext {
    pub schema_version: u16,
    pub published_at_us: u64,
    pub application_ordinal: Option<u64>,
    pub raw: GlobalAccountObservationSnapshot,
    pub gate: GlobalAccountPublicationGate,
}
impl GlobalAccountPublicationContext {
    /// Copy observed metadata only; missing or incoherent state supplies no proof.
    pub fn from_snapshot(snapshot: &ObservationSnapshot) -> Option<Self> {
        let raw = snapshot.global_account?;
        let change = snapshot.global_account_change?;
        let gate = snapshot.global_account_publication_gate?;
        if snapshot.schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION
            || snapshot.settings_revision != raw.settings_revision
            || snapshot.settings_fingerprint != raw.settings_fingerprint
            || snapshot.published_at_us < raw.assessed_at_us
            || change.application_ordinal.is_none_or(|n| n == 0)
            || qualify(change.series, &raw, change.application_ordinal) != change
        {
            return None;
        }
        let mut gated = raw;
        apply_publication_gate(&mut gated, gate);
        if raw_difference(&gated, &raw).is_some() {
            return None;
        }
        Some(Self {
            schema_version: 1,
            published_at_us: snapshot.published_at_us,
            application_ordinal: change.application_ordinal,
            raw,
            gate,
        })
    }
}
/// Reconstruct and qualify a publication using explicit observed ingress context.
/// Missing context cannot be replaced with an assumed authoritative ingress.
pub fn replay_global_account_publication_at(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: GlobalAccountReplayTarget,
    context: Option<&GlobalAccountPublicationContext>,
) -> Result<Option<QualifiedGlobalAccountChangeSnapshot>, GlobalAccountReplayError> {
    replay_global_account_publication_located(capture, settings, target, context)
        .map_err(|e| e.error)
}

fn replay_global_account_publication_at_inner(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: GlobalAccountReplayTarget,
    context: Option<&GlobalAccountPublicationContext>,
    origin: &mut Option<Origin>,
) -> Result<Option<QualifiedGlobalAccountChangeSnapshot>, GlobalAccountReplayError> {
    let fail = |field: &str, reason: &str| GlobalAccountReplayError {
        first_divergent_input: format!(
            "global-account/{}/{}/publication/{field}",
            target.source_generation,
            target.application_ordinal.unwrap_or(0)
        ),
        reason: reason.into(),
    };
    let context = context.ok_or_else(|| fail("context", "missing observed publication context"))?;
    if context.schema_version != 1
        || context.application_ordinal != target.application_ordinal
        || context.raw.settings_revision != settings.revision()
        || context.raw.settings_fingerprint != settings.fingerprint()
        || context.raw.source_generation != target.source_generation
        || context.raw.assessed_at_us != target.assessed_at_us
        || context.published_at_us < target.assessed_at_us
    {
        return Err(fail(
            "context",
            "incompatible identity, boundary or publication clock",
        ));
    }
    let pair =
        super::positioning_replay::replay_global_account_pair_located(capture, settings, target)
            .map_err(|e| {
                *origin = e.origin;
                e.error
            })?;
    *origin = None;
    let Some((mut raw, change)) = pair else {
        return Err(fail("owner", "no reconstructable applied owner"));
    };
    apply_publication_gate(&mut raw, context.gate);
    if let Some(field) = raw_difference(&raw, &context.raw) {
        return Err(fail(
            &format!("raw/{field}"),
            "published raw state differs from reconstruction",
        ));
    }
    Ok(Some(qualify(
        change.series,
        &raw,
        change.application_ordinal,
    )))
}

/// Compare all fields, including signed-zero bits that PartialEq deliberately aliases.
fn raw_difference(
    a: &GlobalAccountObservationSnapshot,
    b: &GlobalAccountObservationSnapshot,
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
            a.long_account_fraction.to_bits(),
            a.short_account_fraction.to_bits(),
        ] != [
            b.long_short_ratio.to_bits(),
            b.long_account_fraction.to_bits(),
            b.short_account_fraction.to_bits(),
        ] {
            return Some("latest/value_bits");
        }
    }
    None
}

#[cfg(test)]
#[path = "positioning_publication_replay_spec.rs"]
mod spec;

pub(in crate::observation) fn replay_global_account_publication_located(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: GlobalAccountReplayTarget,
    context: Option<&GlobalAccountPublicationContext>,
) -> Result<
    Option<QualifiedGlobalAccountChangeSnapshot>,
    crate::observation::replay_origin::LocatedReplayError<GlobalAccountReplayError>,
> {
    locate(|origin| {
        replay_global_account_publication_at_inner(capture, settings, target, context, origin)
    })
}

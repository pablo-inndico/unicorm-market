//! Explicit off-path reconstruction; never an online history dependency.
use super::ObservationFamilyCapture;
use crate::observation::replay_origin::{LocalReplayOrigin as Origin, locate};
use v2_market_observation::positioning::top_position::change_qualification::QualifiedTopTraderPositionChangeSnapshot;
use v2_market_observation::positioning::top_position::snapshot::TopTraderPositionObservationSnapshot;
use v2_market_observation::{
    MetricSnapshot, ObservationFamily, positioning::top_position::state::TopTraderPositionState,
};
use v2_runtime_core::SharedSettingsSnapshot;

/// Exact applied-owner assessment boundary, including equal-clock inputs.
/// Final publication ingress gates require a separate observed publication context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TopTraderPositionReplayTarget {
    pub assessed_at_us: u64,
    pub source_generation: u64,
    pub application_ordinal: Option<u64>,
}
/// First input/field that prevents a verified reconstruction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopTraderPositionReplayError {
    pub first_divergent_input: String,
    pub reason: String,
}
/// Recompute F3 from a complete contextual cold prefix and the full Settings Arc.
/// Raw legacy records remain readable but do not prove qualified change.
pub fn replay_top_position_family_at(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
) -> Result<Option<QualifiedTopTraderPositionChangeSnapshot>, TopTraderPositionReplayError> {
    Ok(replay_top_position_pair_at(capture, settings, target)?.map(|(_, change)| change))
}
pub type TopTraderPositionReplayPair = (
    TopTraderPositionObservationSnapshot,
    QualifiedTopTraderPositionChangeSnapshot,
);
/// Internal reconstruction shared with final-publication proof; no stored output is installed.
pub fn replay_top_position_pair_at(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
) -> Result<Option<TopTraderPositionReplayPair>, TopTraderPositionReplayError> {
    replay_top_position_pair_located(capture, settings, target).map_err(|e| e.error)
}

fn replay_top_position_pair_at_inner(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
    origin: &mut Option<Origin>,
) -> Result<Option<TopTraderPositionReplayPair>, TopTraderPositionReplayError> {
    let fail = |field: &str, reason: &str| {
        error(
            target.source_generation,
            target.application_ordinal.unwrap_or(0),
            field,
            reason,
        )
    };
    let ordinal = target
        .application_ordinal
        .ok_or_else(|| fail("target", "unrepresentable application boundary"))?;
    if target.assessed_at_us == 0 || target.source_generation == 0 || ordinal == 0 {
        return Err(fail("target", "a recorded positive boundary is required"));
    }
    if settings.schema_version() < 9
        || !settings
            .candidate()
            .observation_policy
            .top_trader_position_ratio_sampler
    {
        return Err(fail("settings", "F3 policy is not enabled and supported"));
    }
    if capture.base_capture_run_id.is_none()
        || capture.incomplete.is_some()
        || !capture.losses.is_empty()
        || capture.lineage_overflow != 0
        || !capture.historical_dispositions.is_empty()
        || capture.duplicate_disposition_overflow != 0
        || capture.changed_tuple_disposition_overflow != 0
        || capture.temporal_regression_disposition_overflow != 0
        || capture.settings_mismatch_disposition_overflow != 0
    {
        return Err(fail(
            "capture",
            "incomplete, unlinked, foreign or loss-bearing capture",
        ));
    }
    let mut rows = Vec::with_capacity(capture.records.len());
    for (physical_index, row) in capture.records.iter().enumerate() {
        *origin = Some(Origin::Record(physical_index));
        let source = row.observation.header.sample.source;
        let context = row
            .top_position_change
            .as_deref()
            .ok_or_else(|| fail("context", "missing P1 cold-prefix provenance"))?;
        let n = context.application_ordinal;
        let generation = source.source_generation;
        if row.observation.header.family != ObservationFamily::TopTraderPositionRatio
            || !super::record::record_is_semantically_valid(row)
        {
            return Err(error(
                generation,
                n,
                "record",
                "malformed or foreign F3 record",
            ));
        }
        if source.settings_revision != settings.revision()
            || source.settings_fingerprint != settings.fingerprint()
            || source.pair.as_str() != settings.pair().as_str()
        {
            return Err(error(generation, n, "settings", "foreign Settings or pair"));
        }
        rows.push(((generation, n), row, *context, physical_index));
    }
    *origin = None;
    rows.sort_by_key(|(key, _, _, _)| *key);
    if let Some(pair) = rows.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        *origin = Some(Origin::Record(pair[1].3));
        return Err(error(
            pair[1].0.0,
            pair[1].0.1,
            "ordinal",
            "duplicate or repeated cold-owner history",
        ));
    }
    let key = (target.source_generation, ordinal);
    let end = rows
        .iter()
        .position(|row| row.0 == key)
        .ok_or_else(|| fail("target", "requested boundary is absent"))?;
    if rows
        .get(end + 1)
        .is_some_and(|row| row.2.admitted_at_us < target.assessed_at_us)
    {
        return Err(fail(
            "target",
            "a later application precedes the requested assessment",
        ));
    }
    let mut owner = TopTraderPositionState::new(settings.clone());
    let mut previous: (u64, u64) = (0, 0);
    let mut last_admission = 0;
    for (key, row, context, physical_index) in &rows[..=end] {
        *origin = Some(Origin::Record(*physical_index));
        let (generation, n) = *key;
        let expected = if generation == previous.0 {
            previous.1.checked_add(1)
        } else {
            Some(1)
        };
        if expected != Some(n) {
            return Err(error(
                generation,
                n,
                "ordinal",
                "missing cold prefix or application gap",
            ));
        }
        let at = context.admitted_at_us;
        if at < last_admission
            || at > target.assessed_at_us
            || row.observation.header.sample.receive_time_us > target.assessed_at_us
            || super::replay::assessment::record_availability(row).0 > target.assessed_at_us
        {
            return Err(error(
                generation,
                n,
                "clock",
                "regressed or future admission/receive time",
            ));
        }
        let input = v2_market_observation::positioning::top_position::from_typed_observation(
            row.observation,
        )
        .ok_or_else(|| error(generation, n, "input", "invalid F3 projection"))?;
        if !owner.apply(input, &settings, at) {
            return Err(error(
                generation,
                n,
                "input",
                "domain refused the recorded application",
            ));
        }
        let actual = owner.change_snapshot(at).expect("enabled F3 owner");
        if actual.application_ordinal != Some(n) {
            return Err(error(
                generation,
                n,
                "ordinal",
                "reconstructed application boundary diverges",
            ));
        }
        if let Some(field) = metric_difference(actual.as_metric(), row.metrics[0]) {
            return Err(error(
                generation,
                n,
                field,
                "saved metric diverges from recomputed input",
            ));
        }
        previous = *key;
        last_admission = at;
    }
    Ok(owner.snapshot_pair(target.assessed_at_us))
}
fn error(generation: u64, ordinal: u64, field: &str, reason: &str) -> TopTraderPositionReplayError {
    TopTraderPositionReplayError {
        first_divergent_input: format!("top-position/{generation}/{ordinal}/{field}"),
        reason: reason.into(),
    }
}
fn metric_difference(actual: MetricSnapshot, saved: MetricSnapshot) -> Option<&'static str> {
    if actual.identity != saved.identity {
        Some("metric/identity")
    } else if actual.observed_at_us != saved.observed_at_us {
        Some("metric/observed_at_us")
    } else if actual.availability != saved.availability {
        Some("metric/availability")
    } else if actual.limitations != saved.limitations {
        Some("metric/limitations")
    } else if actual.value.map(f64::to_bits) != saved.value.map(f64::to_bits) {
        Some("metric/value")
    } else {
        None
    }
}
#[cfg(test)]
#[path = "top_position_replay_access_spec.rs"]
mod access_spec;
#[cfg(test)]
#[path = "top_position_replay_fixture.rs"]
pub(super) mod fixture;
#[cfg(test)]
#[path = "top_position_replay_spec.rs"]
mod spec;

pub(in crate::observation) fn replay_top_position_pair_located(
    capture: &ObservationFamilyCapture,
    settings: SharedSettingsSnapshot,
    target: TopTraderPositionReplayTarget,
) -> Result<
    Option<TopTraderPositionReplayPair>,
    crate::observation::replay_origin::LocatedReplayError<TopTraderPositionReplayError>,
> {
    locate(|origin| replay_top_position_pair_at_inner(capture, settings, target, origin))
}

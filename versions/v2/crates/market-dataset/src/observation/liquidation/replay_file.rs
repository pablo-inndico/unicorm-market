use super::{LiquidationQualityRead, LiquidationReplayError, replay_liquidation_records_located};
use crate::observation::replay_origin::{LocalReplayOrigin as Origin, locate};
use crate::observation::{
    BaseCaptureRunId, INCOMPLETE_MARKER, ObservationRecorderSet, read_observation_family,
};
use std::path::Path;
use v2_market_observation::ObservationFamily;
use v2_market_observation::liquidation::LiquidationWindowView;
use v2_runtime_core::SharedSettingsSnapshot;

/// Verify a requested complete family capture with its full applied Settings.
/// Reject unresolved capture quality; never extrapolate beyond recorded assessments.
pub fn replay_liquidation_family(
    root: &Path,
    capture: &BaseCaptureRunId,
    settings: &SharedSettingsSnapshot,
) -> Result<Option<LiquidationWindowView>, LiquidationReplayError> {
    let family = ObservationFamily::ForcedLiquidation;
    let family_root = ObservationRecorderSet::family_root(
        root,
        settings.revision(),
        settings.fingerprint(),
        capture,
        family,
    );
    let fail = |field: &str, reason: String| LiquidationReplayError {
        first_divergent_input: family_root.join(field).display().to_string(),
        reason,
    };
    let data = read_observation_family(
        root,
        capture,
        settings.revision(),
        settings.fingerprint(),
        family,
    )
    .map_err(|reason| fail("reader", reason))?;
    replay_loaded_capture(&data, settings, &family_root)
}

pub(in crate::observation) fn replay_loaded_capture(
    data: &crate::observation::ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
    family_root: &Path,
) -> Result<Option<LiquidationWindowView>, LiquidationReplayError> {
    replay_loaded_capture_located(data, settings, family_root).map_err(|e| e.error)
}

fn replay_loaded_capture_inner(
    data: &crate::observation::ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
    family_root: &Path,
    origin: &mut Option<Origin>,
) -> Result<Option<LiquidationWindowView>, LiquidationReplayError> {
    let fail = |field: &str, reason: String| LiquidationReplayError {
        first_divergent_input: family_root.join(field).display().to_string(),
        reason,
    };
    if data.incomplete.is_some() {
        return Err(fail(
            INCOMPLETE_MARKER,
            "incomplete liquidation family capture".into(),
        ));
    }
    if data.lineage_overflow > 0 {
        return Err(fail(
            "losses/overflow",
            "unknown liquidation loss scope".into(),
        ));
    }
    let result = replay_liquidation_records_located(&data.records, settings).map_err(|e| {
        *origin = e.origin;
        e.error
    })?;
    *origin = None;
    // The accepted driver validates transitions before this linear coverage fold.
    let mut owner_generation = 0;
    let mut known = (0, 0);
    let mut opaque = 0;
    for ctx in data.records.iter().filter_map(|r| r.liquidation.as_deref()) {
        owner_generation = owner_generation.max(ctx.owner_generation);
        if ctx.quality.read == LiquidationQualityRead::Healthy {
            known = known.max((
                ctx.quality.loss_generation,
                ctx.quality.loss_receive_time_us,
            ));
            opaque = opaque.max(ctx.quality.opaque_generation);
        }
    }
    for (index, loss) in data.losses.iter().enumerate() {
        *origin = Some(Origin::Loss(index));
        let generation = loss.source_generation;
        if generation == 0 {
            return Err(fail(
                &format!("losses/{index}"),
                "unknown loss generation cannot be retired".into(),
            ));
        }
        let retired = generation < owner_generation;
        let covered = (opaque != 0 && opaque == generation)
            || (loss.receive_time_us != 0
                && known.0 == generation
                && known.1 >= loss.receive_time_us);
        if !retired && !covered {
            return Err(fail(
                &format!("losses/{index}"),
                "unassessed source-loss tail cannot certify whole-family replay".into(),
            ));
        }
    }
    Ok(result)
}

#[cfg(test)]
#[path = "file_replay_spec.rs"]
mod spec;

pub(in crate::observation) fn replay_loaded_capture_located(
    data: &crate::observation::ObservationFamilyCapture,
    settings: &SharedSettingsSnapshot,
    family_root: &Path,
) -> Result<
    Option<LiquidationWindowView>,
    crate::observation::replay_origin::LocatedReplayError<LiquidationReplayError>,
> {
    locate(|origin| replay_loaded_capture_inner(data, settings, family_root, origin))
}

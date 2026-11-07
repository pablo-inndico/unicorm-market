use std::{collections::BTreeSet, path::Path};

use v2_market_observation::{
    RpiDepthAvailability, RpiDepthLossCause, RpiDepthLossLineage, RpiDepthObservation,
    SourceIdentity,
};
use v2_runtime_core::ExactBookLevel;

use super::validation_provenance::{
    validate_generation_provenance, validate_identity, validate_observation_provenance,
};
use super::{RpiDepthCompletion, RpiDepthSegmentManifest};
use super::{RpiDepthGenerationReason, RpiDepthRecord};
use crate::observation::BaseCaptureRunId;

pub(super) fn validate_record(record: &RpiDepthRecord) -> Result<(), String> {
    match record {
        RpiDepthRecord::Observation(value) => validate_observation(value),
        RpiDepthRecord::Loss(value) => validate_loss(value),
        RpiDepthRecord::Generation(value) => {
            validate_identity(value.identity)?;
            if value.transition_time_us == 0
                || value
                    .previous_generation
                    .is_some_and(|previous| previous >= value.identity.source_generation)
                || matches!(value.reason, RpiDepthGenerationReason::Started)
                    != value.previous_generation.is_none()
            {
                return Err("invalid RPI generation transition".to_owned());
            }
            validate_generation_provenance(value)
        }
        RpiDepthRecord::Quality(value) => {
            validate_identity(value.identity)?;
            let quality = value.quality;
            if value.measured_at_us == 0
                || quality.source_generation != value.identity.source_generation
                || quality.retained_bid_levels > 1_000
                || quality.retained_ask_levels > 1_000
                || quality.bid_depth_coverage_bps > 10_000
                || quality.ask_depth_coverage_bps > 10_000
            {
                return Err("invalid RPI quality record".to_owned());
            }
            Ok(())
        }
    }
}

pub(crate) fn record_identity(record: &RpiDepthRecord) -> Option<SourceIdentity> {
    match record {
        RpiDepthRecord::Observation(value) => Some(value.identity()),
        RpiDepthRecord::Generation(value) => Some(value.identity),
        RpiDepthRecord::Quality(value) => Some(value.identity),
        RpiDepthRecord::Loss(_) => None,
    }
}

pub(crate) fn record_lineage(record: &RpiDepthRecord) -> RpiDepthLossLineage {
    match record {
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(value)) => RpiDepthLossLineage {
            cause: RpiDepthLossCause::AdmissionByteLimit,
            expected_previous_u: None,
            observed_pu: None,
            observed_first_u: None,
            observed_final_u: None,
            snapshot_update_id: Some(value.last_update_id),
            source_generation: value.identity.source_generation,
            apply_ordinal: value.apply_ordinal,
            transport_receive_time_us: value.transport_receive_time_us,
            admission_time_us: value.admission_time_us,
        },
        RpiDepthRecord::Observation(RpiDepthObservation::Delta(value)) => RpiDepthLossLineage {
            cause: RpiDepthLossCause::AdmissionByteLimit,
            expected_previous_u: Some(value.previous_final_update_id),
            observed_pu: Some(value.previous_final_update_id),
            observed_first_u: Some(value.first_update_id),
            observed_final_u: Some(value.final_update_id),
            snapshot_update_id: None,
            source_generation: value.identity.source_generation,
            apply_ordinal: value.apply_ordinal,
            transport_receive_time_us: value.transport_receive_time_us,
            admission_time_us: value.admission_time_us,
        },
        RpiDepthRecord::Loss(value) => *value,
        RpiDepthRecord::Generation(value) => RpiDepthLossLineage {
            cause: RpiDepthLossCause::AdmissionByteLimit,
            expected_previous_u: None,
            observed_pu: None,
            observed_first_u: None,
            observed_final_u: None,
            snapshot_update_id: None,
            source_generation: value.identity.source_generation,
            apply_ordinal: 0,
            transport_receive_time_us: value.transition_time_us,
            admission_time_us: value.transition_time_us,
        },
        RpiDepthRecord::Quality(value) => RpiDepthLossLineage {
            cause: RpiDepthLossCause::AdmissionByteLimit,
            expected_previous_u: None,
            observed_pu: None,
            observed_first_u: None,
            observed_final_u: None,
            snapshot_update_id: None,
            source_generation: value.identity.source_generation,
            apply_ordinal: value.apply_ordinal,
            transport_receive_time_us: value.measured_at_us,
            admission_time_us: value.measured_at_us,
        },
    }
}

fn validate_observation(value: &RpiDepthObservation) -> Result<(), String> {
    let (identity, grid, provenance, bids, asks, transport, admission, level_limit, valid_sequence) =
        match value {
            RpiDepthObservation::Snapshot(value) => (
                value.identity,
                value.grid,
                value.grid_provenance,
                value.bids.as_slice(),
                value.asks.as_slice(),
                value.transport_receive_time_us,
                value.admission_time_us,
                1_000,
                value.last_update_id > 0 && value.apply_ordinal == 0,
            ),
            RpiDepthObservation::Delta(value) => (
                value.identity,
                value.grid,
                value.grid_provenance,
                value.bids.as_slice(),
                value.asks.as_slice(),
                value.transport_receive_time_us,
                value.admission_time_us,
                2_000,
                value.first_update_id <= value.final_update_id && value.apply_ordinal > 0,
            ),
        };
    validate_identity(identity)?;
    validate_observation_provenance(identity, grid, provenance, transport)?;
    if grid.validate().is_err()
        || bids.len() > level_limit
        || asks.len() > level_limit
        || transport > admission
        || !valid_sequence
        || !valid_levels(bids, matches!(value, RpiDepthObservation::Snapshot(_)))
        || !valid_levels(asks, matches!(value, RpiDepthObservation::Snapshot(_)))
    {
        return Err("invalid RPI observation payload".to_owned());
    }
    Ok(())
}

fn valid_levels(levels: &[ExactBookLevel], snapshot: bool) -> bool {
    let mut prices = BTreeSet::new();
    levels.iter().all(|level| {
        level.price.0 > 0
            && if snapshot {
                level.quantity.0 > 0
            } else {
                level.quantity.0 >= 0
            }
            && prices.insert(level.price)
    })
}

fn validate_loss(value: &RpiDepthLossLineage) -> Result<(), String> {
    if value.source_generation == 0 || value.transport_receive_time_us > value.admission_time_us {
        return Err("invalid RPI loss lineage".to_owned());
    }
    let snapshot = value.snapshot_update_id.is_some()
        && value.expected_previous_u.is_none()
        && value.observed_pu.is_none()
        && value.observed_first_u.is_none()
        && value.observed_final_u.is_none();
    let delta_tuple = (
        value.expected_previous_u,
        value.observed_pu,
        value.observed_first_u,
        value.observed_final_u,
        value.snapshot_update_id,
    );
    let delta = matches!(
        delta_tuple,
        (Some(_), Some(_), Some(first), Some(final_id), Some(_)) if first <= final_id
    );
    let ingress_delta = matches!(
        delta_tuple,
        (None, Some(_), Some(first), Some(final_id), None) if first <= final_id
    );
    let valid = match value.cause {
        RpiDepthLossCause::InvalidSnapshot => snapshot,
        RpiDepthLossCause::DuplicateOrdinal
        | RpiDepthLossCause::ApplyOrdinalGap
        | RpiDepthLossCause::SequenceGap
        | RpiDepthLossCause::GridChanged
        | RpiDepthLossCause::InvalidLevel => delta,
        RpiDepthLossCause::AdmissionItemLimit
        | RpiDepthLossCause::AdmissionByteLimit
        | RpiDepthLossCause::IngressDisconnected => snapshot || delta || ingress_delta,
    };
    valid
        .then_some(())
        .ok_or_else(|| "invalid RPI loss tuple".to_owned())
}

pub(super) fn loss_code(value: RpiDepthLossCause) -> u8 {
    use RpiDepthLossCause::*;
    match value {
        InvalidSnapshot => 1,
        DuplicateOrdinal => 2,
        ApplyOrdinalGap => 3,
        SequenceGap => 4,
        GridChanged => 5,
        InvalidLevel => 6,
        AdmissionItemLimit => 7,
        AdmissionByteLimit => 8,
        IngressDisconnected => 9,
    }
}

pub(super) fn loss_from_code(code: u8) -> Result<RpiDepthLossCause, String> {
    use RpiDepthLossCause::*;
    [
        InvalidSnapshot,
        DuplicateOrdinal,
        ApplyOrdinalGap,
        SequenceGap,
        GridChanged,
        InvalidLevel,
        AdmissionItemLimit,
        AdmissionByteLimit,
        IngressDisconnected,
    ]
    .get(usize::from(code.saturating_sub(1)))
    .copied()
    .ok_or_else(|| "unknown RPI loss cause".to_owned())
}

pub(super) fn availability_code(value: RpiDepthAvailability) -> u8 {
    use RpiDepthAvailability::*;
    match value {
        Warming => 1,
        Ready => 2,
        Stale => 3,
        Recovering => 4,
        Unavailable => 5,
    }
}

pub(super) fn availability_from_code(code: u8) -> Result<RpiDepthAvailability, String> {
    use RpiDepthAvailability::*;
    [Warming, Ready, Stale, Recovering, Unavailable]
        .get(usize::from(code.saturating_sub(1)))
        .copied()
        .ok_or_else(|| "unknown RPI availability".to_owned())
}

pub(crate) fn validate_completion(
    value: &RpiDepthCompletion,
    run: &Path,
    base: &BaseCaptureRunId,
    revision: u64,
    fingerprint: u64,
) -> Result<(), String> {
    let run_id = run.file_name().unwrap_or_default().to_string_lossy();
    if value.schema_version != super::manifest::RPI_CAPTURE_SCHEMA_VERSION
        || value.record_schema_version != super::RPI_DEPTH_SEGMENT_SCHEMA_VERSION
        || value.capture_run_id != run_id
        || value.settings_revision != revision
        || value.settings_fingerprint != fingerprint
        || !value.complete
    {
        return Err("unsupported RPI completion".to_owned());
    }
    if value.base_capture_run_id != base.as_str() {
        return Err("RPI base capture identity mismatch".to_owned());
    }
    Ok(())
}

pub(crate) fn validate_manifest(
    value: &RpiDepthSegmentManifest,
    completion: &RpiDepthCompletion,
) -> Result<(), String> {
    if value.schema_version != completion.schema_version
        || value.record_schema_version != completion.record_schema_version
        || value.capture_run_id != completion.capture_run_id
        || value.base_capture_run_id != completion.base_capture_run_id
        || value.settings_revision != completion.settings_revision
        || value.settings_fingerprint != completion.settings_fingerprint
        || value.segment_bytes > 8 * 1024 * 1024
        || !value.complete
    {
        return Err("unsupported RPI segment manifest".to_owned());
    }
    Ok(())
}

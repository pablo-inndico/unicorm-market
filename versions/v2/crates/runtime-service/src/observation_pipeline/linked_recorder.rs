use std::{
    path::Path,
    sync::{Arc, RwLock},
};

use v2_market_dataset::{BaseCaptureRunId, DatasetRecorderStatus, ObservationRecorderSet};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum BaseCaptureProbe {
    Contended,
    Unavailable,
    Ready(BaseCaptureRunId),
}

pub(super) fn probe_base_capture(
    settings: &SharedSettingsSnapshot,
    status: Option<&Arc<RwLock<DatasetRecorderStatus>>>,
) -> Result<BaseCaptureProbe, String> {
    let Some(status) = status else {
        return Ok(BaseCaptureProbe::Unavailable);
    };
    let Ok(status) = status.try_read() else {
        return Ok(BaseCaptureProbe::Contended);
    };
    if status.source_revision != settings.revision()
        || status.source_fingerprint != settings.fingerprint()
        || status.capture_run_id.is_empty()
        || status.last_error.is_some()
    {
        return Ok(BaseCaptureProbe::Unavailable);
    }
    BaseCaptureRunId::new(status.capture_run_id.clone()).map(BaseCaptureProbe::Ready)
}

pub(super) fn start_linked_recorder(
    root: &Path,
    settings: &SharedSettingsSnapshot,
    base_capture_run_id: BaseCaptureRunId,
) -> Result<ObservationRecorderSet, String> {
    #[cfg(all(test, unix))]
    if let Some(result) = blocked_spec::start(root, settings, &base_capture_run_id) {
        return result;
    }
    ObservationRecorderSet::start(
        root.to_path_buf(),
        settings.clone(),
        base_capture_run_id,
        settings.candidate().dataset_policy.segment_rows,
        settings.candidate().dataset_policy.retention_segments,
    )
}

#[cfg(all(test, unix))]
pub(crate) mod blocked_spec;

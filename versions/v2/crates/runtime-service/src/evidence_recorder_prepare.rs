//! Revoke before native mutation; preparation failure remains authoritative.
use super::context::Publication;
use crate::evidence_recorder::{ensure_recorder, publish_recorder_error};
use std::path::Path;
use v2_market_dataset::AsyncDatasetRecorder;
use v2_runtime_core::{MarketEvidenceStage, SharedSettingsSnapshot};

pub(super) fn prepare(
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    settings: &SharedSettingsSnapshot,
    dataset_root: &Path,
    status: &Publication,
) -> bool {
    #[cfg(feature = "roadmap-5e")]
    {
        let native = recorder
            .as_ref()
            .and_then(AsyncDatasetRecorder::settings_snapshot);
        status.begin_prepare(settings, native.as_ref());
    }
    if let Err(error) = ensure_recorder(stage, recorder, settings, dataset_root) {
        publish_recorder_error(status, error);
        return false;
    }
    #[cfg(feature = "roadmap-5e")]
    let _ = status.prepared(settings);
    true
}

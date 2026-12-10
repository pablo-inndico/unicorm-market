use std::{path::Path, sync::Arc};

use v2_market_dataset::{AsyncDatasetRecorder, DatasetRecord, DatasetRecorderStatus};
use v2_runtime_core::{
    LatencyDistribution, MarketEvidenceStage, QueueSnapshot, SharedSettingsSnapshot,
};

pub(crate) fn ensure_recorder(
    stage: &mut MarketEvidenceStage,
    recorder: &mut Option<AsyncDatasetRecorder>,
    settings: &SharedSettingsSnapshot,
    dataset_root: &Path,
) -> Result<(), String> {
    if stage.resource_policy() != v2_runtime_core::EvidenceResourcePolicy::LegacyV1
        && settings.candidate().dataset_policy.enabled
    {
        return Err(
            "NONLEGACY_EVIDENCE_REQUIRES_COMPLETE_REPLAY_ENVELOPE; RAW_RECORDING_DISABLED".into(),
        );
    }
    let stage_changed = stage
        .settings_snapshot()
        .is_none_or(|current| !Arc::ptr_eq(current, settings));
    if stage_changed {
        stage.apply_settings_snapshot(Arc::clone(settings));
    }
    let recorder_changed = recorder.as_ref().is_none_or(|current| {
        current
            .settings_snapshot()
            .is_none_or(|snapshot| !Arc::ptr_eq(&snapshot, settings))
    });
    if recorder_changed || (!settings.candidate().dataset_policy.enabled && recorder.is_some()) {
        replace_recorder(recorder, Arc::clone(settings), dataset_root)?;
    }
    Ok(())
}

pub(crate) fn publish_recorder_error(
    status: &crate::evidence_pipeline_worker::Publication,
    error: String,
) {
    #[cfg(feature = "roadmap-5e")]
    status.preparation_failed();
    if let Ok(mut status) = status.write() {
        status.last_error = Some(error);
        status.manifest_complete = false;
    }
}

pub(crate) fn record_lineage_overflow(
    recorder: &AsyncDatasetRecorder,
    settings: &SharedSettingsSnapshot,
    observed_at_us: u64,
    overflow_count: u64,
) -> bool {
    if overflow_count > 0 {
        return recorder.try_record_exact_loss(DatasetRecord::loss_marker(
            "evidence-loss-lineage-overflow",
            overflow_count,
            settings.pair().as_str(),
            observed_at_us,
            settings.revision(),
            settings.fingerprint(),
        ));
    }
    true
}

pub(crate) fn dataset_root_from_environment() -> std::path::PathBuf {
    std::env::var("V2_DATASET_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(Path::parent)
                .expect("runtime-service must live below the V2 workspace")
                .join(".runtime/datasets/market-evidence")
        })
}

pub(crate) fn replace_recorder(
    recorder: &mut Option<AsyncDatasetRecorder>,
    settings: SharedSettingsSnapshot,
    dataset_root: &Path,
) -> Result<(), String> {
    if !settings.candidate().dataset_policy.enabled {
        drop(recorder.take());
    } else if let Some(active) = recorder.as_ref() {
        active.rotate_settings(settings)?;
    } else {
        *recorder = Some(AsyncDatasetRecorder::start(
            settings,
            dataset_root.to_path_buf(),
        )?);
    }
    Ok(())
}

pub(crate) fn empty_recorder_status() -> DatasetRecorderStatus {
    DatasetRecorderStatus {
        queue: QueueSnapshot {
            capacity: 0,
            depth: 0,
            high_water_mark: 0,
            drops: 0,
            coalesced: 0,
            oldest_age_us: 0,
        },
        segments: 0,
        records: 0,
        incomplete_segments: 0,
        recorder_lag_us: 0,
        recorder_latency: LatencyDistribution::default(),
        segment_write_latency: LatencyDistribution::default(),
        manifest_write_latency: LatencyDistribution::default(),
        last_segment_bytes: 0,
        last_error: None,
        source_revision: 0,
        source_fingerprint: 0,
        capture_run_id: String::new(),
        active_segment_id: 0,
        manifest_complete: false,
    }
}
#[cfg(test)]
mod active_resource_tests {
    use super::*;
    #[test]
    fn active_flow_resource_policy_refuses_legacy_raw_recording_before_writes() {
        let mut c = v2_runtime_core::SettingsCandidate::minimal("BTCUSDT");
        c.dataset_policy.enabled = true;
        let s = v2_runtime_core::SettingsPort::new().apply(c).unwrap();
        let mut stage = MarketEvidenceStage::with_resources(
            None,
            v2_runtime_core::EvidenceResourcePolicy::ActiveWindowV1,
        );
        let mut recorder = None;
        let root =
            std::env::temp_dir().join(format!("unicorm-622-never-record-{}", std::process::id()));
        assert!(ensure_recorder(&mut stage, &mut recorder, &s, &root).is_err());
        assert!(recorder.is_none());
        assert!(!root.exists());
    }
}

//! Runtime-private recorder metadata paired with its original observation publication.
use super::super::linked_recorder_supervisor::LinkedRecorderState;
use std::sync::Arc;
use v2_market_dataset::{BaseCaptureRunId, ObservationRecorderLifecycle, ObservationRecorderSet};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::observation_pipeline) enum DatasetRecorderState {
    SourceDisabled,
    RecordingDisabled,
    BaseCaptureUnavailable,
    RecorderStartFailed,
    RecorderUnavailable,
    RecorderSaturated,
    Ready,
}
impl DatasetRecorderState {
    pub(in crate::observation_pipeline) fn code(self) -> u8 {
        match self {
            Self::SourceDisabled => 0,
            Self::RecordingDisabled => 1,
            Self::BaseCaptureUnavailable => 2,
            Self::RecorderStartFailed => 3,
            Self::RecorderUnavailable => 4,
            Self::RecorderSaturated => 5,
            Self::Ready => 6,
        }
    }
}
#[derive(Clone, Debug)]
pub(in crate::observation_pipeline) struct HistoricalDatasetMetadata {
    pub(in crate::observation_pipeline) settings: SharedSettingsSnapshot,
    pub(in crate::observation_pipeline) capture: Option<BaseCaptureRunId>,
    pub(in crate::observation_pipeline) state: DatasetRecorderState,
    pub(in crate::observation_pipeline) persisted: u64,
    pub(in crate::observation_pipeline) dropped: u64,
    pub(in crate::observation_pipeline) lifecycle: Option<ObservationRecorderLifecycle>,
    pub(in crate::observation_pipeline) available: bool,
}
impl HistoricalDatasetMetadata {
    pub(in crate::observation_pipeline) fn observe(
        settings: &SharedSettingsSnapshot,
        recorder: Option<&ObservationRecorderSet>,
        state: LinkedRecorderState,
    ) -> Self {
        let mut result = Self {
            settings: Arc::clone(settings),
            capture: None,
            state: DatasetRecorderState::RecorderUnavailable,
            persisted: 0,
            dropped: 0,
            lifecycle: None,
            available: false,
        };
        let candidate = settings.candidate();
        result.state = if !candidate
            .observation_policy
            .historical_open_interest_sampler
        {
            DatasetRecorderState::SourceDisabled
        } else if !candidate.observation_policy.companion_recording_enabled {
            DatasetRecorderState::RecordingDisabled
        } else if !candidate.dataset_policy.enabled {
            DatasetRecorderState::BaseCaptureUnavailable
        } else {
            match state {
                LinkedRecorderState::RecordingDisabled => DatasetRecorderState::RecordingDisabled,
                LinkedRecorderState::BaseCaptureUnavailable => {
                    DatasetRecorderState::BaseCaptureUnavailable
                }
                LinkedRecorderState::RecorderStartFailed => {
                    DatasetRecorderState::RecorderStartFailed
                }
                LinkedRecorderState::RecorderUnavailable => {
                    DatasetRecorderState::RecorderUnavailable
                }
                LinkedRecorderState::RecorderSaturated => DatasetRecorderState::RecorderSaturated,
                LinkedRecorderState::Ready => DatasetRecorderState::Ready,
            }
        };
        if result.state.code() <= 2 {
            return result;
        }
        let Some(recorder) =
            recorder.filter(|recorder| Arc::ptr_eq(recorder.settings_snapshot(), settings))
        else {
            if result.state == DatasetRecorderState::Ready {
                result.state = DatasetRecorderState::RecorderUnavailable;
            }
            return result;
        };
        let status =
            recorder.status(v2_market_observation::ObservationFamily::HistoricalOpenInterest);
        result.capture = Some(recorder.base_capture_run_id().clone());
        result.persisted = status.market_records;
        result.dropped = status.drops;
        result.lifecycle = Some(status.lifecycle);
        result.available = status.available;
        if result.state == DatasetRecorderState::Ready && !status.available {
            result.state = DatasetRecorderState::RecorderUnavailable;
        }
        result
    }

    pub(in crate::observation_pipeline) fn lifecycle_code(&self) -> u8 {
        match self.lifecycle {
            None | Some(ObservationRecorderLifecycle::NeverStarted) => 0,
            Some(ObservationRecorderLifecycle::Starting) => 1,
            Some(ObservationRecorderLifecycle::Running) => 2,
            Some(ObservationRecorderLifecycle::Terminal) => 3,
        }
    }
}
#[cfg(test)]
mod spec;

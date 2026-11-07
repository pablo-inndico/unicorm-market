use v2_market_dataset::{ObservationRecorderLifecycle, ObservationRecorderSet};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::super::linked_recorder_supervisor::LinkedRecorderState;

pub(super) fn bound_recorder_state(
    recorder: Option<&ObservationRecorderSet>,
    settings: &SharedSettingsSnapshot,
) -> LinkedRecorderState {
    let Some(recorder) = recorder else {
        return if settings
            .candidate()
            .observation_policy
            .companion_recording_enabled
        {
            LinkedRecorderState::BaseCaptureUnavailable
        } else {
            LinkedRecorderState::RecordingDisabled
        };
    };
    let status = recorder.status(ObservationFamily::HistoricalOpenInterest);
    match status.lifecycle {
        ObservationRecorderLifecycle::NeverStarted | ObservationRecorderLifecycle::Starting => {
            LinkedRecorderState::RecorderStartFailed
        }
        ObservationRecorderLifecycle::Terminal => LinkedRecorderState::RecorderUnavailable,
        ObservationRecorderLifecycle::Running
            if status.drops > 0 || status.lineage_overflow > 0 =>
        {
            LinkedRecorderState::RecorderSaturated
        }
        ObservationRecorderLifecycle::Running => LinkedRecorderState::Ready,
    }
}

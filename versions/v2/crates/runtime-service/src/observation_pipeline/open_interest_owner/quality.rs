use v2_market_dataset::ObservationRecorderSet;
use v2_market_observation::{
    CurrentOpenInterestQuality, HistoricalOpenInterestDatasetStatus, HistoricalRecorderState,
    LimitationCode, LimitationSet, ObservationAvailability, ObservationFamily, OpenInterestReducer,
    OpenInterestSourceQuality,
};
use v2_runtime_core::SharedSettingsSnapshot;

use super::super::linked_recorder_supervisor::LinkedRecorderState;
use super::super::open_interest_source::supervisor::HistorySupervisorStatus;

pub(super) fn apply_persisted(
    reducer: &mut OpenInterestReducer,
    history: &mut HistoricalOpenInterestDatasetStatus,
    quality: OpenInterestSourceQuality,
) {
    match quality.family {
        ObservationFamily::CurrentOpenInterest => {
            reducer.set_current_quality(CurrentOpenInterestQuality {
                samples: quality.samples,
                drops: quality.dropped_outputs,
                rate_limits: quality.rate_limits,
                failures: quality.failures,
                last_sample_us: if quality.samples > 0 {
                    quality.identity.receive_time_us
                } else {
                    0
                },
                observed_cadence_us: quality.observed_cadence_us,
                backoff_us: quality.backoff_us,
                queue_capacity: quality.queue_capacity,
                queue_depth: quality.queue_depth,
                queue_high_water: quality.queue_high_water,
                availability: quality.availability,
                limitations: quality.limitations,
            });
        }
        ObservationFamily::HistoricalOpenInterest => {
            apply_history_source_quality(history, quality);
        }
        _ => {}
    }
}

pub(super) fn apply_current(
    reducer: &mut OpenInterestReducer,
    status: Option<&v2_market_data_binance::OpenInterestStatus>,
) {
    let Some(status) = status else { return };
    let mut limitations = LimitationSet::default();
    if status.drops > 0 {
        limitations.insert(LimitationCode::AdmissionLoss);
    }
    if status.rate_limits > 0 {
        limitations.insert(LimitationCode::RateLimited);
    }
    if status.failures > 0 || status.unavailable_reason.is_some() {
        limitations.insert(LimitationCode::SourceUnavailable);
    }
    let availability = if status.unavailable_reason.is_some() {
        ObservationAvailability::Unavailable
    } else if status.samples == 0 {
        ObservationAvailability::Warming
    } else if !limitations.is_empty() {
        ObservationAvailability::Partial
    } else {
        ObservationAvailability::Authoritative
    };
    reducer.set_current_quality(CurrentOpenInterestQuality {
        samples: status.samples,
        drops: status.drops,
        rate_limits: status.rate_limits,
        failures: status.failures,
        last_sample_us: status.last_sample_us,
        observed_cadence_us: status.last_observed_cadence_us,
        backoff_us: status.backoff_us,
        queue_capacity: status.channel_capacity,
        queue_depth: status.channel_depth,
        queue_high_water: status.channel_high_water,
        availability,
        limitations,
    });
}

pub(super) fn apply_history_source(
    history: &mut HistoricalOpenInterestDatasetStatus,
    expected_settings: &SharedSettingsSnapshot,
    status: Option<HistorySupervisorStatus>,
) {
    let status = status.filter(|status| {
        status
            .settings
            .as_ref()
            .is_some_and(|settings| std::sync::Arc::ptr_eq(settings, expected_settings))
    });
    if let Some(status) = status.as_ref() {
        history.enabled = status.enabled;
    }
    if !history.enabled {
        *history = HistoricalOpenInterestDatasetStatus::disabled();
        return;
    }
    let Some(status) = status else { return };
    let sequence = status
        .worker
        .as_ref()
        .map_or(1, |worker| worker.worker.request_sequence.max(1));
    if let Some(observation) = super::super::open_interest_source::map_history_quality(
        &status,
        expected_settings,
        sequence,
        crate::now_us(),
    ) && let v2_market_observation::ObservationPayload::OpenInterestSourceQuality(quality) =
        observation.payload
    {
        apply_history_source_quality(history, quality);
    }
}

fn apply_history_source_quality(
    history: &mut HistoricalOpenInterestDatasetStatus,
    quality: OpenInterestSourceQuality,
) {
    let _ = history.apply_source_quality(quality);
}

pub(super) fn apply_history_recorder(
    history: &mut HistoricalOpenInterestDatasetStatus,
    recorder: Option<&ObservationRecorderSet>,
    recorder_state: LinkedRecorderState,
) {
    if !history.enabled {
        return;
    }
    let Some(recorder) = recorder else {
        history.recorder_state = match recorder_state {
            LinkedRecorderState::RecordingDisabled => HistoricalRecorderState::RecordingDisabled,
            LinkedRecorderState::BaseCaptureUnavailable => {
                HistoricalRecorderState::BaseCaptureUnavailable
            }
            LinkedRecorderState::RecorderStartFailed => {
                HistoricalRecorderState::RecorderStartFailed
            }
            LinkedRecorderState::RecorderUnavailable => {
                HistoricalRecorderState::RecorderUnavailable
            }
            LinkedRecorderState::RecorderSaturated => HistoricalRecorderState::RecorderSaturated,
            LinkedRecorderState::Ready => HistoricalRecorderState::Ready,
        };
        *history = history.transitioned();
        return;
    };
    let status = recorder.status(ObservationFamily::HistoricalOpenInterest);
    history.persisted_rows = status.market_records;
    history.lost_rows = history.lost_rows.max(status.drops);
    history.recorder_state = if !status.available {
        HistoricalRecorderState::RecorderUnavailable
    } else {
        match recorder_state {
            LinkedRecorderState::RecordingDisabled => HistoricalRecorderState::RecordingDisabled,
            LinkedRecorderState::BaseCaptureUnavailable => {
                HistoricalRecorderState::BaseCaptureUnavailable
            }
            LinkedRecorderState::RecorderStartFailed => {
                HistoricalRecorderState::RecorderStartFailed
            }
            LinkedRecorderState::RecorderUnavailable => {
                HistoricalRecorderState::RecorderUnavailable
            }
            LinkedRecorderState::RecorderSaturated => HistoricalRecorderState::RecorderSaturated,
            LinkedRecorderState::Ready => HistoricalRecorderState::Ready,
        }
    };
    *history = history.transitioned();
}

#[cfg(test)]
mod tests {
    use v2_market_observation::{
        HistoricalOpenInterestDatasetStatus, LimitationCode, LimitationSet, ObservationAvailability,
    };
    use v2_runtime_core::{SettingsCandidate, SettingsPort};

    use super::{HistorySupervisorStatus, apply_history_source};

    #[test]
    fn disabled_history_status_cannot_reenable_the_operator_snapshot() {
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .expect("settings");
        let mut history = HistoricalOpenInterestDatasetStatus::disabled();
        history.enabled = true;
        history.availability = ObservationAvailability::Warming;
        history.limitations = LimitationSet::from_codes([LimitationCode::DatasetOnly]);

        apply_history_source(
            &mut history,
            &settings,
            Some(HistorySupervisorStatus {
                enabled: false,
                generation: 7,
                start_failed: false,
                settings: Some(settings.clone()),
                worker: None,
                requests: 0,
                rate_limits: 0,
                dropped_rows: 0,
                retirement: Default::default(),
            }),
        );

        assert!(!history.enabled);
        assert_eq!(history.availability, ObservationAvailability::Unavailable);
        assert!(history.limitations.is_empty());
    }

    #[test]
    fn prior_settings_status_cannot_override_the_new_disabled_snapshot() {
        let old_port = SettingsPort::new();
        let mut old_candidate = SettingsCandidate::minimal("BTCUSDT");
        old_candidate
            .observation_policy
            .historical_open_interest_sampler = true;
        let old_settings = old_port.apply(old_candidate).expect("old settings");
        let new_settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .expect("new settings");
        let mut history = HistoricalOpenInterestDatasetStatus::disabled();

        apply_history_source(
            &mut history,
            &new_settings,
            Some(HistorySupervisorStatus {
                enabled: true,
                generation: 7,
                start_failed: false,
                settings: Some(old_settings),
                worker: None,
                requests: 0,
                rate_limits: 0,
                dropped_rows: 0,
                retirement: Default::default(),
            }),
        );

        assert!(!history.enabled);
        assert_eq!(history.availability, ObservationAvailability::Unavailable);
    }
}

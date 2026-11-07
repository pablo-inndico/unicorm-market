use crate::{LimitationCode, LimitationSet, ObservationAvailability, ObservationFamily};

use super::{
    HistoricalOpenInterestDatasetStatus, HistoricalRecorderState, OpenInterestSourceQuality,
};

impl HistoricalOpenInterestDatasetStatus {
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            source_generation: 0,
            received_rows: 0,
            persisted_rows: 0,
            lost_rows: 0,
            late_rows: 0,
            requests: 0,
            rate_limits: 0,
            source_dropped_rows: 0,
            source_queue_depth: 0,
            source_queue_high_water: 0,
            backoff_us: 0,
            last_receive_time_us: 0,
            age_us: 0,
            observed_cadence_us: None,
            duplicate_rows: 0,
            changed_tuple_rows: 0,
            temporal_regression_rows: 0,
            settings_mismatch_rows: 0,
            recorder_state: HistoricalRecorderState::RecordingDisabled,
            source_availability: ObservationAvailability::Unavailable,
            source_limitations: LimitationSet::from_bits(0),
            availability: ObservationAvailability::Unavailable,
            limitations: LimitationSet::from_bits(0),
        }
    }

    /// Rebuilds final dataset readiness from independent source and recorder
    /// truth. Live projection and replay call this same pure transition.
    #[must_use]
    pub fn transitioned(mut self) -> Self {
        if !self.enabled {
            return Self::disabled();
        }
        let mut limitations = self.source_limitations;
        let recorder_limitation = match self.recorder_state {
            HistoricalRecorderState::RecordingDisabled => Some(LimitationCode::RecordingDisabled),
            HistoricalRecorderState::BaseCaptureUnavailable => {
                Some(LimitationCode::BaseCaptureUnavailable)
            }
            HistoricalRecorderState::RecorderStartFailed => Some(LimitationCode::SourceStartFailed),
            HistoricalRecorderState::RecorderUnavailable => Some(LimitationCode::SourceUnavailable),
            HistoricalRecorderState::RecorderSaturated => Some(LimitationCode::RecorderSaturated),
            HistoricalRecorderState::Ready => None,
        };
        if let Some(limitation) = recorder_limitation {
            limitations.insert(limitation);
            self.availability = ObservationAvailability::Unavailable;
        } else if self.source_availability == ObservationAvailability::Unavailable {
            self.availability = ObservationAvailability::Unavailable;
        } else if self.persisted_rows == 0 {
            self.availability = ObservationAvailability::Warming;
        } else if self.source_availability == ObservationAvailability::Partial || self.lost_rows > 0
        {
            if self.lost_rows > 0 {
                limitations.insert(LimitationCode::AdmissionLoss);
            }
            self.availability = ObservationAvailability::Partial;
        } else {
            self.availability = ObservationAvailability::Authoritative;
        }
        if self.availability != ObservationAvailability::Unavailable
            && self.last_receive_time_us != 0
            && self.age_us >= 600_000_000
        {
            limitations.insert(LimitationCode::StaleInput);
            self.availability = ObservationAvailability::Stale;
        }
        self.limitations = limitations;
        self
    }

    /// Applies cumulative source counters and instantaneous worker state using
    /// the same contract in live projection and replay.
    pub fn apply_source_quality(&mut self, quality: OpenInterestSourceQuality) -> bool {
        if quality.family != ObservationFamily::HistoricalOpenInterest
            || !quality.is_semantically_valid()
        {
            return false;
        }
        self.enabled = true;
        self.source_generation = quality.identity.source.source_generation;
        self.requests = self.requests.max(quality.requests);
        self.rate_limits = self.rate_limits.max(quality.rate_limits);
        self.source_dropped_rows = self.source_dropped_rows.max(quality.dropped_outputs);
        self.source_queue_depth = quality.queue_depth;
        self.source_queue_high_water = self.source_queue_high_water.max(quality.queue_high_water);
        self.backoff_us = quality.backoff_us;
        self.source_availability = quality.availability;
        self.source_limitations = quality.limitations;
        if self.late_rows > 0 {
            self.source_limitations.insert(LimitationCode::LateArrival);
        }
        self.lost_rows = self.lost_rows.max(quality.dropped_outputs);
        true
    }
}

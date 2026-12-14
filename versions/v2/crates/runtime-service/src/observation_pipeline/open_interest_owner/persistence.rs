use v2_market_dataset::{
    HistoricalOpenInterestDispositionKind, ObservationAdmission, ObservationLossCause,
    ObservationLossLineage, ObservationRecorderSet, OpenInterestRecordContext,
};
use v2_market_observation::{MetricSnapshot, OpenInterestApplyOutcome};

use super::{
    HistoricalClassification, LinkedRecorderState, ObservationWorkItem, OpenInterestOwner,
    disposition,
};

impl OpenInterestOwner {
    pub(super) fn observe_history(
        &mut self,
        item: &ObservationWorkItem,
        late_by_us: u64,
        recorder: Option<&ObservationRecorderSet>,
        recorder_state: LinkedRecorderState,
    ) {
        self.history.received_rows = self.history.received_rows.saturating_add(1);
        self.history.source_generation = item.observation.header.sample.source.source_generation;
        let receive_time_us = item.observation.header.sample.receive_time_us;
        if self.history.last_receive_time_us != 0
            && receive_time_us != self.history.last_receive_time_us
        {
            self.history.observed_cadence_us =
                Some(receive_time_us.abs_diff(self.history.last_receive_time_us));
        }
        self.history.last_receive_time_us = receive_time_us;
        self.history.late_rows = self
            .history
            .late_rows
            .saturating_add(u64::from(late_by_us > 0));
        let classification = self.history_ledger.classify(
            item.observation,
            self.settings.revision(),
            self.settings.fingerprint(),
            recorder.map(ObservationRecorderSet::base_capture_run_id),
        );
        let tuple = match classification {
            HistoricalClassification::Candidate(tuple) => tuple,
            HistoricalClassification::ExactDuplicate => {
                self.history.duplicate_rows = self.history.duplicate_rows.saturating_add(1);
                self.persist_disposition(
                    item,
                    HistoricalOpenInterestDispositionKind::ExactDuplicate,
                    None,
                );
                return;
            }
            HistoricalClassification::ChangedTuple => {
                self.history.changed_tuple_rows = self.history.changed_tuple_rows.saturating_add(1);
                self.history.lost_rows = self.history.lost_rows.saturating_add(1);
                self.persist_disposition(
                    item,
                    HistoricalOpenInterestDispositionKind::ChangedTuple,
                    Some(ObservationLossCause::ChangedTuple),
                );
                return;
            }
            HistoricalClassification::TemporalRegression => {
                self.history.temporal_regression_rows =
                    self.history.temporal_regression_rows.saturating_add(1);
                self.history.lost_rows = self.history.lost_rows.saturating_add(1);
                self.persist_disposition(
                    item,
                    HistoricalOpenInterestDispositionKind::TemporalRegression,
                    Some(ObservationLossCause::TemporalRegression),
                );
                return;
            }
            HistoricalClassification::SettingsMismatch => {
                self.history.settings_mismatch_rows =
                    self.history.settings_mismatch_rows.saturating_add(1);
                self.history.lost_rows = self.history.lost_rows.saturating_add(1);
                self.persist_disposition(
                    item,
                    HistoricalOpenInterestDispositionKind::SettingsMismatch,
                    Some(ObservationLossCause::SettingsMismatch),
                );
                return;
            }
        };
        let outcome = recorder.map_or(ObservationAdmission::Unavailable, |recorder| {
            recorder.try_record_open_interest_with_input_context(
                item.observation,
                Box::new([]),
                self.record_context(OpenInterestApplyOutcome::Ignored),
                item.settings.clone(),
                Some(recorded_input(item)),
            )
        });
        if outcome == ObservationAdmission::Accepted {
            self.history_ledger.commit(tuple);
        } else {
            self.history.lost_rows = self.history.lost_rows.saturating_add(1);
            if outcome == ObservationAdmission::Unavailable {
                let cause = if recorder_state == LinkedRecorderState::RecorderStartFailed {
                    ObservationLossCause::RecorderStartFailed
                } else {
                    ObservationLossCause::RecorderUnavailable
                };
                self.audit.try_publish_lineage_bound(
                    ObservationLossLineage::from_observation(item.observation, cause),
                    item.capture_binding.clone(),
                );
            }
        }
    }

    fn persist_disposition(
        &self,
        item: &ObservationWorkItem,
        kind: HistoricalOpenInterestDispositionKind,
        loss: Option<ObservationLossCause>,
    ) {
        let lineage =
            loss.map(|cause| ObservationLossLineage::from_observation(item.observation, cause));
        if let Some(value) = disposition(item.observation, kind) {
            self.audit
                .try_publish_disposition_bound(value, lineage, item.capture_binding.clone());
        } else if let Some(lineage) = lineage {
            self.audit
                .try_publish_lineage_bound(lineage, item.capture_binding.clone());
        }
    }

    pub(super) fn record_context(
        &self,
        outcome: OpenInterestApplyOutcome,
    ) -> OpenInterestRecordContext {
        OpenInterestRecordContext {
            outcome,
            freshness_us: self.policy.freshness_us,
            max_join_skew_us: self.policy.max_join_skew_us,
            metric_window_us: self.policy.metric_window_us,
            relative_inputs: None,
            marked_inputs: None,
        }
    }
}

pub(super) fn record_current(
    item: &ObservationWorkItem,
    recorder: Option<&ObservationRecorderSet>,
    metrics: Box<[MetricSnapshot]>,
    context: OpenInterestRecordContext,
) {
    if let Some(recorder) = recorder {
        let _ = recorder.try_record_open_interest_with_input_context(
            item.observation,
            metrics,
            context,
            item.settings.clone(),
            Some(recorded_input(item)),
        );
    }
}

fn recorded_input(item: &ObservationWorkItem) -> v2_market_dataset::RecordedInputContext {
    v2_market_dataset::RecordedInputContext {
        recorded_at_us: crate::now_us(),
        point: item.point.recorded_provenance(item),
        rpi: None,
        quality_application: None,
    }
}

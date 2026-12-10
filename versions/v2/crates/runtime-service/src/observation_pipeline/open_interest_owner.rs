use std::sync::{Arc, RwLock};

use v2_market_dataset::{ObservationRecorderSet, OpenInterestRecordContext};
use v2_market_observation::{
    HistoricalOpenInterestDatasetStatus, LimitationCode, LimitationSet, MetricSnapshot,
    ObservationAvailability, ObservationPayload, OpenInterestApplyOutcome,
    OpenInterestObservationSnapshot, OpenInterestPolicy, OpenInterestReducer,
};
use v2_runtime_core::SharedSettingsSnapshot;

use super::linked_recorder_supervisor::LinkedRecorderState;
use super::mapper::ObservationWorkItem;
use super::open_interest_audit::OpenInterestAuditIngress;
use super::open_interest_source::supervisor::OpenInterestHistorySupervisor;

mod audit;
pub(super) mod continuation;
mod history;
#[cfg(test)]
mod history_spec;
mod mark_input;
#[cfg(test)]
mod mark_input_spec;
mod persistence;
mod point_witness;
mod quality;
pub(super) use point_witness::OpenInterestPointWitness;
#[cfg(test)]
pub(crate) mod validation_spec;

use history::{HistoricalClassification, HistoricalTupleLedger, disposition};
use persistence::record_current;

pub(super) struct OpenInterestWorkResult {
    pub(super) continue_pipeline: bool,
    pub(super) metrics: Box<[MetricSnapshot]>,
    pub(super) context: Option<OpenInterestRecordContext>,
    pub(super) quality_application: Option<v2_market_dataset::RecordedQualityApplication>,
}

pub(super) struct OpenInterestOwner {
    point_witness: OpenInterestPointWitness,
    reducer: OpenInterestReducer,
    mark_floor: Option<v2_market_observation::ProviderSampleIdentity>,
    policy: OpenInterestPolicy,
    history: HistoricalOpenInterestDatasetStatus,
    enabled: bool,
    settings: SharedSettingsSnapshot,
    assessed_at_us: u64,
    current_status: Arc<
        RwLock<
            Option<
                crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus,
            >,
        >,
    >,
    history_supervisor: Arc<OpenInterestHistorySupervisor>,
    history_ledger: HistoricalTupleLedger,
    audit_accounted: u64,
    audit: OpenInterestAuditIngress,
}

impl OpenInterestOwner {
    pub(super) fn new(
        settings: &SharedSettingsSnapshot,
        current_status: Arc<RwLock<Option<crate::observation_pipeline::open_interest_source::current_status::CurrentOiStatus>>>,
        history_supervisor: Arc<OpenInterestHistorySupervisor>,
        audit: OpenInterestAuditIngress,
    ) -> Self {
        let candidate = settings.candidate();
        let policy = OpenInterestPolicy {
            freshness_us: candidate.open_interest_freshness_us,
            max_join_skew_us: candidate.max_cross_source_skew_us,
            metric_window_us: candidate.open_interest_poll_us,
        };
        let mut history = HistoricalOpenInterestDatasetStatus::disabled();
        history.enabled = candidate
            .observation_policy
            .historical_open_interest_sampler;
        if history.enabled {
            history.availability = ObservationAvailability::Warming;
            history.limitations = LimitationSet::from_codes([LimitationCode::DatasetOnly]);
        }
        Self {
            point_witness: OpenInterestPointWitness::new(settings),
            reducer: OpenInterestReducer::new(policy)
                .expect("validated Settings must create open-interest reducer"),
            mark_floor: None,
            policy,
            history,
            enabled: candidate.observation_policy.current_open_interest_bridge
                || candidate
                    .observation_policy
                    .historical_open_interest_sampler,
            settings: settings.clone(),
            assessed_at_us: 0,
            current_status,
            history_supervisor,
            history_ledger: HistoricalTupleLedger::default(),
            audit_accounted: 0,
            audit,
        }
    }

    pub(super) fn refresh(&mut self, assessed_at_us: u64) {
        self.assessed_at_us = self.assessed_at_us.max(assessed_at_us);
        self.reducer.refresh(assessed_at_us);
    }

    pub(super) fn snapshot(
        &mut self,
        recorder: Option<&ObservationRecorderSet>,
        recorder_state: LinkedRecorderState,
    ) -> Option<OpenInterestObservationSnapshot> {
        if !self.enabled {
            return None;
        }
        self.history.age_us = if self.history.last_receive_time_us == 0 {
            0
        } else {
            self.assessed_at_us
                .saturating_sub(self.history.last_receive_time_us)
        };
        let current_status = self
            .current_status
            .try_read()
            .ok()
            .and_then(|status| status.clone());
        if let Some(record) = current_status
            .as_ref()
            .filter(|r| self.point_witness.allows_status(r))
        {
            quality::apply_current(&mut self.reducer, Some(&record.status));
            self.point_witness.status_applied(record);
        }
        quality::apply_history_source(
            &mut self.history,
            &self.settings,
            self.history_supervisor.status(),
        );
        quality::apply_history_recorder(&mut self.history, recorder, recorder_state);
        self.reducer.set_history_status(self.history);
        Some(self.reducer.snapshot())
    }

    pub(super) fn apply(
        &mut self,
        item: &ObservationWorkItem,
        assessed_at_us: u64,
        recorder: Option<&ObservationRecorderSet>,
        recorder_state: LinkedRecorderState,
    ) -> OpenInterestWorkResult {
        self.assessed_at_us = self.assessed_at_us.max(assessed_at_us);
        match item.observation.payload {
            ObservationPayload::HistoricalOpenInterest { late_by_us, .. } => {
                self.observe_history(item, late_by_us, recorder, recorder_state);
                OpenInterestWorkResult {
                    continue_pipeline: false,
                    metrics: Box::new([]),
                    context: None,
                    quality_application: None,
                }
            }
            ObservationPayload::CurrentOpenInterest { .. } => {
                let outcome = self.reducer.apply(item.observation, assessed_at_us);
                let accepted = matches!(
                    outcome,
                    OpenInterestApplyOutcome::Applied | OpenInterestApplyOutcome::ResetGeneration
                );
                let snapshot = self.reducer.snapshot();
                if accepted {
                    self.point_witness.oi_committed(item, &snapshot);
                }
                let metrics: Box<[MetricSnapshot]> = if accepted {
                    [snapshot.relative_change, snapshot.marked_quote_amount].into()
                } else {
                    Box::new([])
                };
                let context = OpenInterestRecordContext {
                    outcome,
                    freshness_us: self.policy.freshness_us,
                    max_join_skew_us: self.policy.max_join_skew_us,
                    metric_window_us: self.policy.metric_window_us,
                    relative_inputs: accepted.then_some(snapshot.relative_inputs).flatten(),
                    marked_inputs: accepted.then_some(snapshot.marked_inputs).flatten(),
                };
                if !accepted {
                    record_current(item, recorder, Box::new([]), context);
                }
                OpenInterestWorkResult {
                    continue_pipeline: accepted,
                    metrics,
                    context: accepted.then_some(context),
                    quality_application: None,
                }
            }
            ObservationPayload::ReferencePrice { .. } => {
                self.apply_mark_input(item, assessed_at_us);
                OpenInterestWorkResult {
                    continue_pipeline: true,
                    metrics: Box::new([]),
                    context: None,
                    quality_application: None,
                }
            }
            ObservationPayload::OpenInterestSourceQuality(value) => {
                let applied = value.family
                    != v2_market_observation::ObservationFamily::CurrentOpenInterest
                    || self.point_witness.accepts_quality(item);
                if applied {
                    quality::apply_persisted(&mut self.reducer, &mut self.history, value);
                }
                OpenInterestWorkResult {
                    continue_pipeline: true,
                    metrics: Box::new([]),
                    context: Some(self.record_context(OpenInterestApplyOutcome::Ignored)),
                    quality_application: Some(if applied {
                        v2_market_dataset::RecordedQualityApplication::Applied
                    } else {
                        v2_market_dataset::RecordedQualityApplication::Refused
                    }),
                }
            }
            _ => OpenInterestWorkResult {
                continue_pipeline: true,
                metrics: Box::new([]),
                context: None,
                quality_application: None,
            },
        }
    }
}

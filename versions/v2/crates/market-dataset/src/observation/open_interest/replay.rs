use crate::observation::replay_origin::{LocalReplayOrigin as Origin, locate};
use v2_market_observation::{
    CurrentOpenInterestQuality, HistoricalOpenInterestDatasetStatus, HistoricalRecorderState,
    LimitationCode, ObservationAvailability, ObservationFamily, ObservationPayload,
    OpenInterestObservationSnapshot, OpenInterestPolicy, OpenInterestReducer,
};

use crate::observation::{
    HistoricalOpenInterestDisposition, HistoricalOpenInterestDispositionKind,
    ObservationLossLineage, ObservationRecord,
};

mod assessment;
pub(crate) mod causal;
use assessment::{ReplayAssessment, application_time, replay_error, validate_policy_context};
#[derive(Default)]
pub(crate) struct HistoricalReplayAudit {
    pub(crate) dispositions: Vec<HistoricalOpenInterestDisposition>,
    pub(crate) duplicate_overflow: u64,
    pub(crate) changed_tuple_overflow: u64,
    pub(crate) temporal_regression_overflow: u64,
    pub(crate) settings_mismatch_overflow: u64,
    pub(crate) losses: Vec<ObservationLossLineage>,
    pub(crate) lineage_overflow: u64,
}

/// First exact input where persisted OI state diverges from pure replay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenInterestReplayError {
    pub first_divergent_input: String,
    pub reason: String,
}

pub fn replay_open_interest_records(
    records: &[ObservationRecord],
) -> Result<Option<OpenInterestObservationSnapshot>, OpenInterestReplayError> {
    replay_open_interest_records_with_audit(records, HistoricalReplayAudit::default(), 0)
}

/// Replays open-interest evidence at an explicit deterministic assessment time.
pub fn replay_open_interest_records_at(
    records: &[ObservationRecord],
    assessed_at_us: u64,
) -> Result<Option<OpenInterestObservationSnapshot>, OpenInterestReplayError> {
    replay_open_interest_records_with_audit_at(
        records,
        HistoricalReplayAudit::default(),
        assessed_at_us,
    )
}

pub(crate) fn replay_open_interest_records_with_audit_at(
    records: &[ObservationRecord],
    audit: HistoricalReplayAudit,
    assessed_at_us: u64,
) -> Result<Option<OpenInterestObservationSnapshot>, OpenInterestReplayError> {
    replay_open_interest_located(records, audit, assessed_at_us, true).map_err(|e| e.error)
}

pub(crate) fn replay_open_interest_records_with_audit(
    records: &[ObservationRecord],
    audit: HistoricalReplayAudit,
    capture_end_us: u64,
) -> Result<Option<OpenInterestObservationSnapshot>, OpenInterestReplayError> {
    replay_open_interest_located(records, audit, capture_end_us, false).map_err(|e| e.error)
}

fn replay_inner(
    records: &[ObservationRecord],
    audit: HistoricalReplayAudit,
    scope: ReplayAssessment,
    origin: &mut Option<Origin>,
    indices: Option<&[usize]>,
) -> Result<Option<OpenInterestObservationSnapshot>, OpenInterestReplayError> {
    let assessed_at_us = scope.resolve(records, &audit, origin)?;
    let Some(context) = records
        .iter()
        .find_map(|record| record.open_interest.as_deref().copied())
    else {
        return Ok(None);
    };
    let policy = OpenInterestPolicy {
        freshness_us: context.freshness_us,
        max_join_skew_us: context.max_join_skew_us,
        metric_window_us: context.metric_window_us,
    };
    let mut reducer =
        OpenInterestReducer::new(policy).map_err(|error| OpenInterestReplayError {
            first_divergent_input: "open-interest/policy".to_owned(),
            reason: format!("invalid reducer policy: {error:?}"),
        })?;
    let mut history = HistoricalOpenInterestDatasetStatus::disabled();
    let ordered = assessment::ordered_records(records, indices);
    for (physical_index, record) in ordered {
        *origin = Some(Origin::Record(physical_index));
        match record.observation.payload {
            ObservationPayload::HistoricalOpenInterest { late_by_us, .. } => {
                validate_policy_context(record, policy)?;
                history.enabled = true;
                if history.source_limitations.is_empty() {
                    history.source_availability = ObservationAvailability::Authoritative;
                    history
                        .source_limitations
                        .insert(LimitationCode::DatasetOnly);
                }
                history.received_rows = history.received_rows.saturating_add(1);
                history.persisted_rows = history.persisted_rows.saturating_add(1);
                let receive_time_us = record.observation.header.sample.receive_time_us;
                if history.last_receive_time_us != 0
                    && receive_time_us != history.last_receive_time_us
                {
                    history.observed_cadence_us =
                        Some(receive_time_us.abs_diff(history.last_receive_time_us));
                }
                history.last_receive_time_us = receive_time_us;
                history.late_rows = history.late_rows.saturating_add(u64::from(late_by_us > 0));
                reducer.set_history_status(history);
            }
            ObservationPayload::OpenInterestSourceQuality(quality) => match quality.family {
                ObservationFamily::CurrentOpenInterest => {
                    validate_policy_context(record, policy)?;
                    if record
                        .input_context
                        .as_ref()
                        .and_then(|c| c.quality_application)
                        == Some(crate::observation::RecordedQualityApplication::Refused)
                    {
                        continue;
                    }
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
                    validate_policy_context(record, policy)?;
                    if !history.apply_source_quality(quality) {
                        return Err(replay_error(
                            record.observation.header.sample,
                            "invalid historical source quality",
                        ));
                    }
                    reducer.set_history_status(history);
                }
                _ => {}
            },
            ObservationPayload::ReferencePrice { .. } => {
                let assessed_at = record.observation.header.sample.receive_time_us;
                let _ = reducer.apply(record.observation, assessed_at);
            }
            ObservationPayload::CurrentOpenInterest { .. } => {
                let identity = record.observation.header.sample;
                let Some(context) = record.open_interest.as_deref().copied() else {
                    if !record.metrics.is_empty() {
                        return Err(replay_error(identity, "legacy OI input carries metrics"));
                    }
                    let _ = reducer.apply(record.observation, identity.receive_time_us);
                    continue;
                };
                if context.freshness_us != policy.freshness_us
                    || context.max_join_skew_us != policy.max_join_skew_us
                    || context.metric_window_us != policy.metric_window_us
                {
                    return Err(replay_error(
                        identity,
                        "open-interest policy changed within replay",
                    ));
                }
                let at = application_time(record, context, policy)?;
                let outcome = reducer.apply(record.observation, at);
                if outcome != context.outcome {
                    return Err(replay_error(identity, "reducer outcome diverged"));
                }
                if matches!(
                    outcome,
                    v2_market_observation::OpenInterestApplyOutcome::Applied
                        | v2_market_observation::OpenInterestApplyOutcome::ResetGeneration
                ) {
                    let snapshot = reducer.snapshot();
                    if context.relative_inputs != snapshot.relative_inputs
                        || context.marked_inputs != snapshot.marked_inputs
                    {
                        return Err(replay_error(identity, "metric input provenance diverged"));
                    }
                    let expected = [snapshot.relative_change, snapshot.marked_quote_amount];
                    if !assessment::metrics_match(
                        record.metrics.as_ref(),
                        &expected,
                        indices.is_some(),
                    ) {
                        return Err(replay_error(identity, "persisted metrics diverged"));
                    }
                } else if !record.metrics.is_empty() {
                    return Err(replay_error(identity, "rejected input carries metrics"));
                }
            }
            _ => {}
        }
    }
    for (index, disposition) in audit.dispositions.into_iter().enumerate() {
        *origin = Some(Origin::HistoricalDisposition(index));
        match HistoricalOpenInterestDispositionKind::from_code(disposition.kind_code) {
            Some(HistoricalOpenInterestDispositionKind::ExactDuplicate) => {
                history.duplicate_rows = history.duplicate_rows.saturating_add(1)
            }
            Some(HistoricalOpenInterestDispositionKind::ChangedTuple) => {
                history.changed_tuple_rows = history.changed_tuple_rows.saturating_add(1)
            }
            Some(HistoricalOpenInterestDispositionKind::TemporalRegression) => {
                history.temporal_regression_rows =
                    history.temporal_regression_rows.saturating_add(1)
            }
            Some(HistoricalOpenInterestDispositionKind::SettingsMismatch) => {
                history.settings_mismatch_rows = history.settings_mismatch_rows.saturating_add(1)
            }
            None => {
                return Err(OpenInterestReplayError {
                    first_divergent_input: "open-interest/history-disposition".to_owned(),
                    reason: "unknown historical OI disposition".to_owned(),
                });
            }
        }
    }
    history.duplicate_rows = history
        .duplicate_rows
        .saturating_add(audit.duplicate_overflow);
    history.changed_tuple_rows = history
        .changed_tuple_rows
        .saturating_add(audit.changed_tuple_overflow);
    history.temporal_regression_rows = history
        .temporal_regression_rows
        .saturating_add(audit.temporal_regression_overflow);
    history.settings_mismatch_rows = history
        .settings_mismatch_rows
        .saturating_add(audit.settings_mismatch_overflow);
    history.lost_rows = history
        .lost_rows
        .saturating_add(audit.losses.len() as u64)
        .saturating_add(audit.lineage_overflow);
    if history.enabled || history.persisted_rows > 0 || history.lost_rows > 0 {
        history.enabled = true;
        history.recorder_state = HistoricalRecorderState::Ready;
        history.age_us = assessed_at_us.saturating_sub(history.last_receive_time_us);
        if history.source_limitations.is_empty() {
            history.source_availability = ObservationAvailability::Warming;
            history
                .source_limitations
                .insert(LimitationCode::DatasetOnly);
        }
        history = history.transitioned();
    }
    reducer.set_history_status(history);
    reducer.refresh(assessed_at_us);
    Ok(Some(reducer.snapshot()))
}

pub(crate) fn replay_open_interest_located(
    records: &[ObservationRecord],
    audit: HistoricalReplayAudit,
    at: u64,
    explicit: bool,
) -> Result<
    Option<OpenInterestObservationSnapshot>,
    crate::observation::replay_origin::LocatedReplayError<OpenInterestReplayError>,
> {
    let scope = if explicit {
        ReplayAssessment::AsOf(at)
    } else {
        ReplayAssessment::FullCapture(at)
    };
    locate(|origin| replay_inner(records, audit, scope, origin, None))
}

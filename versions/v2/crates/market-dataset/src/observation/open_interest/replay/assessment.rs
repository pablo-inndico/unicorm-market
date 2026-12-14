use super::{HistoricalReplayAudit, ObservationRecord, OpenInterestReplayError};
use crate::observation::replay_origin::LocalReplayOrigin as Origin;
use v2_market_observation::ObservationFamily;

/// Explicit scope: a complete capture does not claim timing for audit overflow.
pub(super) enum ReplayAssessment {
    FullCapture(u64),
    AsOf(u64),
    /// Already resolved by the causal entrypoint against every original input.
    Resolved(u64),
}

struct EvidenceTime {
    order: (u64, u64, u16, u8, u64, u64),
    available_at_us: u64,
    path: &'static str,
    kind: EvidenceKind,
}

enum EvidenceKind {
    Record(usize),
    Disposition(usize),
    Loss(usize),
}

/// Accepted O1 already retains its actual assessment clock in the marked metric.
/// Receive/recording clocks cannot substitute for that domain-control input.
pub(super) fn application_time(
    row: &ObservationRecord,
    context: crate::OpenInterestRecordContext,
    policy: v2_market_observation::OpenInterestPolicy,
) -> Result<u64, OpenInterestReplayError> {
    use v2_market_observation::{FormulaId as F, MetricId as M, OpenInterestApplyOutcome as O};
    use v2_runtime_core::MeasurementUnit as U;
    let sample = row.observation.header.sample;
    if !matches!(context.outcome, O::Applied | O::ResetGeneration) {
        return Ok(sample.receive_time_us);
    }
    let fail = || {
        replay_error(
            sample,
            "missing or invalid recorded OI assessment metric contract",
        )
    };
    let [relative, marked] = row.metrics.as_ref() else {
        return Err(fail());
    };
    for (metric, id, formula, unit) in [
        (
            relative,
            M::OpenInterestChange,
            F::OpenInterestChangeV1,
            U::Ratio,
        ),
        (
            marked,
            M::OpenInterestMarkedQuoteAmount,
            F::OpenInterestMarkedQuoteAmountV1,
            U::QuoteAmount,
        ),
    ] {
        if metric.identity.metric != id
            || metric.identity.formula != formula
            || metric.identity.unit != unit
            || metric.identity.window_us != policy.metric_window_us
        {
            return Err(fail());
        }
    }
    if marked.observed_at_us < sample.receive_time_us {
        return Err(fail());
    }
    Ok(marked.observed_at_us)
}

impl ReplayAssessment {
    pub(super) fn resolve(
        self,
        records: &[ObservationRecord],
        audit: &HistoricalReplayAudit,
        origin: &mut Option<Origin>,
    ) -> Result<u64, OpenInterestReplayError> {
        let evidence = records
            .iter()
            .enumerate()
            .map(|(index, record)| {
                let (available_at_us, path) =
                    crate::observation::replay::assessment::record_availability(record);
                EvidenceTime {
                    order: record.causal_order(),
                    available_at_us,
                    path,
                    kind: EvidenceKind::Record(index),
                }
            })
            .chain(
                audit
                    .dispositions
                    .iter()
                    .enumerate()
                    .map(|(index, value)| EvidenceTime {
                        order: (
                            value.receive_time_us,
                            value.period_end_us,
                            ObservationFamily::HistoricalOpenInterest.code(),
                            3,
                            value.source_generation,
                            value.request_sequence,
                        ),
                        kind: EvidenceKind::Disposition(index),
                        available_at_us: value.receive_time_us,
                        path: "",
                    }),
            )
            .chain(
                audit
                    .losses
                    .iter()
                    .enumerate()
                    .map(|(index, value)| EvidenceTime {
                        order: (
                            value.receive_time_us,
                            value.event_time_us,
                            ObservationFamily::HistoricalOpenInterest.code(),
                            2,
                            value.source_generation,
                            value.provider_sequence,
                        ),
                        kind: EvidenceKind::Loss(index),
                        available_at_us: value.receive_time_us,
                        path: "",
                    }),
            );
        let assessed_at_us = match self {
            Self::FullCapture(capture_end_us) => {
                return Ok(evidence
                    .map(|value| value.available_at_us)
                    .max()
                    .unwrap_or(0)
                    .max(capture_end_us));
            }
            Self::AsOf(assessed_at_us) => assessed_at_us,
            Self::Resolved(assessed_at_us) => return Ok(assessed_at_us),
        };
        if let Some(future) = evidence
            .filter(|value| value.available_at_us > assessed_at_us)
            .min_by_key(|value| value.order)
        {
            *origin = Some(match future.kind {
                EvidenceKind::Record(i) => Origin::Record(i),
                EvidenceKind::Disposition(i) => Origin::HistoricalDisposition(i),
                EvidenceKind::Loss(i) => Origin::Loss(i),
            });
            let mut identity = match future.kind {
                EvidenceKind::Record(_) => format!(
                    "open-interest/generation-{}/sequence-{}",
                    future.order.4, future.order.5
                ),
                EvidenceKind::Disposition(_) => format!(
                    "open-interest/history-disposition/generation-{}/request-{}",
                    future.order.4, future.order.5
                ),
                EvidenceKind::Loss(_) => format!(
                    "open-interest/history-loss/generation-{}/sequence-{}",
                    future.order.4, future.order.5
                ),
            };
            if !future.path.is_empty() {
                identity.push('/');
                identity.push_str(future.path);
            }
            return Err(OpenInterestReplayError {
                first_divergent_input: identity,
                reason: if future.path.is_empty() {
                    "evidence receive time is after replay assessment time"
                } else {
                    "evidence availability time is after replay assessment time"
                }
                .to_owned(),
            });
        }
        if [
            audit.duplicate_overflow,
            audit.changed_tuple_overflow,
            audit.temporal_regression_overflow,
            audit.settings_mismatch_overflow,
            audit.lineage_overflow,
        ]
        .iter()
        .any(|count| *count != 0)
        {
            return Err(OpenInterestReplayError {
                first_divergent_input: "open-interest/history-audit-overflow".to_owned(),
                reason: "untimed audit overflow cannot establish replay assessment time".to_owned(),
            });
        }
        Ok(assessed_at_us)
    }
}

use v2_market_observation::OpenInterestPolicy;
pub(super) fn validate_policy_context(
    record: &ObservationRecord,
    policy: OpenInterestPolicy,
) -> Result<(), OpenInterestReplayError> {
    let identity = record.observation.header.sample;
    let Some(context) = record.open_interest.as_deref().copied() else {
        return Err(replay_error(
            identity,
            "missing open-interest policy context",
        ));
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
    Ok(())
}

pub(super) fn replay_error(
    identity: v2_market_observation::ProviderSampleIdentity,
    reason: &str,
) -> OpenInterestReplayError {
    OpenInterestReplayError {
        first_divergent_input: format!(
            "open-interest/generation-{}/sequence-{}",
            identity.source.source_generation, identity.provider_sequence
        ),
        reason: reason.to_owned(),
    }
}

pub(super) fn ordered_records<'a>(
    records: &'a [ObservationRecord],
    indices: Option<&[usize]>,
) -> Vec<(usize, &'a ObservationRecord)> {
    if let Some(indices) = indices {
        indices
            .iter()
            .map(|&index| (index, &records[index]))
            .collect()
    } else {
        let mut ordered = records.iter().enumerate().collect::<Vec<_>>();
        ordered.sort_by_key(|(_, record)| record.causal_order());
        ordered
    }
}

/// Causal proof retains exact scalar bits; legacy callers keep their established equality.
pub(super) fn metrics_match(
    actual: &[v2_market_observation::MetricSnapshot],
    expected: &[v2_market_observation::MetricSnapshot],
    exact: bool,
) -> bool {
    actual == expected
        && (!exact
            || actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.value.map(f64::to_bits) == b.value.map(f64::to_bits)))
}

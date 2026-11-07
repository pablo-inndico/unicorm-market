use super::{HistoricalReplayAudit, ObservationRecord, OpenInterestReplayError};
use v2_market_observation::ObservationFamily;

/// Explicit scope: a complete capture does not claim timing for audit overflow.
pub(super) enum ReplayAssessment {
    FullCapture(u64),
    AsOf(u64),
}

struct EvidenceTime {
    order: (u64, u64, u16, u8, u64, u64),
    kind: EvidenceKind,
}

enum EvidenceKind {
    Record,
    Disposition,
    Loss,
}

impl ReplayAssessment {
    pub(super) fn resolve(
        self,
        records: &[ObservationRecord],
        audit: &HistoricalReplayAudit,
    ) -> Result<u64, OpenInterestReplayError> {
        let evidence = records
            .iter()
            .map(|record| EvidenceTime {
                order: record.causal_order(),
                kind: EvidenceKind::Record,
            })
            .chain(audit.dispositions.iter().map(|value| EvidenceTime {
                order: (
                    value.receive_time_us,
                    value.period_end_us,
                    ObservationFamily::HistoricalOpenInterest.code(),
                    3,
                    value.source_generation,
                    value.request_sequence,
                ),
                kind: EvidenceKind::Disposition,
            }))
            .chain(audit.losses.iter().map(|value| EvidenceTime {
                order: (
                    value.receive_time_us,
                    value.event_time_us,
                    ObservationFamily::HistoricalOpenInterest.code(),
                    2,
                    value.source_generation,
                    value.provider_sequence,
                ),
                kind: EvidenceKind::Loss,
            }));
        let assessed_at_us = match self {
            Self::FullCapture(capture_end_us) => {
                return Ok(evidence
                    .map(|value| value.order.0)
                    .max()
                    .unwrap_or(0)
                    .max(capture_end_us));
            }
            Self::AsOf(assessed_at_us) => assessed_at_us,
        };
        if let Some(future) = evidence
            .filter(|value| value.order.0 > assessed_at_us)
            .min_by_key(|value| value.order)
        {
            let identity = match future.kind {
                EvidenceKind::Record => format!(
                    "open-interest/generation-{}/sequence-{}",
                    future.order.4, future.order.5
                ),
                EvidenceKind::Disposition => format!(
                    "open-interest/history-disposition/generation-{}/request-{}",
                    future.order.4, future.order.5
                ),
                EvidenceKind::Loss => format!(
                    "open-interest/history-loss/generation-{}/sequence-{}",
                    future.order.4, future.order.5
                ),
            };
            return Err(OpenInterestReplayError {
                first_divergent_input: identity,
                reason: "evidence receive time is after replay assessment time".to_owned(),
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

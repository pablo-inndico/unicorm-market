//! Offline assessment scope; original provider clocks and timeline stay immutable.
use super::{CausalReplayItem, HistoricalReplayAudit, ObservationReplayError};
use crate::observation::ObservationRecord;
use v2_market_observation::ObservationFamily;

type Order = (u64, u64, u16, u8, u64, (u8, u64));

struct Evidence {
    order: Order,
    available_at_us: u64,
    identity: String,
}

pub(in crate::observation) fn resolve(
    items: &[CausalReplayItem],
    audit: &HistoricalReplayAudit,
    overflow: &[(ObservationFamily, u64)],
    requested: Option<u64>,
) -> Result<u64, ObservationReplayError> {
    let evidence = evidence(items, audit);
    let Some(cut) = requested else {
        return Ok(evidence
            .map(|value| value.available_at_us)
            .max()
            .unwrap_or(0));
    };
    if let Some((_, error)) = first_future(items, audit, cut) {
        return Err(error);
    }
    // Overflow has no occurrence clock. Never assign it the capture end or zero.
    if let Some((family, _)) = overflow.iter().find(|(_, count)| *count != 0) {
        return Err(ObservationReplayError {
            first_divergent_input: format!("observation/family-{:02}/loss-overflow", family.code()),
            reason: "untimed loss overflow cannot establish replay assessment time".into(),
        });
    }
    // The existing OI assessment checker retains historical overflow identities.
    Ok(cut)
}

fn evidence<'a>(
    items: &'a [CausalReplayItem],
    audit: &'a HistoricalReplayAudit,
) -> impl Iterator<Item = Evidence> + 'a {
    items
        .iter()
        .map(item_evidence)
        .chain(audit.dispositions.iter().map(|value| Evidence {
            order: (
                value.receive_time_us,
                value.period_end_us,
                ObservationFamily::HistoricalOpenInterest.code(),
                3,
                value.source_generation,
                (0, value.request_sequence),
            ),
            available_at_us: value.receive_time_us,
            identity: format!(
                "open-interest/history-disposition/generation-{}/request-{}",
                value.source_generation, value.request_sequence
            ),
        }))
}

pub(in crate::observation) fn first_future(
    items: &[CausalReplayItem],
    audit: &HistoricalReplayAudit,
    cut: u64,
) -> Option<(Order, ObservationReplayError)> {
    evidence(items, audit)
        .filter(|value| value.available_at_us > cut)
        .min_by_key(|value| value.order)
        .map(|future| {
            (
                future.order,
                ObservationReplayError {
                    first_divergent_input: future.identity,
                    reason: "evidence receive or processing time is after replay assessment time"
                        .into(),
                },
            )
        })
}

fn item_evidence(item: &CausalReplayItem) -> Evidence {
    let (available_at_us, identity) = match item {
        CausalReplayItem::Base(record) => (
            record.receive_time_us,
            format!(
                "base/{}/generation-{}/sequence-{}",
                record.record_type, record.source_generation, record.sequence,
            ),
        ),
        CausalReplayItem::Observation(record) => {
            let sample = record.observation.header.sample;
            let family = record.observation.header.family;
            let (time, path) = record_availability(record);
            let root = if matches!(
                family,
                ObservationFamily::CurrentOpenInterest | ObservationFamily::HistoricalOpenInterest
            ) {
                "open-interest".to_owned()
            } else {
                format!("observation/family-{:02}", family.code())
            };
            let mut identity = format!(
                "{root}/generation-{}/sequence-{}",
                sample.source.source_generation, sample.provider_sequence
            );
            if !path.is_empty() {
                identity.push('/');
                identity.push_str(path);
            }
            (time, identity)
        }
        CausalReplayItem::ObservationLoss { family, lineage } => {
            let root = if *family == ObservationFamily::HistoricalOpenInterest {
                "open-interest/history-loss".to_owned()
            } else {
                format!("observation/family-{:02}/loss", family.code())
            };
            (
                lineage.receive_time_us,
                format!(
                    "{root}/generation-{}/sequence-{}",
                    lineage.source_generation, lineage.provider_sequence
                ),
            )
        }
    };
    Evidence {
        order: item.order(),
        available_at_us,
        identity,
    }
}

pub(in crate::observation) fn record_availability(
    record: &ObservationRecord,
) -> (u64, &'static str) {
    let mut latest = (record.observation.header.sample.receive_time_us, "");
    let mut include = |time, path| {
        if time > latest.0 {
            latest = (time, path);
        }
    };
    if let Some(context) = record.input_context.as_deref() {
        include(context.recorded_at_us, "input/recorded-at");
    }
    if let Some(context) = record.reference.as_deref() {
        include(context.admission.admission_time_us, "reference/admission");
        for assessment in [context.spot_perpetual_basis, context.mark_index_premium]
            .into_iter()
            .flatten()
        {
            include(assessment.metric.observed_at_us, "reference/metric");
            for input in [assessment.reference_input, assessment.comparison_input]
                .into_iter()
                .flatten()
            {
                include(input.receive_time_us, "reference/input");
            }
        }
        if let Some(boundary) = context.boundary {
            for input in [boundary.spot, boundary.perpetual].into_iter().flatten() {
                include(
                    input.admission.admission_time_us,
                    "reference/boundary/admission",
                );
                include(input.identity.receive_time_us, "reference/boundary/input");
            }
        }
        if let Some(assessment) = context.provider_reconciliation {
            include(
                assessment.metric.observed_at_us,
                "reference/reconciliation/metric",
            );
            for input in [
                assessment.provider_input,
                assessment.spot_input,
                assessment.perpetual_input,
            ]
            .into_iter()
            .flatten()
            {
                include(input.receive_time_us, "reference/reconciliation/input");
            }
        }
    }
    if let Some(context) = record.global_account_change.as_deref() {
        include(context.admitted_at_us, "global-account/admission");
    }
    if let Some(context) = record.top_account_change.as_deref() {
        include(context.admitted_at_us, "top-account/admission");
    }
    if let Some(context) = record.top_position_change.as_deref() {
        include(context.admitted_at_us, "top-position/admission");
    }
    if let Some(context) = record.liquidation.as_deref() {
        for (time, path) in [
            (context.pre_input_assessed_at_us, "liquidation/pre-input"),
            (context.refresh_at_us, "liquidation/refresh"),
            (context.result.assessed_at_us, "liquidation/result"),
            (
                context.quality.loss_receive_time_us,
                "liquidation/quality/loss",
            ),
            (
                context.quality.missing_input_at_us,
                "liquidation/quality/missing",
            ),
            (
                context.quality.invalid_input_at_us,
                "liquidation/quality/invalid",
            ),
        ] {
            include(time, path);
        }
    }
    for metric in &record.metrics {
        include(metric.observed_at_us, "metric/observed-at");
    }
    latest
}

#[cfg(test)]
#[path = "assessment_spec.rs"]
mod spec;

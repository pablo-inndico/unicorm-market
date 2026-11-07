use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use v2_market_observation::{
    LimitationCode, ObservationFamily, SampledSourceReason, SampledSourceState,
};

use super::limitation_name;
use crate::observation_view::model::{ObservationFamilyRow, ReferenceQualityRow, ReferenceView};

pub(super) fn lines(
    compact: bool,
    view: &ReferenceView,
    families: &[ObservationFamilyRow],
) -> Vec<Line<'static>> {
    if view.quality.is_empty() {
        return families
            .iter()
            .filter(|row| is_reference_family(row.family))
            .map(family_line)
            .collect();
    }
    let mut output = families
        .iter()
        .filter(|row| row.family == ObservationFamily::ReferencePrice)
        .map(family_line)
        .collect::<Vec<_>>();
    output.extend(view.quality.iter().map(|row| source_line(row, compact)));
    output
}

fn source_line(row: &ReferenceQualityRow, compact: bool) -> Line<'static> {
    let state = row.state.map_or("UNAVAILABLE", state_name);
    let reason = row.reason.map_or("not observed", reason_name);
    let identity = row.identity.as_ref().map_or_else(
        || "gen=- seq=-".to_owned(),
        |value| format!("gen={} seq={}", value.generation, value.sequence),
    );
    let detail = if compact {
        format!(
            "reason={reason} requests={} queue={}/{} age={} lim={}",
            row.requests,
            row.queue_depth,
            row.queue_high_water,
            row.age_us,
            primary(&row.limitations)
        )
    } else {
        format!(
            "reason={reason} requests={} weight={} rate_limits={} queue={}/{} dropped={} backoff={} age={} {identity} lim={}",
            row.requests,
            row.provider_weight,
            row.rate_limits,
            row.queue_depth,
            row.queue_high_water,
            row.dropped_outputs,
            row.backoff_us,
            row.age_us,
            primary(&row.limitations)
        )
    };
    Line::from(Span::styled(
        format!(" {:<25} {state:<13} {detail}", family_name(row.family)),
        Style::default().fg(state_color(row.state)),
    ))
}

fn family_line(row: &ObservationFamilyRow) -> Line<'static> {
    Line::from(format!(
        " {:<25} {:<13} cadence={} age={} observed/lost={}/{} lim={}",
        family_name(row.family),
        row.availability,
        row.observed_cadence_us,
        row.freshness_us,
        row.observed,
        row.lost,
        row.limitations
            .first()
            .and_then(|code| LimitationCode::from_code(*code).ok())
            .map_or("none", limitation_name)
    ))
}

fn is_reference_family(value: ObservationFamily) -> bool {
    matches!(
        value,
        ObservationFamily::ReferencePrice
            | ObservationFamily::FundingPolicy
            | ObservationFamily::ProviderBasis
    )
}

fn family_name(value: ObservationFamily) -> &'static str {
    match value {
        ObservationFamily::ReferencePrice => "Reference price",
        ObservationFamily::FundingPolicy => "Funding policy",
        ObservationFamily::ProviderBasis => "Provider basis",
        _ => "Other",
    }
}

fn state_name(value: SampledSourceState) -> &'static str {
    match value {
        SampledSourceState::Starting => "STARTING",
        SampledSourceState::Healthy => "HEALTHY",
        SampledSourceState::Unavailable => "UNAVAILABLE",
        SampledSourceState::RateLimited => "RATE_LIMITED",
        SampledSourceState::Saturated => "SATURATED",
        SampledSourceState::Stopped => "STOPPED",
    }
}

fn reason_name(value: SampledSourceReason) -> &'static str {
    match value {
        SampledSourceReason::None => "None",
        SampledSourceReason::ProviderNotReported => "ProviderNotReported",
        SampledSourceReason::StartFailed => "StartFailed",
        SampledSourceReason::RuntimeStartFailed => "RuntimeStartFailed",
        SampledSourceReason::Dns => "Dns",
        SampledSourceReason::Timeout => "Timeout",
        SampledSourceReason::Transport => "Transport",
        SampledSourceReason::Protocol => "Protocol",
        SampledSourceReason::RateLimited => "RateLimited",
        SampledSourceReason::ResponseOversized => "ResponseOversized",
        SampledSourceReason::Parse => "Parse",
        SampledSourceReason::OutputSaturated => "OutputSaturated",
        SampledSourceReason::WorkerDisconnected => "WorkerDisconnected",
    }
}

fn state_color(value: Option<SampledSourceState>) -> Color {
    match value {
        Some(SampledSourceState::Healthy) => Color::Green,
        Some(SampledSourceState::Starting | SampledSourceState::RateLimited) => Color::Yellow,
        Some(
            SampledSourceState::Unavailable
            | SampledSourceState::Saturated
            | SampledSourceState::Stopped,
        ) => Color::Red,
        None => Color::DarkGray,
    }
}

fn primary(values: &[LimitationCode]) -> &'static str {
    values.first().copied().map_or("none", limitation_name)
}

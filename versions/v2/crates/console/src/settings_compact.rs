use ratatui::{
    Frame,
    layout::Rect,
    widgets::{Block, Borders, Paragraph, Wrap},
};
use v2_runtime_core::OperatorSnapshot;

use crate::{
    market_view_format::duration,
    settings_view::{enabled, next_action, optional, state_line, value_line},
};

pub(crate) fn draw_compact(frame: &mut Frame, area: Rect, snapshot: &OperatorSnapshot) {
    let lines = vec![
        state_line("State", &snapshot.settings_state),
        state_line("Sync", &snapshot.settings_sync_state),
        value_line("Surface", "SNAPSHOT ONLY · TYPED CONTROLS"),
        value_line(
            "Identity",
            format!(
                "saved rev {} · runtime rev {}",
                optional(snapshot.revision, "staged"),
                optional(snapshot.applied_revision, "none")
            ),
        ),
        value_line(
            "Market input",
            format!("{} · {}", snapshot.pair, snapshot.book_depth),
        ),
        value_line(
            "Applied",
            format!(
                "{} · {}",
                snapshot.applied_pair, snapshot.applied_book_depth
            ),
        ),
        value_line(
            "Operation",
            format!(
                "{} · {:.1}x · {:.2} USDT",
                duration(snapshot.operation_horizon_us),
                snapshot.leverage,
                snapshot.capital_quote
            ),
        ),
        value_line("Context", &snapshot.context_readiness),
        value_line("Recording", &snapshot.recorder_reason),
        value_line("Evidence set", &snapshot.evidence.evidence_set_version),
        value_line(
            "Samplers",
            format!(
                "funding {} · basis {}",
                enabled(snapshot.funding_policy_sampler_enabled),
                enabled(snapshot.provider_basis_sampler_enabled)
            ),
        ),
        value_line(
            "Costs",
            format!("{:.2} bps conservative", snapshot.conservative_cost_bps),
        ),
        state_line("Deferred", "Risk/Execution"),
        value_line("Next action", next_action(snapshot)),
        value_line(
            "Keys",
            "m memory-only · Ctrl+P feed · a apply · 1-5 panels · q quit",
        ),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }).block(
            Block::default()
                .title(" Settings · compact ")
                .borders(Borders::ALL),
        ),
        area,
    );
}

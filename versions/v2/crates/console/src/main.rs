#[cfg(feature = "roadmap-6-analysis")]
mod analysis_display;
#[cfg(feature = "roadmap-6-analysis")]
mod analysis_view;
#[cfg(feature = "roadmap-6-analysis")]
mod book_policy_view;
#[cfg(feature = "roadmap-6-analysis")]
mod book_view;
mod decision_board;
mod decision_chart_view;
mod decision_levels;
mod decision_pressure;
mod decision_trace;
mod decision_trips;
mod decision_view;
mod evidence_view;
#[cfg(feature = "roadmap-6-analysis")]
mod learning_view;
mod market_view;
mod market_view_format;
#[cfg(feature = "roadmap-5e")]
mod observation_view;
mod operator_control;
mod overview_view;
mod runtime_health_latency;
mod runtime_health_queue;
mod runtime_health_view;
mod settings_columns;
mod settings_compact;
mod settings_policy_view;
mod settings_top_account_view;
mod settings_top_position_view;
mod settings_view;
mod shadows_history;
mod shadows_view;
mod shadows_why;
mod tui;
mod tui_status;

#[cfg(test)]
#[path = "operator_control_spec.rs"]
mod operator_control_spec;

fn main() -> std::io::Result<()> {
    tui::run()
}

//! Typed control and projection over the existing operator connection.
use super::*;
use v2_analysis_contracts::{analysis_channel::*, operator_adaptive::*};
pub(super) fn stage(line: &str, state: &Mutex<RuntimeState>) -> Result<bool, String> {
    let AnalysisEdit::Adaptive(edit) = decode_analysis_edit(line)? else {
        return Ok(false);
    };
    let mut state = state.try_lock().map_err(|_| "runtime control busy")?;
    let open = state.settings.try_session_state().ok_or("settings busy")?
        != v2_runtime_core::SessionState::Closed;
    let next = edit.prepare(state.staged.adaptive_model, open)?;
    if next.enabled && next.retention_us <= state.staged.operation_horizon_us {
        return Err("learning retention must exceed operation horizon".into());
    }
    state.staged.adaptive_model = next;
    Ok(true)
}
pub(super) fn attach(
    cache: &Mutex<LaneCache>,
    assessment: &mut AnalysisAssessmentView,
    mut view: AdaptiveView,
    settings: Option<&v2_runtime_core::SharedSettingsSnapshot>,
    at: u64,
) {
    let registry = cache.try_lock().ok().and_then(|c| c.models.clone());
    if let Some((r, s)) = registry.as_ref().zip(settings) {
        view.lifecycle = r
            .status(s)
            .filter(|l| l.assessed_at_us <= at)
            .as_ref()
            .map(LifecycleView::from);
    }
    assessment
        .metrics
        .get_or_insert_with(|| AnalysisMetricsView {
            readiness: "NO_SAMPLES".into(),
            ..Default::default()
        })
        .learning = Some(view);
}

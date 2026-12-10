//! Off-path source controls; existing full-candidate Apply owns publication.
use crate::RuntimeState;
use std::sync::Mutex;
use v2_runtime_core::{
    ObservationControlsView, ObservationPolicy, ObservationSwitch, encode_observation_controls,
};

pub(crate) fn stage_closed(
    state: &mut RuntimeState,
    edit: ObservationSwitch,
) -> Result<(), String> {
    crate::operator_commands::require_closed(state)?;
    if !cfg!(feature = "roadmap-5e") {
        return Err("observation source controls requires roadmap-5e runtime".into());
    }
    let p = &mut state.staged.observation_policy;
    let enabled = match edit {
        ObservationSwitch::ExecutedTrades => &mut p.executed_trade_bridge,
        ObservationSwitch::RpiDepth => &mut p.rpi_depth_source,
        ObservationSwitch::ReferencePrices => &mut p.reference_price_bridge,
        ObservationSwitch::CurrentOpenInterest => &mut p.current_open_interest_bridge,
        ObservationSwitch::ForcedLiquidations => &mut p.forced_liquidation_bridge,
        ObservationSwitch::HistoricalOpenInterest => &mut p.historical_open_interest_sampler,
        ObservationSwitch::OperatorAppendix => &mut p.operator_appendix_enabled,
    };
    *enabled = !*enabled;
    Ok(())
}
fn flags(p: &ObservationPolicy) -> [bool; 7] {
    [
        p.executed_trade_bridge,
        p.rpi_depth_source,
        p.reference_price_bridge,
        p.current_open_interest_bridge,
        p.forced_liquidation_bridge,
        p.historical_open_interest_sampler,
        p.operator_appendix_enabled,
    ]
}
pub(crate) fn project(
    state: &RuntimeState,
    assessed_at_us: u64,
) -> Result<ObservationControlsView, String> {
    let session = state
        .settings
        .try_session_state()
        .ok_or("source controls delayed: settings busy/unavailable")?;
    let applied = state.runtime.applied_settings_snapshot();
    Ok(ObservationControlsView {
        schema_version: 1,
        assessed_at_us,
        session,
        runtime_supported: cfg!(feature = "roadmap-5e"),
        capture_enabled: state.market_enabled,
        staged_enabled: flags(&state.staged.observation_policy),
        applied_schema_version: applied.map(|s| s.schema_version()),
        applied_revision: applied.map(|s| s.revision()),
        applied_fingerprint: applied.map(|s| s.fingerprint()),
        applied_enabled: applied.map(|s| flags(&s.candidate().observation_policy)),
    })
}
pub(crate) fn query(state: &Mutex<RuntimeState>) -> Result<String, String> {
    let view = {
        let state = state
            .try_lock()
            .map_err(|_| "source controls delayed: runtime busy/unavailable")?;
        project(&state, crate::now_us())?
    };
    encode_observation_controls(&view)
}

#[cfg(test)]
#[path = "operator_sources_spec.rs"]
mod spec;

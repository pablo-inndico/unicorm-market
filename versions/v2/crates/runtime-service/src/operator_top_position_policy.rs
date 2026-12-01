//! Off-path F3 candidate controls and scalar operator policy read projection.
use crate::RuntimeState;
use std::sync::Mutex;
use v2_runtime_core::{
    ObservationPolicy, TopPositionPolicyEdit as Edit, TopPositionPolicyView,
    TopPositionRuntimePolicy as Policy, encode_top_position_policy,
};
const POLLS: [u64; 3] = [300_000_000, 600_000_000, 900_000_000];
const AGES: [u64; 4] = [600_000_000, 900_000_000, 1_800_000_000, 3_600_000_000];
pub(crate) fn stage_closed(state: &mut RuntimeState, edit: Edit) -> Result<(), String> {
    crate::operator_commands::require_closed(state)?;
    let policy = &state.staged.observation_policy;
    let mut enabled = policy.top_trader_position_ratio_sampler;
    let mut poll = policy.top_trader_position_ratio_poll_us;
    let mut age = policy.top_trader_position_ratio_stale_after_us;
    match edit {
        Edit::Toggle => enabled = !enabled,
        Edit::CyclePoll => poll = next(poll, &POLLS),
        Edit::CycleMaxAge => {}
    }
    let minimum = poll
        .checked_add(ObservationPolicy::POSITIONING_PERIOD_US)
        .ok_or("top-position age overflow")?;
    if !(ObservationPolicy::POSITIONING_PERIOD_US..=86_400_000_000).contains(&poll) {
        return Err("top-position poll is invalid".into());
    }
    age = if edit == Edit::CycleMaxAge {
        let start = AGES
            .iter()
            .position(|v| *v == age)
            .map_or(0, |i| (i + 1) % AGES.len());
        (0..AGES.len())
            .map(|offset| AGES[(start + offset) % AGES.len()])
            .find(|v| *v >= minimum)
            .unwrap_or(minimum)
    } else {
        age.max(minimum)
    };
    let policy = &mut state.staged.observation_policy;
    policy.top_trader_position_ratio_sampler = enabled;
    policy.top_trader_position_ratio_poll_us = poll;
    policy.top_trader_position_ratio_stale_after_us = age;
    Ok(())
}
fn next(current: u64, values: &[u64]) -> u64 {
    values
        .iter()
        .position(|v| *v == current)
        .map_or(values[0], |i| values[(i + 1) % values.len()])
}
pub(crate) fn project(
    state: &RuntimeState,
    assessed_at_us: u64,
) -> Result<TopPositionPolicyView, String> {
    let session = state
        .settings
        .try_session_state()
        .ok_or("policy read delayed: settings busy/unavailable")?;
    let staged = &state.staged.observation_policy;
    let applied = state.runtime.applied_settings_snapshot();
    let schema = applied.map(|s| s.schema_version());
    let policy = applied.map(|s| &s.candidate().observation_policy);
    let enabled = policy.map(|p| p.top_trader_position_ratio_sampler);
    let operational = policy.filter(|_| schema.is_some_and(|s| s >= 9));
    Ok(TopPositionPolicyView {
        schema_version: 1,
        assessed_at_us,
        session,
        runtime_supported: cfg!(feature = "roadmap-5e"),
        capture_enabled: state.market_enabled,
        staged_enabled: staged.top_trader_position_ratio_sampler,
        staged_poll_us: staged.top_trader_position_ratio_poll_us,
        staged_max_age_us: staged.top_trader_position_ratio_stale_after_us,
        applied_schema_version: schema,
        applied_revision: applied.map(|s| s.revision()),
        applied_fingerprint: applied.map(|s| s.fingerprint()),
        applied_enabled: enabled,
        applied_poll_us: operational.map(|p| p.top_trader_position_ratio_poll_us),
        applied_max_age_us: operational.map(|p| p.top_trader_position_ratio_stale_after_us),
        period_us: ObservationPolicy::POSITIONING_PERIOD_US,
        runtime_policy: match (schema, enabled) {
            (None, _) => Policy::Unapplied,
            (_, Some(false)) => Policy::Disabled,
            (Some(s), Some(true)) if s < 9 => Policy::RequiresApply,
            _ => Policy::Current,
        },
    })
}
pub(crate) fn query(state: &Mutex<RuntimeState>) -> Result<String, String> {
    let view = {
        let state = state
            .try_lock()
            .map_err(|_| "policy read delayed: runtime busy/unavailable")?;
        project(&state, crate::now_us())?
    };
    encode_top_position_policy(&view)
}
#[cfg(test)]
#[path = "operator_top_position_policy_spec.rs"]
mod spec;

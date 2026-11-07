use super::{OpenInterestPolicy, OpenInterestShellState};
use crate::observation_pipeline::shell_state::{ShellStateError, ensure, scope};
use v2_market_observation::OpenInterestReducer;
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) fn state(
    s: &OpenInterestShellState,
    expected: &SharedSettingsSnapshot,
    cut: u64,
) -> Result<OpenInterestReducer, ShellStateError> {
    ensure(
        s.schema_version == OpenInterestShellState::SCHEMA_VERSION,
        "oi.shell.schema",
    )?;
    scope(&s.settings, expected)?;
    let c = expected.candidate();
    ensure(
        s.policy
            == OpenInterestPolicy {
                freshness_us: c.open_interest_freshness_us,
                max_join_skew_us: c.max_cross_source_skew_us,
                metric_window_us: c.open_interest_poll_us,
            }
            && s.enabled
                == (c.observation_policy.current_open_interest_bridge
                    || c.observation_policy.historical_open_interest_sampler),
        "oi.shell.policy",
    )?;
    ensure(s.assessed_at_us <= cut, "oi.shell.clock")?;
    let snapshot = s.domain.snapshot;
    let activity = [
        s.domain.current.map(|v| v.identity.receive_time_us),
        s.domain.selected_mark.map(|v| v.0.receive_time_us),
        Some(snapshot.relative_change.observed_at_us),
        Some(snapshot.marked_quote_amount.observed_at_us),
        snapshot.relative_inputs.map(|v| v.current.receive_time_us),
        snapshot
            .relative_inputs
            .and_then(|v| v.previous)
            .map(|v| v.receive_time_us),
        snapshot
            .relative_inputs
            .and_then(|v| v.mark)
            .map(|v| v.receive_time_us),
        snapshot.marked_inputs.map(|v| v.current.receive_time_us),
        snapshot
            .marked_inputs
            .and_then(|v| v.previous)
            .map(|v| v.receive_time_us),
        snapshot
            .marked_inputs
            .and_then(|v| v.mark)
            .map(|v| v.receive_time_us),
    ];
    ensure(
        activity
            .into_iter()
            .flatten()
            .all(|time| time <= s.assessed_at_us),
        "oi.shell.activity_clock",
    )?;
    scope(&s.history_ledger.settings, expected)?;
    let reducer = OpenInterestReducer::restore_continuation(s.domain, expected, cut)?;
    // Validate independent owner history in disposable fixed scratch state only.
    let mut probe = s.domain;
    probe.snapshot.history = s.history;
    let _ = OpenInterestReducer::restore_continuation(probe, expected, cut)?;
    Ok(reducer)
}

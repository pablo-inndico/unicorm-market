//! Cooperative scheduling only: no source, Settings, queue or domain ownership.
pub(crate) const MAX_ROUNDS: usize = 8;
pub(crate) const TURN_BUDGET_US: u64 = 1_000;

/// Polls a complete fair round. True means work was consumed, so do not idle.
/// Time is checked between rounds; an existing call may exceed this soft budget.
pub(crate) fn drain_ready_rounds(
    mut poll: impl FnMut() -> bool,
    mut elapsed_us: impl FnMut() -> u64,
) -> bool {
    let mut had_work = false;
    for _ in 0..MAX_ROUNDS {
        if !poll() {
            break;
        }
        had_work = true;
        if elapsed_us() >= TURN_BUDGET_US {
            break;
        }
    }
    had_work
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn backlog_is_drained_up_to_the_hard_round_cap_without_idle_sleep() {
        let mut calls = 0;
        assert!(drain_ready_rounds(
            || {
                calls += 1;
                true
            },
            || 0
        ));
        assert_eq!(calls, MAX_ROUNDS);
    }
    #[test]
    fn a_stuck_clock_cannot_create_an_unbounded_busy_loop() {
        let mut calls = 0;
        drain_ready_rounds(
            || {
                calls += 1;
                true
            },
            || 0,
        );
        assert_eq!(calls, 8);
    }
    #[test]
    fn the_time_budget_stops_before_the_next_fair_round() {
        let elapsed = Cell::new(0);
        let mut calls = 0;
        drain_ready_rounds(
            || {
                calls += 1;
                elapsed.set(elapsed.get() + 400);
                true
            },
            || elapsed.get(),
        );
        assert_eq!(calls, 3);
    }
    #[test]
    fn idle_polls_once_and_allows_the_existing_idle_sleep() {
        let mut calls = 0;
        assert!(!drain_ready_rounds(
            || {
                calls += 1;
                false
            },
            || 0
        ));
        assert_eq!(calls, 1);
    }
    #[test]
    fn a_busy_source_does_not_skip_the_other_routes_or_the_final_empty_round() {
        let mut routes = [0; 4];
        let mut backlog = 2usize;
        assert!(drain_ready_rounds(
            || {
                // The production caller polls all four routes in each closure call.
                for count in &mut routes {
                    *count += 1;
                }
                let ready = backlog > 0;
                backlog = backlog.saturating_sub(1);
                ready
            },
            || 0
        ));
        assert_eq!(routes, [3; 4]);
        assert_eq!(backlog, 0);
    }
}

#![cfg(test)]
use crate::entry_support::{golden_figures, healthy};
use crate::{LaneMetrics, LaneOutcome, RiskLane, assess_entry, assess_tier0};
use v2_risk_contracts::{EntryAssessment, VerdictClass, VerdictUnavailable};

fn assessment() -> EntryAssessment {
    let figures = golden_figures();
    assess_entry(&healthy(&figures))
}
/// Clock that returns the given instants in order.
fn clock(instants: [u64; 2]) -> impl FnMut() -> u64 {
    let mut next = 0;
    move || {
        next += 1;
        instants[next - 1]
    }
}

#[test]
fn empty_lane_runs_nothing() {
    let mut lane = RiskLane::<u32>::new(5_000);
    assert_eq!(lane.run_pending(clock([0, 0]), |_| assessment()), None);
    assert_eq!(lane.metrics(), LaneMetrics::default());
    assert_eq!(lane.latest(), None);
}

#[test]
fn newer_candidate_replaces_the_pending_one_and_is_counted() {
    let mut lane = RiskLane::new(5_000);
    for candidate in [1u32, 2, 3] {
        lane.submit(candidate);
    }
    assert!(lane.has_pending());
    let mut seen = None;
    lane.run_pending(clock([10, 20]), |candidate| {
        seen = Some(*candidate);
        assessment()
    });
    assert_eq!(seen, Some(3), "only the most recent candidate is assessed");
    let metrics = lane.metrics();
    assert_eq!(
        (metrics.submitted, metrics.coalesced, metrics.completed),
        (3, 2, 1)
    );
    assert!(!lane.has_pending() && !lane.is_running());
}

#[test]
fn completed_assessment_is_published_with_its_latency() {
    let mut lane = RiskLane::new(5_000);
    lane.submit(7u32);
    let outcome = lane
        .run_pending(clock([1_000, 1_800]), |_| assessment())
        .unwrap();
    assert_eq!(
        outcome,
        LaneOutcome::Assessed {
            assessment: assessment(),
            latency_us: 800
        }
    );
    assert_eq!(lane.latest(), Some(outcome));
}

#[test]
fn missed_deadline_yields_unavailable_verdict() {
    let mut lane = RiskLane::new(5_000);
    lane.submit(1u32);
    let on_time = lane
        .run_pending(clock([0, 5_000]), |_| assessment())
        .unwrap();
    assert!(
        matches!(on_time, LaneOutcome::Assessed { .. }),
        "exact edge is on time"
    );
    lane.submit(2u32);
    let late = lane
        .run_pending(clock([0, 5_001]), |_| assessment())
        .unwrap();
    assert_eq!(
        late,
        LaneOutcome::Unavailable {
            reason: VerdictUnavailable::DeadlineMissed,
            latency_us: 5_001
        }
    );
    assert_eq!(lane.metrics().deadline_misses, 1);
    assert_eq!(
        lane.latest(),
        Some(late),
        "the late assessment is discarded, not published"
    );
}

#[test]
fn rule_panic_blocks_entries_and_tier0_continues() {
    let mut lane = RiskLane::new(5_000);
    lane.submit(1u32);
    let outcome = lane
        .run_pending(clock([0, 100]), |_| panic!("injected rule fault"))
        .unwrap();
    assert_eq!(
        outcome,
        LaneOutcome::Unavailable {
            reason: VerdictUnavailable::RuleFault,
            latency_us: 100
        }
    );
    assert_eq!(lane.metrics().faults, 1);
    assert!(
        !lane.is_running(),
        "the lane is usable after a contained panic"
    );
    // The lane recovers for the next candidate.
    lane.submit(2u32);
    assert!(matches!(
        lane.run_pending(clock([200, 300]), |_| assessment()),
        Some(LaneOutcome::Assessed { .. })
    ));
    // Tier 0 shares no state with the lane.
    let (input, policy) = crate::tier0_spec::healthy_case();
    assert_eq!(assess_tier0(&input, &policy), None);
}

#[test]
fn tier0_runs_while_the_lane_is_saturated() {
    let mut lane = RiskLane::new(5_000);
    let (mut input, policy) = crate::tier0_spec::healthy_case();
    input.protection = v2_risk_contracts::ProtectionState::Rejected;
    for candidate in 0..10_000u32 {
        lane.submit(candidate);
        assert!(assess_tier0(&input, &policy).is_some());
    }
    assert_eq!(lane.metrics().coalesced, 9_999);
}

#[test]
fn unavailable_outcome_never_reads_as_approved() {
    let mut lane = RiskLane::new(1);
    lane.submit(1u32);
    let outcome = lane.run_pending(clock([0, 9]), |_| assessment()).unwrap();
    assert!(!matches!(
        outcome,
        LaneOutcome::Assessed {
            assessment: EntryAssessment {
                class: VerdictClass::Approved { .. },
                ..
            },
            ..
        }
    ));
}

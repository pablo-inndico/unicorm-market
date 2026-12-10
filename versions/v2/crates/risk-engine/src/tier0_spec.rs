#![cfg(test)]
use crate::{LiquidationResponse, Tier0Input, Tier0Policy, assess_tier0};
use v2_risk_contracts::{
    ActionKind, ActionReason, ActionUrgency, PositionSnapshot, ProtectionState as S, TradeSide,
    TriggerPriceKind,
};
use v2_runtime_core::KillSwitch;

const OPENED: u64 = 1_000_000;
const DEADLINE: u64 = OPENED + 600_000_000;
const POLICY: Tier0Policy = Tier0Policy {
    confirmation_deadline_us: 2_000_000,
    liquidation_floor_multiple: 5.0,
    liquidation_response: LiquidationResponse::Exit,
};

fn confirmed() -> S {
    S::Confirmed {
        trigger_price: 99_840.0,
        covered_quantity: 0.030,
        trigger_kind: TriggerPriceKind::MarkPrice,
        acknowledged_at_us: OPENED + 100,
    }
}
/// Healthy long: confirmed stop, everything visible, far from liquidation.
fn healthy() -> Tier0Input {
    Tier0Input {
        now_us: OPENED + 5_000_000,
        kill_switch: KillSwitch::Armed,
        position: PositionSnapshot {
            side: TradeSide::Long,
            quantity: 0.030,
            entry_price: 100_000.0,
            stop_distance_bps: 16.0,
            opened_at_us: OPENED,
            quantity_changed_at_us: OPENED,
            deadline_at_us: DEADLINE,
        },
        protection: confirmed(),
        venue_connected: true,
        local_observable: true,
        trigger_price: Some(100_010.0),
        liquidation_distance_bps: Some(1_000.0),
    }
}
fn blind(mut input: Tier0Input) -> Tier0Input {
    input.venue_connected = false;
    input.local_observable = false;
    input.trigger_price = None;
    input
}
/// Shared with the lane isolation specs.
pub(crate) fn healthy_case() -> (Tier0Input, Tier0Policy) {
    (healthy(), POLICY)
}
fn reason(input: &Tier0Input) -> Option<(ActionKind, ActionReason)> {
    assess_tier0(input, &POLICY).map(|d| (d.kind, d.reason))
}
const SAFETY_EXIT: ActionKind = ActionKind::SafetyExit;

#[test]
fn healthy_position_needs_no_safety_action() {
    assert_eq!(assess_tier0(&healthy(), &POLICY), None);
}

#[test]
fn disconnected_with_confirmed_protection_holds() {
    let decision = assess_tier0(&blind(healthy()), &POLICY).unwrap();
    assert_eq!(decision.kind, ActionKind::HoldUnderProtection);
    assert_eq!(decision.reason, ActionReason::HoldUnderProtection);
    assert_eq!(decision.urgency, ActionUrgency::None);
}

#[test]
fn invalid_book_with_confirmed_protection_holds_beyond_twenty_seconds() {
    // V1 escalated Freeze -> SafetyReduce -> SafetyExit in about 20 s.
    for elapsed_s in [1, 20, 21, 60, 300, 590] {
        let mut input = healthy();
        input.local_observable = false;
        input.trigger_price = None;
        input.now_us = OPENED + elapsed_s * 1_000_000;
        assert_eq!(
            reason(&input),
            Some((
                ActionKind::HoldUnderProtection,
                ActionReason::HoldUnderProtection
            )),
            "after {elapsed_s} s"
        );
    }
}

#[test]
fn stale_data_with_confirmed_protection_holds_and_blocks_entries() {
    let mut input = healthy();
    input.local_observable = false;
    let decision = assess_tier0(&input, &POLICY).unwrap();
    assert_eq!(decision.kind, ActionKind::HoldUnderProtection);
    assert!(decision.blocks_new_entries);
    assert!(decision.suspends_economic_tier);
    assert_eq!(decision.assessed_at_us, input.now_us);
}

#[test]
fn protection_rejected_triggers_safety_exit() {
    let mut input = healthy();
    input.protection = S::Rejected;
    assert_eq!(
        reason(&input),
        Some((SAFETY_EXIT, ActionReason::ProtectionNotConfirmed))
    );
}

#[test]
fn protection_pending_past_deadline_triggers_safety_exit() {
    for protection in [
        S::Pending {
            requested_at_us: OPENED,
        },
        S::Unknown { since_us: OPENED },
        S::NotPlaced,
    ] {
        let mut input = healthy();
        input.protection = protection;
        input.now_us = OPENED + POLICY.confirmation_deadline_us + 1;
        assert_eq!(
            reason(&input),
            Some((SAFETY_EXIT, ActionReason::ProtectionNotConfirmed))
        );
    }
}

#[test]
fn protection_pending_within_deadline_does_not_exit() {
    let mut input = healthy();
    input.protection = S::Pending {
        requested_at_us: OPENED,
    };
    input.now_us = OPENED + POLICY.confirmation_deadline_us; // exact edge: still inside
    assert_eq!(assess_tier0(&input, &POLICY), None);
}

#[test]
fn protected_quantity_mismatch_counts_as_unconfirmed_from_the_last_fill() {
    let mut input = healthy();
    input.position.quantity = 0.020; // partial filled; stop still covers 0.030
    input.position.quantity_changed_at_us = input.now_us - 1_000;
    assert_eq!(
        assess_tier0(&input, &POLICY),
        None,
        "replacement still inside its window"
    );
    input.position.quantity_changed_at_us = input.now_us - POLICY.confirmation_deadline_us - 1;
    assert_eq!(
        reason(&input),
        Some((SAFETY_EXIT, ActionReason::ProtectionNotConfirmed))
    );
}

#[test]
fn liquidation_distance_below_floor_reduces_or_exits() {
    let mut input = healthy();
    input.liquidation_distance_bps = Some(80.0); // exactly 5 x 16: allowed
    assert_eq!(assess_tier0(&input, &POLICY), None);
    input.liquidation_distance_bps = Some(79.99);
    assert_eq!(
        reason(&input),
        Some((SAFETY_EXIT, ActionReason::LiquidationDistanceBelowFloor))
    );
    let reduce = Tier0Policy {
        liquidation_response: LiquidationResponse::Reduce { fraction: 0.5 },
        ..POLICY
    };
    let decision = assess_tier0(&input, &reduce).unwrap();
    assert_eq!(decision.kind, ActionKind::SafetyReduce { fraction: 0.5 });
    assert_eq!(decision.urgency, ActionUrgency::Immediate);
}

#[test]
fn venue_lost_without_protection_exits_when_route_returns() {
    let mut input = blind(healthy());
    input.protection = S::Pending {
        requested_at_us: input.now_us - 10,
    }; // inside the window
    assert_eq!(
        reason(&input),
        Some((SAFETY_EXIT, ActionReason::VenueLostWithoutProtection))
    );
    input.venue_connected = true; // only the local view is lost: wait for the acknowledgement
    assert_eq!(assess_tier0(&input, &POLICY), None);
}

#[test]
fn kill_switch_exit_only_exits_open_position() {
    for switch in [KillSwitch::ExitOnly, KillSwitch::HaltAll] {
        let mut input = healthy();
        input.kill_switch = switch;
        assert_eq!(
            reason(&input),
            Some((SAFETY_EXIT, ActionReason::KillSwitch))
        );
    }
    let mut input = healthy();
    input.kill_switch = KillSwitch::BlockEntries;
    assert_eq!(
        assess_tier0(&input, &POLICY),
        None,
        "blocking entries never touches a position"
    );
}

#[test]
fn simulated_trigger_price_crossing_the_stop_closes_by_stop() {
    let mut input = healthy();
    input.trigger_price = Some(99_840.0);
    assert_eq!(
        reason(&input),
        Some((ActionKind::Exit, ActionReason::StopTriggered))
    );
    input.trigger_price = Some(99_840.01);
    assert_eq!(assess_tier0(&input, &POLICY), None);
    // Short: the stop is above the entry.
    input.position.side = TradeSide::Short;
    input.protection = S::Confirmed {
        trigger_price: 100_160.0,
        covered_quantity: 0.030,
        trigger_kind: TriggerPriceKind::MarkPrice,
        acknowledged_at_us: OPENED + 100,
    };
    input.trigger_price = Some(100_159.0);
    assert_eq!(assess_tier0(&input, &POLICY), None);
    input.trigger_price = Some(100_160.0);
    assert_eq!(
        reason(&input),
        Some((ActionKind::Exit, ActionReason::StopTriggered))
    );
}

#[test]
fn deadline_reached_closes_by_timeout_policy() {
    let mut input = healthy();
    input.now_us = DEADLINE - 1;
    assert_eq!(assess_tier0(&input, &POLICY), None);
    input.now_us = DEADLINE;
    assert_eq!(
        reason(&input),
        Some((ActionKind::Exit, ActionReason::DeadlineReached))
    );
}

#[test]
fn safety_table_first_matching_row_wins() {
    // Everything wrong at once: rows 1, 2, 3, 4, 6 and 7 all apply.
    let mut input = blind(healthy());
    input.kill_switch = KillSwitch::HaltAll;
    input.protection = S::Rejected;
    input.liquidation_distance_bps = Some(10.0);
    input.now_us = DEADLINE + 1;
    assert_eq!(reason(&input).unwrap().1, ActionReason::KillSwitch);
    input.kill_switch = KillSwitch::Armed;
    assert_eq!(
        reason(&input).unwrap().1,
        ActionReason::ProtectionNotConfirmed
    );
    input.protection = confirmed();
    assert_eq!(
        reason(&input).unwrap().1,
        ActionReason::LiquidationDistanceBelowFloor
    );
    input.liquidation_distance_bps = Some(1_000.0);
    // Operator decision 2026-12-09: holding under protection outranks the deadline.
    assert_eq!(
        reason(&input).unwrap().1,
        ActionReason::DeadlineDeferredUnderProtection
    );
    input.now_us = DEADLINE - 1;
    assert_eq!(reason(&input).unwrap().1, ActionReason::HoldUnderProtection);
    // With observability back, the deadline closes the position.
    input.now_us = DEADLINE + 1;
    input.local_observable = true;
    input.trigger_price = Some(100_010.0);
    assert_eq!(reason(&input).unwrap().1, ActionReason::DeadlineReached);
    // Row 5 outranks row 6.
    let mut stopped = healthy();
    stopped.now_us = DEADLINE + 1;
    stopped.trigger_price = Some(99_000.0);
    assert_eq!(reason(&stopped).unwrap().1, ActionReason::StopTriggered);
}

#[test]
fn safety_exit_is_always_taker() {
    let mut cases = Vec::new();
    let mut kill = healthy();
    kill.kill_switch = KillSwitch::ExitOnly;
    cases.push(kill);
    let mut rejected = healthy();
    rejected.protection = S::Rejected;
    cases.push(rejected);
    let mut liquidation = healthy();
    liquidation.liquidation_distance_bps = Some(1.0);
    cases.push(liquidation);
    let mut stop = healthy();
    stop.trigger_price = Some(1.0);
    cases.push(stop);
    for input in cases {
        assert_eq!(
            assess_tier0(&input, &POLICY).unwrap().urgency,
            ActionUrgency::Immediate
        );
    }
}

#[test]
fn observability_loss_never_exits_a_protected_position() {
    // W1 regression over every combination of the three V1 exit causes.
    for mask in 1u8..8 {
        let mut input = healthy();
        input.venue_connected = mask & 1 == 0;
        input.local_observable = mask & 2 == 0 && mask & 4 == 0;
        if !input.local_observable {
            input.trigger_price = None;
        }
        let kind = assess_tier0(&input, &POLICY).map(|d| d.kind);
        assert!(
            matches!(kind, None | Some(ActionKind::HoldUnderProtection)),
            "mask {mask}: {kind:?}"
        );
    }
}

#[test]
fn unknown_liquidation_distance_is_not_a_reason_to_exit() {
    let mut input = healthy();
    input.liquidation_distance_bps = None;
    assert_eq!(assess_tier0(&input, &POLICY), None);
}

#[test]
fn deadline_while_blind_and_protected_defers_the_timeout_close() {
    let mut input = blind(healthy());
    for late_us in [0, 1, 60_000_000, 3_600_000_000] {
        input.now_us = DEADLINE + late_us;
        let decision = assess_tier0(&input, &POLICY).unwrap();
        assert_eq!(decision.kind, ActionKind::HoldUnderProtection);
        assert_eq!(
            decision.reason,
            ActionReason::DeadlineDeferredUnderProtection
        );
        assert_eq!(decision.urgency, ActionUrgency::None);
        assert!(decision.blocks_new_entries);
    }
}

#[test]
fn deadline_while_blind_without_confirmed_protection_still_acts() {
    // Only a confirmed stop earns the deferral.
    let mut input = healthy();
    input.local_observable = false;
    input.trigger_price = None;
    input.protection = S::Pending {
        requested_at_us: DEADLINE,
    };
    input.now_us = DEADLINE + 1;
    assert_eq!(reason(&input).unwrap().1, ActionReason::DeadlineReached);
}

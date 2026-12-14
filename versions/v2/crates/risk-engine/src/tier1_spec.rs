#![cfg(test)]
use crate::{
    Advantage, ExtensionPolicy, Tier1Input, Tier1Policy, Tier1State, Tier1Validity, assess_tier1,
};
use v2_risk_contracts::{ActionKind, ActionReason, ActionUrgency, PositionSnapshot, TradeSide};

const SECOND: u64 = 1_000_000;
const OPENED: u64 = 1_000 * SECOND;
const HORIZON: u64 = 600 * SECOND;

fn policy() -> Tier1Policy {
    Tier1Policy {
        min_hold_us: 30 * SECOND,
        materiality_exit_bps: 2.0,
        materiality_reduce_bps: 0.5,
        uncertainty_multiple: 1.0,
        persistence_evals: 3,
        reduce_fraction: 0.5,
        ratchet_trigger_fraction: Some(0.7),
        extension: Some(ExtensionPolicy {
            approach_fraction: 0.9,
            partial_fraction: 0.5,
            min_advantage_bps: 1.0,
            max_renewals: 1,
            max_total_holding_us: 1_800 * SECOND,
            renew_window_us: 5 * SECOND,
        }),
        horizon_us: HORIZON,
        decision_ttl_us: 5 * SECOND,
    }
}

fn valid() -> Tier1Validity {
    Tier1Validity {
        warmed: true,
        book_fresh: true,
        protection_confirmed: true,
        within_latency: true,
        outlook_admitted: true,
        costs_known: true,
        extension_data_ok: true,
    }
}

fn input(elapsed_s: u64) -> Tier1Input {
    Tier1Input {
        now_us: OPENED + elapsed_s * SECOND,
        position: PositionSnapshot {
            side: TradeSide::Long,
            quantity: 0.05,
            entry_price: 50_000.0,
            stop_distance_bps: 40.0,
            opened_at_us: OPENED,
            quantity_changed_at_us: OPENED,
            deadline_at_us: OPENED + HORIZON,
        },
        validity: valid(),
        favorable_bps: 5.0,
        target_distance_bps: 60.0,
        stop_locks_breakeven: false,
        breakeven_price: Some(50_040.0),
        reduced: false,
        partial_taken: false,
        renewals_used: 0,
        advantage: Some(Advantage {
            advantage_bps: 3.0,
            error_bps: 1.0,
        }),
        extension_advantage: None,
        renewal_admitted: false,
    }
}

fn losing(advantage_bps: f64) -> Option<Advantage> {
    Some(Advantage {
        advantage_bps,
        error_bps: 1.0,
    })
}

/// Evaluates the same input `times` cadences in a row; returns the last.
fn repeat(input: &Tier1Input, times: u8) -> (ActionKind, ActionReason) {
    let mut state = Tier1State::default();
    let mut last = assess_tier1(input, &policy(), &mut state);
    for _ in 1..times {
        last = assess_tier1(input, &policy(), &mut state);
    }
    (last.kind, last.reason)
}

#[test]
fn a_position_worth_keeping_is_held() {
    let decision = assess_tier1(&input(100), &policy(), &mut Tier1State::default());
    assert_eq!(decision.kind, ActionKind::Hold);
    assert_eq!(decision.reason, ActionReason::NoEconomicAction);
    assert_eq!(decision.urgency, ActionUrgency::None);
    assert_eq!(decision.expires_at_us, decision.assessed_at_us + 5 * SECOND);
}

#[test]
fn a_materially_negative_advantage_exits_only_after_it_persists() {
    let mut losing_input = input(100);
    // Leaving beats staying by 4 bps; minus one error it is 3, above 2.
    losing_input.advantage = losing(-4.0);
    assert_eq!(repeat(&losing_input, 2).0, ActionKind::Hold);
    let (kind, reason) = repeat(&losing_input, 3);
    assert_eq!(kind, ActionKind::Exit);
    assert_eq!(reason, ActionReason::RemainingUtilityNegative);
    let mut state = Tier1State::default();
    let p = policy();
    assess_tier1(&losing_input, &p, &mut state);
    assess_tier1(&losing_input, &p, &mut state);
    // One good evaluation breaks the streak: noise does not accumulate.
    assess_tier1(&input(100), &p, &mut state);
    let after = assess_tier1(&losing_input, &p, &mut state);
    assert_eq!(after.kind, ActionKind::Hold);
}

#[test]
fn an_exit_is_routed_not_immediate() {
    let mut losing_input = input(100);
    losing_input.advantage = losing(-10.0);
    let mut state = Tier1State::default();
    let p = policy();
    assess_tier1(&losing_input, &p, &mut state);
    assess_tier1(&losing_input, &p, &mut state);
    let decision = assess_tier1(&losing_input, &p, &mut state);
    assert_eq!(decision.urgency, ActionUrgency::Routed);
}

#[test]
fn a_mildly_negative_advantage_reduces_once() {
    let mut weak = input(100);
    // Shortfall 1.2 - 1 x 0.5 error = 0.7: above 0.5, below 2.
    weak.advantage = Some(Advantage {
        advantage_bps: -1.2,
        error_bps: 0.5,
    });
    let (kind, reason) = repeat(&weak, 3);
    assert_eq!(kind, ActionKind::Reduce { fraction: 0.5 });
    assert_eq!(reason, ActionReason::RemainingUtilityWeak);
    weak.reduced = true;
    assert_eq!(repeat(&weak, 5).0, ActionKind::Hold);
}

#[test]
fn the_error_of_the_advantage_is_discounted_before_acting() {
    let mut uncertain = input(100);
    uncertain.advantage = Some(Advantage {
        advantage_bps: -4.0,
        error_bps: 3.8,
    });
    assert_eq!(repeat(&uncertain, 5).0, ActionKind::Hold);
    uncertain.advantage = Some(Advantage {
        advantage_bps: -50.0,
        error_bps: f64::INFINITY,
    });
    assert_eq!(repeat(&uncertain, 5).0, ActionKind::Hold);
}

#[test]
fn nothing_economic_happens_before_the_minimum_hold() {
    let mut early = input(10);
    early.advantage = losing(-20.0);
    assert_eq!(repeat(&early, 5).0, ActionKind::Hold);
}

#[test]
fn any_invalid_core_input_holds_and_forgets_the_streak() {
    let invalidate: [fn(&mut Tier1Validity); 4] = [
        |v| v.warmed = false,
        |v| v.book_fresh = false,
        |v| v.protection_confirmed = false,
        |v| v.within_latency = false,
    ];
    for edit in invalidate {
        let mut blind = input(100);
        blind.advantage = losing(-20.0);
        blind.favorable_bps = 59.0;
        edit(&mut blind.validity);
        let (kind, reason) = repeat(&blind, 5);
        assert_eq!(kind, ActionKind::Hold);
        assert_eq!(reason, ActionReason::Tier1InputsInvalid);
    }
    let mut state = Tier1State::default();
    let p = policy();
    let mut losing_input = input(100);
    losing_input.advantage = losing(-20.0);
    assess_tier1(&losing_input, &p, &mut state);
    assess_tier1(&losing_input, &p, &mut state);
    let mut blind = losing_input;
    blind.validity.book_fresh = false;
    assess_tier1(&blind, &p, &mut state);
    assert_eq!(
        assess_tier1(&losing_input, &p, &mut state).kind,
        ActionKind::Hold
    );
}

#[test]
fn without_an_admitted_outlook_only_the_ratchet_may_act() {
    for edit in [
        (|v: &mut Tier1Validity| v.outlook_admitted = false) as fn(&mut Tier1Validity),
        |v| v.costs_known = false,
    ] {
        let mut unadmitted = input(100);
        unadmitted.advantage = losing(-20.0);
        edit(&mut unadmitted.validity);
        let (kind, reason) = repeat(&unadmitted, 5);
        assert_eq!(kind, ActionKind::Hold);
        assert_eq!(reason, ActionReason::Tier1InputsInvalid);
        unadmitted.favorable_bps = 45.0;
        let (kind, reason) = repeat(&unadmitted, 1);
        assert_eq!(kind, ActionKind::MoveProtection { price: 50_040.0 });
        assert_eq!(reason, ActionReason::ProfitRatchet);
    }
}

#[test]
fn the_ratchet_locks_break_even_once_and_can_be_switched_off() {
    let mut run = input(100);
    run.favorable_bps = 42.0;
    assert_eq!(repeat(&run, 1).1, ActionReason::ProfitRatchet);
    run.favorable_bps = 41.9;
    assert_eq!(repeat(&run, 1).0, ActionKind::Hold);
    run.favorable_bps = 50.0;
    run.stop_locks_breakeven = true;
    assert_eq!(repeat(&run, 1).0, ActionKind::Hold);
    run.stop_locks_breakeven = false;
    run.breakeven_price = None;
    assert_eq!(repeat(&run, 1).0, ActionKind::Hold);
    run.breakeven_price = Some(50_040.0);
    let mut off = policy();
    off.ratchet_trigger_fraction = None;
    let decision = assess_tier1(&run, &off, &mut Tier1State::default());
    assert_eq!(decision.kind, ActionKind::Hold);
}

fn approaching() -> Tier1Input {
    let mut near = input(300);
    near.favorable_bps = 55.0;
    near.extension_advantage = Some(Advantage {
        advantage_bps: 4.0,
        error_bps: 1.0,
    });
    near
}

#[test]
fn extending_locks_break_even_first_and_only_then_takes_the_partial() {
    let mut off = policy();
    off.ratchet_trigger_fraction = None;
    let mut near = approaching();
    let first = assess_tier1(&near, &off, &mut Tier1State::default());
    assert_eq!(first.kind, ActionKind::MoveProtection { price: 50_040.0 });
    assert_eq!(first.reason, ActionReason::ExtendBeyondTarget);
    near.stop_locks_breakeven = true;
    let second = assess_tier1(&near, &off, &mut Tier1State::default());
    assert_eq!(second.kind, ActionKind::TakePartialProfit { fraction: 0.5 });
    assert_eq!(second.reason, ActionReason::ExtendBeyondTarget);
    near.partial_taken = true;
    let third = assess_tier1(&near, &off, &mut Tier1State::default());
    assert_eq!(third.kind, ActionKind::Hold);
}

#[test]
fn extension_needs_its_data_its_advantage_and_its_switch() {
    let mut off = policy();
    off.ratchet_trigger_fraction = None;
    let hold = |input: &Tier1Input, policy: &Tier1Policy| {
        assess_tier1(input, policy, &mut Tier1State::default()).kind == ActionKind::Hold
    };
    let mut near = approaching();
    near.validity.extension_data_ok = false;
    assert!(hold(&near, &off));
    let mut near = approaching();
    near.validity.outlook_admitted = false;
    assert!(hold(&near, &off));
    let mut near = approaching();
    near.extension_advantage = Some(Advantage {
        advantage_bps: 1.5,
        error_bps: 1.0,
    });
    assert!(hold(&near, &off));
    let mut near = approaching();
    near.favorable_bps = 53.0;
    assert!(hold(&near, &off));
    off.extension = None;
    assert!(hold(&approaching(), &off));
}

fn expiring() -> Tier1Input {
    let mut late = input(597);
    late.stop_locks_breakeven = true;
    late.renewal_admitted = true;
    late
}

#[test]
fn the_deadline_is_renewed_only_as_a_new_admission_with_the_stop_in_profit() {
    let p = policy();
    let decide = |input: &Tier1Input| assess_tier1(input, &p, &mut Tier1State::default());
    let renewed = decide(&expiring());
    let deadline_at_us = OPENED + 2 * HORIZON;
    assert_eq!(renewed.kind, ActionKind::RenewDeadline { deadline_at_us });
    assert_eq!(renewed.reason, ActionReason::DeadlineRenewed);
    let mut refused = expiring();
    refused.renewal_admitted = false;
    assert_eq!(decide(&refused).kind, ActionKind::Hold);
    let mut exposed = expiring();
    exposed.stop_locks_breakeven = false;
    assert_eq!(decide(&exposed).kind, ActionKind::Hold);
    let mut spent = expiring();
    spent.renewals_used = 1;
    assert_eq!(decide(&spent).kind, ActionKind::Hold);
    let mut early = expiring();
    early.now_us = OPENED + 500 * SECOND;
    assert_eq!(decide(&early).kind, ActionKind::Hold);
    let mut blind = expiring();
    blind.validity.book_fresh = false;
    assert_eq!(decide(&blind).kind, ActionKind::Hold);
}

#[test]
fn a_renewal_never_exceeds_the_total_holding_cap() {
    let mut capped = policy();
    if let Some(extension) = capped.extension.as_mut() {
        extension.max_total_holding_us = 900 * SECOND;
    }
    let decision = assess_tier1(&expiring(), &capped, &mut Tier1State::default());
    assert_eq!(decision.kind, ActionKind::Hold);
}

#[test]
fn no_decision_ever_widens_the_stop_or_adds_size() {
    // Every reachable action is in the risk-reducing vocabulary.
    let mut seen = Vec::new();
    for favorable in [-30.0, 5.0, 45.0, 55.0] {
        for advantage in [-20.0, -1.2, 3.0] {
            for locked in [false, true] {
                let mut case = approaching();
                case.favorable_bps = favorable;
                case.advantage = losing(advantage);
                case.stop_locks_breakeven = locked;
                seen.push(repeat(&case, 3).0);
            }
        }
    }
    assert!(seen.iter().all(|kind| matches!(
        kind,
        ActionKind::Hold
            | ActionKind::Exit
            | ActionKind::Reduce { .. }
            | ActionKind::TakePartialProfit { .. }
            | ActionKind::MoveProtection { price: 50_040.0 }
    )));
}

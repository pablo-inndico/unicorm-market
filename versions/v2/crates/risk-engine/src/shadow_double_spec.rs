#![cfg(test)]
//! Minimal Shadow protective-order double with fault injection (decision D8).
//! Test-only: the real Shadow adapter belongs to V2-8.
use crate::{LiquidationResponse, ProtectionBook, Tier0Input, Tier0Policy, assess_tier0};
use v2_risk_contracts::{
    ActionKind, ActionReason, PositionSnapshot, ProtectionEvent as E, Tier0Decision, TradeSide,
    TriggerPriceKind,
};
use v2_runtime_core::KillSwitch;

#[derive(Clone, Copy)]
enum Fault {
    None,
    Reject,
    Silence,
    LateAck { delay_us: u64 },
}

struct ShadowVenue {
    fault: Fault,
    ack_latency_us: u64,
    ack_timeout_us: u64,
    pending: Option<(u64, f64, f64)>,
    resting_trigger: Option<f64>,
}

impl ShadowVenue {
    fn new(fault: Fault) -> Self {
        Self {
            fault,
            ack_latency_us: 150_000,
            ack_timeout_us: 1_000_000,
            pending: None,
            resting_trigger: None,
        }
    }
    fn place(&mut self, now_us: u64, trigger: f64, quantity: f64) -> E {
        self.pending = Some((now_us, trigger, quantity));
        E::Requested { at_us: now_us }
    }
    /// Venue facts due at `now_us`.
    fn poll(&mut self, now_us: u64) -> Option<E> {
        let (requested, trigger, quantity) = self.pending?;
        let elapsed = now_us - requested;
        let ack = |at_us| E::Acknowledged {
            trigger_price: trigger,
            covered_quantity: quantity,
            trigger_kind: TriggerPriceKind::MarkPrice,
            at_us,
        };
        let event = match self.fault {
            Fault::None if elapsed >= self.ack_latency_us => ack(now_us),
            Fault::LateAck { delay_us } if elapsed >= delay_us => ack(now_us),
            Fault::Reject if elapsed >= self.ack_latency_us => E::Rejected,
            Fault::Silence if elapsed >= self.ack_timeout_us => {
                E::AcknowledgementTimedOut { at_us: now_us }
            }
            _ => return None,
        };
        self.pending = None;
        if matches!(event, E::Acknowledged { .. }) {
            self.resting_trigger = Some(trigger);
        }
        Some(event)
    }
    /// A market stop fills at the observed price, not at its trigger.
    fn stop_fill_price(&self, mark: f64) -> Option<f64> {
        self.resting_trigger
            .filter(|trigger| mark <= *trigger)
            .map(|_| mark)
    }
}

const POLICY: Tier0Policy = Tier0Policy {
    confirmation_deadline_us: 2_000_000,
    liquidation_floor_multiple: 5.0,
    liquidation_response: LiquidationResponse::Exit,
};
const STEP_US: u64 = 100_000;
const OPENED: u64 = 1_000_000;

struct Run {
    first: Option<(u64, Tier0Decision)>,
    book: ProtectionBook,
    venue: ShadowVenue,
}

/// Opens a long at `OPENED`, places the stop and steps a fixed clock.
fn run(
    fault: Fault,
    steps: u64,
    observable: impl Fn(u64) -> bool,
    mark: impl Fn(u64) -> f64,
) -> Run {
    let mut venue = ShadowVenue::new(fault);
    let mut book = ProtectionBook::new();
    book.apply(venue.place(OPENED, 99_840.0, 0.030)).unwrap();
    let mut first = None;
    for step in 0..=steps {
        let now_us = OPENED + step * STEP_US;
        if let Some(event) = venue.poll(now_us) {
            let _ = book.apply(event);
        }
        let visible = observable(now_us);
        let input = Tier0Input {
            now_us,
            kill_switch: KillSwitch::Armed,
            position: PositionSnapshot {
                side: TradeSide::Long,
                quantity: 0.030,
                entry_price: 100_000.0,
                stop_distance_bps: 16.0,
                opened_at_us: OPENED,
                quantity_changed_at_us: OPENED,
                deadline_at_us: OPENED + 600_000_000,
            },
            protection: book.effective(),
            venue_connected: true,
            local_observable: visible,
            trigger_price: visible.then(|| mark(now_us)),
            liquidation_distance_bps: Some(1_000.0),
        };
        if let Some(decision) = assess_tier0(&input, &POLICY) {
            if decision.kind != ActionKind::HoldUnderProtection || first.is_none() {
                let exits = decision.kind != ActionKind::HoldUnderProtection;
                first = first.filter(|_| !exits).or(Some((now_us, decision)));
                if exits {
                    break;
                }
            }
        }
    }
    Run { first, book, venue }
}

#[test]
fn acknowledged_stop_produces_no_safety_action() {
    let outcome = run(Fault::None, 100, |_| true, |_| 100_020.0);
    assert_eq!(outcome.first, None);
}

#[test]
fn rejected_stop_exits_as_soon_as_the_rejection_arrives() {
    let (at_us, decision) = run(Fault::Reject, 100, |_| true, |_| 100_020.0)
        .first
        .unwrap();
    assert_eq!(
        (decision.kind, decision.reason),
        (ActionKind::SafetyExit, ActionReason::ProtectionNotConfirmed)
    );
    assert_eq!(
        at_us,
        OPENED + 200_000,
        "first step at or after the 150 ms rejection"
    );
}

#[test]
fn silent_venue_exits_once_the_position_was_unprotected_past_the_deadline() {
    let (at_us, decision) = run(Fault::Silence, 100, |_| true, |_| 100_020.0)
        .first
        .unwrap();
    assert_eq!(decision.reason, ActionReason::ProtectionNotConfirmed);
    // Unprotected time counts from the request, not from the venue timeout.
    assert_eq!(at_us, OPENED + POLICY.confirmation_deadline_us + STEP_US);
}

#[test]
fn late_acknowledgement_does_not_undo_the_safety_exit() {
    let outcome = run(
        Fault::LateAck {
            delay_us: 2_500_000,
        },
        100,
        |_| true,
        |_| 100_020.0,
    );
    let (at_us, decision) = outcome.first.unwrap();
    assert_eq!(decision.kind, ActionKind::SafetyExit);
    assert!(
        at_us < OPENED + 2_500_000,
        "the exit precedes the late acknowledgement"
    );
}

#[test]
fn blind_window_with_acknowledged_stop_only_holds() {
    let blind = |now_us: u64| !(OPENED + 1_000_000..OPENED + 61_000_000).contains(&now_us);
    let outcome = run(Fault::None, 700, blind, |_| 100_020.0);
    let (at_us, decision) = outcome.first.unwrap();
    assert_eq!(decision.kind, ActionKind::HoldUnderProtection);
    assert_eq!(at_us, OPENED + 1_000_000);
}

#[test]
fn gapped_stop_fills_at_the_observed_price_not_at_the_trigger() {
    // The mark jumps from above the stop to 30 bps below it in one step.
    let mark = |now_us: u64| {
        if now_us < OPENED + 3_000_000 {
            100_020.0
        } else {
            99_540.0
        }
    };
    let outcome = run(Fault::None, 100, |_| true, mark);
    let (at_us, decision) = outcome.first.unwrap();
    assert_eq!(
        (decision.kind, decision.reason),
        (ActionKind::Exit, ActionReason::StopTriggered)
    );
    assert_eq!(at_us, OPENED + 3_000_000);
    let fill = outcome.venue.stop_fill_price(99_540.0).unwrap();
    let slippage_bps = (99_840.0 - fill) / 99_840.0 * 10_000.0;
    assert!(
        slippage_bps > 30.0,
        "open risk RA1: realized loss exceeds the plan, {slippage_bps}"
    );
    let _ = outcome.book;
}

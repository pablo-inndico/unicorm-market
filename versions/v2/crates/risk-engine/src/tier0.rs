//! Position Risk tier 0: the safety table (doc 04, section 3.2).
//!
//! Hypothesis and rationale: V1 exited on every observability failure and lost
//! on all four documented Shadow exits. With a confirmed venue-resident stop
//! the loss is already bounded, so "cannot see" means hold, not sell.
use crate::is_confirmed_for;
use v2_risk_contracts::{
    ActionKind, ActionReason, ActionUrgency, PositionSnapshot, ProtectionState, Tier0Decision,
    TradeSide,
};
use v2_runtime_core::{
    BasisPoints, DurationMicros, Fraction, KillSwitch, PriceQuotePerBase, UnixMicros,
};

/// What to do when the liquidation distance falls below its floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LiquidationResponse {
    Reduce { fraction: Fraction },
    Exit,
}

/// Versioned supervision parameters of the safety tier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tier0Policy {
    /// Longest time a position may stay without confirmed protection.
    pub confirmation_deadline_us: DurationMicros,
    /// Liquidation must stay at least this many stop distances away.
    pub liquidation_floor_multiple: f64,
    pub liquidation_response: LiquidationResponse,
}

/// Everything tier 0 reads. It never reads analysis, storage or the console.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tier0Input {
    pub now_us: UnixMicros,
    pub kill_switch: KillSwitch,
    pub position: PositionSnapshot,
    pub protection: ProtectionState,
    pub venue_connected: bool,
    /// False on stale data, invalid book or a dropped local socket.
    pub local_observable: bool,
    /// Simulated trigger-price stream of the stop; absent when not observable.
    pub trigger_price: Option<PriceQuotePerBase>,
    pub liquidation_distance_bps: Option<BasisPoints>,
}

/// Evaluates the safety table top-down; the first matching row wins.
/// `None` means no safety action: the economic tier may decide.
/// Pure, synchronous and allocation-free.
pub fn assess_tier0(input: &Tier0Input, policy: &Tier0Policy) -> Option<Tier0Decision> {
    let position = &input.position;
    let confirmed = is_confirmed_for(&input.protection, position.quantity);
    let act = |kind, reason, urgency, holds: bool| {
        Some(Tier0Decision {
            kind,
            reason,
            urgency,
            blocks_new_entries: holds,
            suspends_economic_tier: holds,
            assessed_at_us: input.now_us,
        })
    };
    let exit = |reason| {
        act(
            ActionKind::SafetyExit,
            reason,
            ActionUrgency::Immediate,
            true,
        )
    };
    // Row 1: operator kill switch.
    if matches!(
        input.kill_switch,
        KillSwitch::HaltAll | KillSwitch::ExitOnly
    ) {
        return exit(ActionReason::KillSwitch);
    }
    // Row 2: protection rejected, or unconfirmed beyond the confirmation window.
    let unconfirmed_since = match input.protection {
        ProtectionState::Rejected => Some(0),
        ProtectionState::NotPlaced => Some(position.opened_at_us),
        ProtectionState::Pending { requested_at_us } => Some(requested_at_us),
        ProtectionState::Unknown { since_us } => Some(since_us),
        ProtectionState::Confirmed { .. } if !confirmed => Some(position.quantity_changed_at_us),
        ProtectionState::Confirmed { .. } | ProtectionState::Triggered => None,
    };
    let rejected = input.protection == ProtectionState::Rejected;
    if let Some(since_us) = unconfirmed_since {
        if rejected || input.now_us.saturating_sub(since_us) > policy.confirmation_deadline_us {
            return exit(ActionReason::ProtectionNotConfirmed);
        }
    }
    // Row 3: liquidation closer than the floor. An unknown distance is not a
    // reason to exit; it blocks entries on the entry side.
    let floor_bps = policy.liquidation_floor_multiple * position.stop_distance_bps;
    if input
        .liquidation_distance_bps
        .is_some_and(|d| d < floor_bps)
    {
        return match policy.liquidation_response {
            LiquidationResponse::Exit => exit(ActionReason::LiquidationDistanceBelowFloor),
            LiquidationResponse::Reduce { fraction } => act(
                ActionKind::SafetyReduce { fraction },
                ActionReason::LiquidationDistanceBelowFloor,
                ActionUrgency::Immediate,
                true,
            ),
        };
    }
    // Row 4: venue unreachable while the stop is not confirmed.
    if !input.venue_connected && unconfirmed_since.is_some() {
        return exit(ActionReason::VenueLostWithoutProtection);
    }
    // Row 5: the simulated trigger price crosses the confirmed stop.
    if let (ProtectionState::Confirmed { trigger_price, .. }, Some(price)) =
        (input.protection, input.trigger_price)
    {
        let crossed = match position.side {
            TradeSide::Long => price <= trigger_price,
            TradeSide::Short => price >= trigger_price,
        };
        if crossed {
            return act(
                ActionKind::Exit,
                ActionReason::StopTriggered,
                ActionUrgency::Immediate,
                false,
            );
        }
    }
    let deadline_reached = input.now_us >= position.deadline_at_us;
    // Row 6: cannot see locally, but the venue holds a confirmed stop. This
    // outranks the deadline (operator decision 2026-12-09): the timeout close
    // waits for observability and the excess time is reported by its reason.
    if !input.local_observable && confirmed {
        let reason = if deadline_reached {
            ActionReason::DeadlineDeferredUnderProtection
        } else {
            ActionReason::HoldUnderProtection
        };
        return act(
            ActionKind::HoldUnderProtection,
            reason,
            ActionUrgency::None,
            true,
        );
    }
    // Row 7: operation horizon reached.
    if deadline_reached {
        return act(
            ActionKind::Exit,
            ActionReason::DeadlineReached,
            ActionUrgency::Immediate,
            false,
        );
    }
    None
}

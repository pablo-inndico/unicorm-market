//! Position Risk tier 1: the economic decision table (doc 04, sections 4-6,
//! as amended by the dynamic-exit review of 2026-12-10).
//!
//! Hypothesis and rationale: holding to the target, the stop or the
//! deadline ignores what happened since the entry. Comparing the expected
//! value of staying with the value of leaving now lets a position end
//! early when the remaining risk is not paid for, lock a favourable run,
//! or stay longer when staying is still worth it. V1 let seconds-scale
//! flow end minutes-scale trades through hand-weighted scores; here the
//! only inputs are an advantage computed by Economics from an admitted,
//! measured outlook and typed validity facts, behind a materiality band,
//! an error discount, a persistence count and a minimum holding time.
//!
//! Invariants, each tested: tier 1 is only read when tier 0 ordered
//! nothing; without valid inputs it holds; no action widens the stop, adds
//! size or raises the planned worst loss; staying beyond the target or the
//! deadline requires the stop already locked at break-even or better.
use v2_risk_contracts::{ActionKind, ActionReason, ActionUrgency, PositionSnapshot, Tier1Decision};
use v2_runtime_core::{BasisPoints, DurationMicros, Fraction, PriceQuotePerBase, UnixMicros};

/// Limits of staying beyond the target or the deadline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtensionPolicy {
    /// Share of the target distance where the decision is taken.
    pub approach_fraction: f64,
    pub partial_fraction: Fraction,
    /// Advantage of extending, beyond its error, that is required.
    pub min_advantage_bps: BasisPoints,
    pub max_renewals: u8,
    /// Longest total holding time, renewals included.
    pub max_total_holding_us: DurationMicros,
    /// How close to the deadline a renewal is considered.
    pub renew_window_us: DurationMicros,
}

/// Versioned supervision profile of the economic tier, built by the
/// composition from the operation settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tier1Policy {
    pub min_hold_us: DurationMicros,
    pub materiality_exit_bps: BasisPoints,
    pub materiality_reduce_bps: BasisPoints,
    /// Standard errors of the advantage discounted before acting.
    pub uncertainty_multiple: f64,
    /// Consecutive evaluations that must agree.
    pub persistence_evals: u8,
    pub reduce_fraction: Fraction,
    /// `None` disables the ratchet.
    pub ratchet_trigger_fraction: Option<f64>,
    /// `None` disables extension and renewal.
    pub extension: Option<ExtensionPolicy>,
    pub horizon_us: DurationMicros,
    /// A decision not executed within this time is discarded.
    pub decision_ttl_us: DurationMicros,
}

/// Advantage of staying (or of extending) with its standard error, in
/// basis points. Computed by Economics; Risk never recomputes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advantage {
    pub advantage_bps: BasisPoints,
    pub error_bps: BasisPoints,
}

/// Typed validity facts. The composition states them; Risk only reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tier1Validity {
    /// Every piece the decision rests on has its history.
    pub warmed: bool,
    /// Valid two-sided book within the staleness limit.
    pub book_fresh: bool,
    /// Protective stop confirmed for the whole open quantity.
    pub protection_confirmed: bool,
    /// The evaluation arrived within its lane budget.
    pub within_latency: bool,
    /// The outlook is admitted, fresh and supported by enough samples.
    pub outlook_admitted: bool,
    /// Every exit-route cost was priced on the current book.
    pub costs_known: bool,
    /// Stricter facts required to stay beyond the target or the deadline.
    pub extension_data_ok: bool,
}

/// Everything tier 1 reads about one open position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tier1Input {
    pub now_us: UnixMicros,
    pub position: PositionSnapshot,
    pub validity: Tier1Validity,
    /// Signed return since entry at the reference price.
    pub favorable_bps: BasisPoints,
    pub target_distance_bps: BasisPoints,
    /// The stop already sits at break-even plus costs or better.
    pub stop_locks_breakeven: bool,
    /// Break-even plus costs of the open quantity, when it can be priced.
    pub breakeven_price: Option<PriceQuotePerBase>,
    pub reduced: bool,
    pub partial_taken: bool,
    pub renewals_used: u8,
    /// Staying under the current barriers against leaving now.
    pub advantage: Option<Advantage>,
    /// Staying beyond the target against closing at it.
    pub extension_advantage: Option<Advantage>,
    /// Entry Risk admits the position as a new candidate right now.
    pub renewal_admitted: bool,
}

/// Persistence counters of one position. Reset by any invalid input.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Tier1State {
    exit_streak: u8,
    reduce_streak: u8,
}

/// Evaluates the economic table top-down; the first matching row wins.
/// Pure, synchronous and allocation-free.
pub fn assess_tier1(
    input: &Tier1Input,
    policy: &Tier1Policy,
    state: &mut Tier1State,
) -> Tier1Decision {
    let decide = |kind, reason, urgency| Tier1Decision {
        kind,
        reason,
        urgency,
        assessed_at_us: input.now_us,
        expires_at_us: input.now_us.saturating_add(policy.decision_ttl_us),
    };
    let hold = |reason| decide(ActionKind::Hold, reason, ActionUrgency::None);
    let v = &input.validity;
    // Row 1: cannot see, not protected, late or not warmed up: hold. The
    // static target, stop and deadline stay in charge.
    if !(v.warmed && v.book_fresh && v.protection_confirmed && v.within_latency) {
        *state = Tier1State::default();
        return hold(ActionReason::Tier1InputsInvalid);
    }
    let outlook_valid = v.outlook_admitted && v.costs_known;
    let held_us = input.now_us.saturating_sub(input.position.opened_at_us);
    let beyond_error = |a: &Advantage| a.advantage_bps - policy.uncertainty_multiple * a.error_bps;
    // Rows 2 and 3: leaving now beats staying, beyond the error, for
    // `persistence_evals` evaluations in a row.
    match input.advantage.filter(|_| outlook_valid) {
        Some(advantage) => {
            let shortfall =
                -advantage.advantage_bps - policy.uncertainty_multiple * advantage.error_bps;
            let count = |streak: u8, limit: f64| match shortfall > limit {
                true => streak.saturating_add(1),
                false => 0,
            };
            state.exit_streak = count(state.exit_streak, policy.materiality_exit_bps);
            state.reduce_streak = count(state.reduce_streak, policy.materiality_reduce_bps);
        }
        None => *state = Tier1State::default(),
    }
    if held_us >= policy.min_hold_us {
        if state.exit_streak >= policy.persistence_evals {
            return decide(
                ActionKind::Exit,
                ActionReason::RemainingUtilityNegative,
                ActionUrgency::Routed,
            );
        }
        if state.reduce_streak >= policy.persistence_evals && !input.reduced {
            return decide(
                ActionKind::Reduce {
                    fraction: policy.reduce_fraction,
                },
                ActionReason::RemainingUtilityWeak,
                ActionUrgency::Routed,
            );
        }
    }
    let lock = |reason| {
        input
            .breakeven_price
            .filter(|_| !input.stop_locks_breakeven)
            .map(|price| {
                decide(
                    ActionKind::MoveProtection { price },
                    reason,
                    ActionUrgency::None,
                )
            })
    };
    // Row 4: lock a favourable run. Needs no outlook.
    if let Some(trigger) = policy.ratchet_trigger_fraction {
        if input.favorable_bps >= trigger * input.target_distance_bps {
            if let Some(decision) = lock(ActionReason::ProfitRatchet) {
                return decision;
            }
        }
    }
    if let Some(extension) = policy
        .extension
        .filter(|_| outlook_valid && v.extension_data_ok)
    {
        // Row 5: stay beyond the target. The stop is locked first; the
        // partial is taken only once that lock is confirmed.
        let approaching =
            input.favorable_bps >= extension.approach_fraction * input.target_distance_bps;
        let worth_it = input
            .extension_advantage
            .is_some_and(|a| beyond_error(&a) > extension.min_advantage_bps);
        if approaching && worth_it && !input.partial_taken {
            if let Some(decision) = lock(ActionReason::ExtendBeyondTarget) {
                return decision;
            }
            if input.stop_locks_breakeven {
                return decide(
                    ActionKind::TakePartialProfit {
                        fraction: extension.partial_fraction,
                    },
                    ActionReason::ExtendBeyondTarget,
                    ActionUrgency::Routed,
                );
            }
        }
        // Row 6: one more horizon, as a new admission, never at a loss.
        let deadline = input.position.deadline_at_us;
        let closing =
            input.now_us < deadline && deadline - input.now_us <= extension.renew_window_us;
        let renewed_deadline = deadline.saturating_add(policy.horizon_us);
        let total_us = renewed_deadline.saturating_sub(input.position.opened_at_us);
        if closing
            && input.stop_locks_breakeven
            && input.renewal_admitted
            && input.renewals_used < extension.max_renewals
            && total_us <= extension.max_total_holding_us
        {
            return decide(
                ActionKind::RenewDeadline {
                    deadline_at_us: renewed_deadline,
                },
                ActionReason::DeadlineRenewed,
                ActionUrgency::None,
            );
        }
    }
    match outlook_valid {
        true => hold(ActionReason::NoEconomicAction),
        false => hold(ActionReason::Tier1InputsInvalid),
    }
}

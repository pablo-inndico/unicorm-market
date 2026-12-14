//! Phantom exit policies: what each candidate exit rule would have done
//! with one followed position. Measurement only: a phantom never moves a
//! limit, an order or the acting policy, which stays target, stop and
//! deadline until a policy is accepted (doc 04, section 8, E5).
//!
//! Every policy that decides economically does it through the same
//! `assess_tier1` the runtime will use, with its own switches, so the
//! simulation and the engine share one decision pipeline. Results are in
//! basis points of the entry notional, against the midpoint.
use crate::exit_policy_outlook::{Geometry, advantage};
use crate::{OutlookSource, OutlookView};
use crate::{PathSample, PathTerms, PhantomExit, PhantomResult, PolicyKind, PolicyProfile};
use v2_risk_contracts::{ActionKind, ActionReason, PositionSnapshot};
use v2_risk_engine::{Tier1Input, Tier1State, Tier1Validity, assess_tier1};
use v2_runtime_core::BasisPoints;

/// One policy following one position. `Copy`, fixed size, no allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhantomPolicy {
    kind: PolicyKind,
    open: f64,
    stop_level_bps: f64,
    target_active: bool,
    partial_at_target: Option<f64>,
    trailing: bool,
    reduced: bool,
    best_bps: f64,
    gross_bps: f64,
    exit_costs_bps: f64,
    state: Tier1State,
    closed: bool,
}

impl PhantomPolicy {
    pub fn open(kind: PolicyKind, terms: &PathTerms) -> Self {
        Self {
            kind,
            open: 1.0,
            stop_level_bps: -terms.stop_bps,
            target_active: true,
            partial_at_target: None,
            trailing: kind == PolicyKind::Trailing,
            reduced: false,
            best_bps: 0.0,
            gross_bps: 0.0,
            exit_costs_bps: 0.0,
            state: Tier1State::default(),
            closed: false,
        }
    }
    pub fn kind(&self) -> PolicyKind {
        self.kind
    }
    /// Current stop, as signed return since entry. It never moves down.
    pub fn stop_level_bps(&self) -> BasisPoints {
        self.stop_level_bps
    }
    fn realize(&mut self, fraction: f64, return_bps: f64, cost_bps: f64) {
        self.gross_bps += fraction * return_bps;
        self.exit_costs_bps += fraction * cost_bps;
        self.open -= fraction;
    }
    fn finish(
        &mut self,
        exit: PhantomExit,
        sample: &PathSample,
        (return_bps, cost_bps): (f64, f64),
        terms: &PathTerms,
    ) -> Option<PhantomResult> {
        self.realize(self.open, return_bps, cost_bps);
        self.closed = true;
        Some(PhantomResult {
            exit,
            elapsed_us: sample.elapsed_us,
            gross_bps: self.gross_bps,
            net_bps: self.gross_bps - self.exit_costs_bps - terms.entry_cost_bps,
        })
    }
    /// Advances the phantom by one sample; returns its result when it
    /// closes. An unobservable sample changes nothing: no dynamic decision
    /// is taken blind.
    pub fn step(
        &mut self,
        terms: &PathTerms,
        sample: &PathSample,
        outlooks: &dyn OutlookSource,
        profile: &PolicyProfile,
    ) -> Option<PhantomResult> {
        if self.closed || !sample.observable {
            return None;
        }
        let (r, costs) = (sample.return_bps, sample.costs);
        self.best_bps = self.best_bps.max(r);
        if r <= self.stop_level_bps {
            return self.finish(PhantomExit::Stop, sample, (r, costs.stop_bps), terms);
        }
        if self.target_active && r >= terms.target_bps {
            let at_target = (terms.target_bps, costs.target_bps);
            let Some(fraction) = self.partial_at_target.take() else {
                return self.finish(PhantomExit::Target, sample, at_target, terms);
            };
            self.realize(fraction * self.open, at_target.0, at_target.1);
            self.target_active = false;
            self.trailing = true;
        }
        if sample.elapsed_us >= terms.horizon_us {
            return self.finish(PhantomExit::Deadline, sample, (r, costs.taker_bps), terms);
        }
        if self.trailing {
            let trail = self.best_bps - profile.trail_sigma_multiple * terms.sigma_bps;
            self.stop_level_bps = self.stop_level_bps.max(trail);
        }
        match self.kind {
            PolicyKind::Static | PolicyKind::Trailing => None,
            PolicyKind::ThesisStop => {
                let passed = profile
                    .thesis_horizon_us
                    .is_some_and(|horizon| profile.warmed && sample.elapsed_us >= horizon);
                let reason = PhantomExit::Economic(ActionReason::RemainingUtilityNegative);
                match passed {
                    true => self.finish(reason, sample, (r, costs.taker_bps), terms),
                    false => None,
                }
            }
            _ if !(self.target_active && sample.supervise) => None,
            _ => self.supervise(terms, sample, outlooks, profile),
        }
    }
    fn supervise(
        &mut self,
        terms: &PathTerms,
        sample: &PathSample,
        outlooks: &dyn OutlookSource,
        profile: &PolicyProfile,
    ) -> Option<PhantomResult> {
        let (r, costs, sign) = (sample.return_bps, sample.costs, terms.side.sign());
        let mut policy = profile.tier1;
        let geometry = Geometry {
            stop_level_bps: self.stop_level_bps,
            target_level_bps: terms.target_bps,
            elapsed_us: sample.elapsed_us,
            deadline_us: terms.horizon_us,
            horizon_us: terms.horizon_us,
            sigma_bps: terms.sigma_bps,
        };
        let breakeven_bps = terms.entry_cost_bps + costs.stop_bps;
        let mut view: Option<OutlookView> = None;
        let (mut staying, mut extending) = (None, None);
        if self.kind == PolicyKind::Ratchet {
            policy.extension = None;
        } else {
            policy.ratchet_trigger_fraction = None;
            if self.kind != PolicyKind::Extension {
                policy.extension = None;
            }
            if let Some((position, remaining, ratio)) = geometry.state(r) {
                let seen = match self.kind {
                    PolicyKind::UtilityPrior => outlooks.prior(position, ratio),
                    _ => outlooks.grid(position, remaining, ratio),
                };
                let leave = (r, costs.taker_bps);
                staying = advantage(
                    &seen,
                    &geometry,
                    remaining,
                    leave,
                    &costs,
                    profile.risk_aversion,
                );
                view = Some(seen);
            }
            let near = policy
                .extension
                .is_some_and(|e| r >= e.approach_fraction * terms.target_bps);
            if near && self.partial_at_target.is_none() {
                // Beyond the target: stop locked at break-even, target one
                // more target distance away, against closing at the target.
                let beyond = Geometry {
                    stop_level_bps: breakeven_bps.max(self.stop_level_bps),
                    target_level_bps: 2.0 * terms.target_bps,
                    ..geometry
                };
                if let Some((position, remaining, ratio)) = beyond.state(r) {
                    let seen = outlooks.grid(position, remaining, ratio);
                    let leave = (terms.target_bps, costs.target_bps);
                    extending = advantage(
                        &seen,
                        &beyond,
                        remaining,
                        leave,
                        &costs,
                        profile.risk_aversion,
                    )
                    .filter(|_| seen.admitted);
                }
            }
        }
        let input = Tier1Input {
            now_us: sample.elapsed_us,
            position: PositionSnapshot {
                side: terms.side,
                quantity: self.open,
                entry_price: terms.entry_price,
                stop_distance_bps: terms.stop_bps,
                opened_at_us: 0,
                quantity_changed_at_us: 0,
                deadline_at_us: terms.horizon_us,
            },
            validity: Tier1Validity {
                warmed: profile.warmed,
                book_fresh: true,
                protection_confirmed: true,
                within_latency: true,
                outlook_admitted: view.is_some_and(|seen| seen.admitted),
                costs_known: true,
                extension_data_ok: true,
            },
            favorable_bps: r,
            target_distance_bps: terms.target_bps,
            stop_locks_breakeven: self.stop_level_bps >= breakeven_bps - 1e-6,
            breakeven_price: Some(terms.entry_price * (1.0 + sign * breakeven_bps / 10_000.0)),
            reduced: self.reduced,
            partial_taken: self.partial_at_target.is_some(),
            renewals_used: 0,
            advantage: staying,
            extension_advantage: extending,
            renewal_admitted: false,
        };
        let decision = assess_tier1(&input, &policy, &mut self.state);
        match decision.kind {
            ActionKind::Exit => {
                let exit = PhantomExit::Economic(decision.reason);
                self.finish(exit, sample, (r, costs.taker_bps), terms)
            }
            ActionKind::Reduce { fraction } => {
                self.realize(fraction * self.open, r, costs.taker_bps);
                self.reduced = true;
                None
            }
            ActionKind::MoveProtection { price } => {
                let level = sign * (price / terms.entry_price - 1.0) * 10_000.0;
                // A protective stop only ever moves in the trade's favour.
                self.stop_level_bps = self.stop_level_bps.max(level);
                None
            }
            ActionKind::TakePartialProfit { fraction } => {
                self.partial_at_target = Some(fraction);
                None
            }
            _ => None,
        }
    }
}

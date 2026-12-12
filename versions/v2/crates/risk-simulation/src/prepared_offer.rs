//! A shadow offer priced against one immutable entry view.
use crate::entry::entry_class;
use crate::{EntryPolicy, EntryView, Fault, OpenTrade, Session, UtilitySource};
use std::cell::Cell;
use v2_execution_economics::{PlanTerms, compute_figures};
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, PlanBuildError, PlanFigures, RuleId, RuleOutcome,
    VerdictClass,
};
use v2_runtime_core::UnixMicros;

/// One candidate with the immutable values of its decision: the market
/// view, the utility of its side, the thresholds Entry Risk is asked with
/// and the terms its cost plan is built from. Built once per decision.
pub struct Offer<'a> {
    pub name: &'static str,
    /// Exchange time of the decision.
    pub now_us: UnixMicros,
    pub view: &'a EntryView<'a>,
    pub utility: &'a dyn UtilitySource,
    pub policy: &'a EntryPolicy,
    pub terms: PlanTerms,
}

/// An offer whose figures and opening impacts came from the same sizing pass.
pub struct PreparedOffer<'a> {
    offer: &'a Offer<'a>,
    plan: EntryPlan,
}

/// Entry Risk either admits the shadow position or returns its blocking rules in table order.
pub enum Admission {
    Opened(Box<OpenTrade>),
    Vetoed(Vec<(RuleId, RuleOutcome)>),
}

impl<'a> Offer<'a> {
    /// Prices the supplied view and binds the result to this offer until admission.
    pub fn prepare(&'a self) -> Result<PreparedOffer<'a>, PlanBuildError> {
        Ok(PreparedOffer {
            offer: self,
            plan: EntryPlan::build(self.terms, self.view)?,
        })
    }
}

impl PreparedOffer<'_> {
    /// The original request, for ports implementing the legacy interface.
    pub fn offer(&self) -> &Offer<'_> {
        self.offer
    }

    /// The route costs for inspection before the independent Risk decision.
    pub fn figures(&self) -> &PlanFigures {
        &self.plan.figures
    }

    /// Net target quote per unit of positive net stop loss. Overflow leaves the ratio unavailable.
    pub fn reward_risk(&self) -> Option<f64> {
        reward_risk(
            self.plan.figures.target.net_quote,
            self.plan.figures.stop.net_quote,
        )
    }

    /// Asks Risk once at the offer time. Measurement flags cannot turn a veto into an admission.
    pub fn admit(&self, session: &mut Session) -> Result<Admission, PlanBuildError> {
        let offer = self.offer;
        session.now_us = offer.now_us;
        let decision = entry_class(
            session,
            &self.plan.terms,
            self.figures(),
            offer.view,
            (Some(offer.utility), offer.policy),
        );
        if !matches!(decision.class, VerdictClass::Approved { .. }) || !decision.all.is_empty() {
            return Ok(Admission::Vetoed(decision.all));
        }
        let report =
            crate::TradeReport::unopened(offer.name, decision.class, self.figures(), offer.now_us);
        OpenTrade::from_plan(session, &self.plan, Fault::None, report).map(Admission::Opened)
    }
}

fn reward_risk(target: f64, stop: f64) -> Option<f64> {
    let loss = -stop;
    if !target.is_finite() || !loss.is_finite() || loss <= 0.0 {
        return None;
    }
    let ratio = target / loss;
    ratio.is_finite().then_some(ratio)
}

pub(crate) struct EntryPlan {
    pub(crate) terms: PlanTerms,
    pub(crate) figures: PlanFigures,
    pub(crate) impacts: (DepthImpact, DepthImpact),
}

impl EntryPlan {
    pub(crate) fn build(
        mut terms: PlanTerms,
        view: &EntryView<'_>,
    ) -> Result<Self, PlanBuildError> {
        terms.side = view.side;
        terms.origin_midpoint = view.midpoint;
        terms.origin_spread_bps = view.spread_bps;
        let quotes = RouteImpacts {
            source: view.impact,
            slots: Default::default(),
            next: Cell::new(0),
        };
        let figures = compute_figures(&terms, &quotes)?;
        let at_entry = |buys_base| {
            quotes.taker_impact(ImpactQuery {
                quantity: figures.quantity,
                reference_price: view.midpoint,
                buys_base,
            })
        };
        Ok(Self {
            terms,
            figures,
            impacts: (at_entry(true), at_entry(false)),
        })
    }
}

// At each fitted quantity the routes request at most four distinct legs:
// both sides at the midpoint and the exit side at each barrier. Full query
// identity matters for footprints that price legs by reference price.
struct RouteImpacts<'a> {
    source: &'a dyn ImpactSource,
    slots: [Cell<Option<(ImpactQuery, DepthImpact)>>; 4],
    next: Cell<usize>,
}

impl ImpactSource for RouteImpacts<'_> {
    fn taker_impact(&self, query: ImpactQuery) -> DepthImpact {
        for slot in &self.slots {
            if let Some((key, value)) = slot.get()
                && key == query
            {
                return value;
            }
        }
        let value = self.source.taker_impact(query);
        let next = self.next.get();
        self.slots[next].set(Some((query, value)));
        self.next.set((next + 1) % self.slots.len());
        value
    }
}

#[cfg(test)]
mod tests {
    use super::reward_risk;

    #[test]
    fn ratio_requires_finite_amounts_a_positive_loss_and_a_finite_quotient() {
        for stop in [0.0, -0.0, 1.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(reward_risk(1.0, stop), None);
        }
        for target in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(reward_risk(target, -1.0), None);
        }
        assert_eq!(reward_risk(f64::MAX, -0.5), None);
        assert_eq!(reward_risk(3.0, -2.0), Some(1.5));
        assert_eq!(reward_risk(-1.0, -2.0), Some(-0.5));
    }
}

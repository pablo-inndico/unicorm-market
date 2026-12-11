//! The ways a candidate is offered to Entry Risk.
use v2_execution_economics::{PlanTerms, compute_figures};
use v2_risk_contracts::{PlanBuildError, RuleId, RuleOutcome};

use crate::entry::entry_class;

use crate::{EntryPolicy, EntryView, Fault, OpenTrade, Opening, Session, UtilitySource};

impl OpenTrade {
    /// Builds the plan, asks Entry Risk and, unless vetoed, opens the shadow
    /// position and requests its protective stop. A plan that cannot be
    /// built is an error: nothing is opened on partial costs.
    pub fn open(
        session: &mut Session,
        name: &'static str,
        fault: Fault,
        view: &EntryView<'_>,
    ) -> Result<Opening, PlanBuildError> {
        let terms = session.terms;
        Self::offer(
            session,
            name,
            fault,
            view,
            None,
            (&EntryPolicy::REFERENCE, terms),
        )
    }
    /// As `open`, with the net-utility rule bound to `utility`: a candidate
    /// without calibrated probabilities or below the threshold is vetoed.
    pub fn open_with_utility(
        session: &mut Session,
        name: &'static str,
        fault: Fault,
        view: &EntryView<'_>,
        utility: &dyn UtilitySource,
    ) -> Result<Opening, PlanBuildError> {
        let terms = session.terms;
        Self::offer(
            session,
            name,
            fault,
            view,
            Some(utility),
            (&EntryPolicy::REFERENCE, terms),
        )
    }
    /// As `open_with_utility`, under `policy` and with the plan built from
    /// `terms`, both immutable for this decision. The terms of the session
    /// are neither read nor written.
    pub fn open_under(
        session: &mut Session,
        name: &'static str,
        view: &EntryView<'_>,
        utility: &dyn UtilitySource,
        policy: &EntryPolicy,
        terms: PlanTerms,
    ) -> Result<Opening, PlanBuildError> {
        Self::offer(
            session,
            name,
            Fault::None,
            view,
            Some(utility),
            (policy, terms),
        )
    }
}

/// Every rule that blocks the candidate under `policy` and `terms`, in
/// table order; empty when Entry Risk allows it. The same assessment
/// `open_under` runs, for the record of a veto: nothing is opened.
pub fn vetoes(
    session: &mut Session,
    view: &EntryView<'_>,
    utility: &dyn UtilitySource,
    policy: &EntryPolicy,
    mut terms: PlanTerms,
) -> Result<Vec<(RuleId, RuleOutcome)>, PlanBuildError> {
    terms.side = view.side;
    terms.origin_midpoint = view.midpoint;
    terms.origin_spread_bps = view.spread_bps;
    let figures = compute_figures(&terms, view.impact)?;
    let decision = entry_class(session, &terms, &figures, view, (Some(utility), policy));
    Ok(decision.all)
}

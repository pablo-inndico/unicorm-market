//! The ways a candidate is offered to Entry Risk.
use v2_execution_economics::PlanTerms;
use v2_risk_contracts::PlanBuildError;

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

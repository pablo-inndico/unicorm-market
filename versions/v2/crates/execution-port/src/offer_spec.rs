#![cfg(test)]
//! An offer is decided under the policy and the terms it carries.
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, NetUtilityInput, PlanFigures, RuleId,
    TradeSide,
};
use v2_risk_simulation::{EntryPolicy, EntryView, Session, UtilitySource, reference_terms};

use crate::{Answer, ExecutionError, ExecutionPort, Offer, RealExecution, ShadowExecution};

const T0: u64 = 20_796 * 86_400_000_000;

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.03 }
    }
}

struct Utility(f64);
impl UtilitySource for Utility {
    fn net_utility(&self, _figures: &PlanFigures) -> Option<NetUtilityInput> {
        Some(NetUtilityInput {
            expected_bps: self.0,
            uncertainty_bps: 1.0,
        })
    }
}

fn answer(
    port: &mut dyn ExecutionPort,
    spread_bps: f64,
    utility: f64,
) -> Result<Answer, ExecutionError> {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    let view = EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(spread_bps),
        book_age_us: Some(0),
        book_valid: true,
        impact: &Fixed,
    };
    let (utility, policy) = (Utility(utility), EntryPolicy::REFERENCE);
    port.open_under(&Offer {
        name: "fusion",
        now_us: T0 + 90_000_000,
        view: &view,
        utility: &utility,
        policy: &policy,
        terms,
    })
}

fn port() -> ShadowExecution {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    ShadowExecution::new(Session::new(terms, T0))
}

#[test]
fn a_vetoed_offer_opens_nothing_and_names_its_rules() {
    let mut shadow = port();
    let vetoed = answer(&mut shadow, 10.1, 0.1).unwrap();
    let Answer::Vetoed(rules) = vetoed else {
        panic!("opened")
    };
    let names: Vec<RuleId> = rules.iter().map(|(rule, _)| *rule).collect();
    assert_eq!(names, [RuleId::Spread, RuleId::NetUtility]);
    assert!(!shadow.has_open_position());
    // An allowed offer opens, and a second one finds the slot taken.
    assert_eq!(answer(&mut shadow, 0.2, 1.6), Ok(Answer::Opened));
    assert!(shadow.has_open_position());
    assert_eq!(
        answer(&mut shadow, 0.2, 1.6),
        Err(ExecutionError::PositionAlreadyOpen)
    );
    assert_eq!(
        answer(&mut RealExecution, 0.2, 1.6),
        Err(ExecutionError::RealExecutionDisabled)
    );
}

#[test]
fn an_offer_opens_at_its_own_instant_and_the_port_shows_the_position() {
    let mut shadow = port();
    assert_eq!(shadow.open_position(), None);
    assert_eq!(answer(&mut shadow, 0.2, 1.6), Ok(Answer::Opened));
    let position = shadow.open_position().unwrap();
    assert_eq!(position.opened_at_us, T0 + 90_000_000);
    assert_eq!(
        (position.side, position.midpoint),
        (TradeSide::Long, 100_000.0)
    );
    assert!(position.quantity > 0.0);
    assert_eq!(RealExecution.open_position(), None);
}

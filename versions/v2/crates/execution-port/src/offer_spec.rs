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

#[test]
fn veto_returns_every_original_rule_once_and_leaves_the_slot_for_the_next_offer() {
    use std::cell::Cell;
    struct ImprovingUtility(Cell<usize>);
    impl UtilitySource for ImprovingUtility {
        fn net_utility(&self, figures: &PlanFigures) -> Option<NetUtilityInput> {
            let call = self.0.get();
            self.0.set(call + 1);
            Utility(if call == 0 { 0.1 } else { 1.6 }).net_utility(figures)
        }
    }
    let utility = ImprovingUtility(Cell::new(0));
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    let view = EntryView {
        side: TradeSide::Short,
        midpoint: 100_000.0,
        spread_bps: Some(10.1),
        book_age_us: Some(3_000_001),
        book_valid: true,
        impact: &Fixed,
    };
    let offer = Offer {
        name: "first",
        now_us: T0,
        view: &view,
        utility: &utility,
        policy: &EntryPolicy::REFERENCE,
        terms,
    };
    let mut shadow = port();
    let Answer::Vetoed(rules) = shadow.open_under(&offer).unwrap() else {
        panic!("opened")
    };
    assert_eq!(utility.0.get(), 1);
    assert_eq!(
        rules.iter().map(|r| r.0).collect::<Vec<_>>(),
        [RuleId::StaleData, RuleId::Spread, RuleId::NetUtility]
    );
    assert!(shadow.open_position().is_none());
    assert_eq!(
        answer(&mut shadow, 0.2, 0.1).unwrap(),
        Answer::Vetoed(vec![rules[2]])
    );
    assert_eq!(answer(&mut shadow, 0.2, 1.6).unwrap(), Answer::Opened);
}

#[test]
fn admission_uses_the_inspected_figures_and_fitted_depth_without_repricing() {
    use std::cell::{Cell, RefCell};

    struct Footprint {
        queries: RefCell<Vec<ImpactQuery>>,
        sealed: Cell<bool>,
    }
    fn cost(query: ImpactQuery) -> f64 {
        let slope = if query.buys_base { 7.0 } else { 6.0 };
        query.quantity * slope * (query.reference_price / 100_000.0)
    }
    impl ImpactSource for Footprint {
        fn taker_impact(&self, query: ImpactQuery) -> DepthImpact {
            assert!(!self.sealed.get(), "admission reread the book");
            let mut queries = self.queries.borrow_mut();
            assert!(
                !queries.contains(&query),
                "duplicate pricing query {query:?}"
            );
            queries.push(query);
            DepthImpact::Available { quote: cost(query) }
        }
    }

    struct AtRisk(Cell<Option<PlanFigures>>);
    impl UtilitySource for AtRisk {
        fn net_utility(&self, figures: &PlanFigures) -> Option<NetUtilityInput> {
            assert!(self.0.replace(Some(*figures)).is_none());
            Utility(1.6).net_utility(figures)
        }
    }
    for side in [TradeSide::Long, TradeSide::Short] {
        let footprint = Footprint {
            queries: RefCell::default(),
            sealed: Cell::new(false),
        };
        let utility = AtRisk(Cell::new(None));
        let view = EntryView {
            side,
            midpoint: 100_000.0,
            spread_bps: Some(0.2),
            book_age_us: Some(0),
            book_valid: true,
            impact: &footprint,
        };
        let mut terms = reference_terms();
        terms.legs.entry = LegLiquidity::Taker;
        let offer = Offer {
            name: "fitted",
            now_us: T0,
            view: &view,
            utility: &utility,
            policy: &EntryPolicy::REFERENCE,
            terms,
        };
        let prepared = offer.prepare().unwrap();
        footprint.sealed.set(true);
        let figures = *prepared.figures();
        assert!(
            footprint.queries.borrow()[0].quantity > figures.quantity,
            "expected a size reduction"
        );
        let query = |buys_base, reference_price| ImpactQuery {
            buys_base,
            reference_price,
            quantity: figures.quantity,
        };
        let long = side == TradeSide::Long;
        let entry = cost(query(long, view.midpoint));
        assert_eq!(figures.target.impact_quote, entry);
        assert_eq!(
            figures.stop.impact_quote,
            entry + cost(query(!long, figures.stop.exit_price))
        );
        let mut shadow = port();
        assert_eq!(shadow.open_prepared(&prepared), Ok(Answer::Opened));
        assert_eq!(utility.0.get(), Some(figures));
        let position = shadow.open_position().unwrap();
        assert_eq!(position.side, side);
        assert_eq!(position.quantity, figures.quantity);
        assert_eq!(position.entry_impact_quote, entry);
        assert_eq!(position.buy_impact_quote, cost(query(true, view.midpoint)));
        assert_eq!(
            position.sell_impact_quote,
            cost(query(false, view.midpoint))
        );
    }
}

#[test]
fn shadow_offers_honor_risk_even_when_the_probe_measures_vetoes() {
    let mut session = Session::new(reference_terms(), T0);
    session.measure_utility = true;
    session.measure_breakers = true;
    let mut shadow = ShadowExecution::new(session);
    let Answer::Vetoed(rules) = answer(&mut shadow, 0.2, 0.1).unwrap() else {
        panic!("opened")
    };
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].0, RuleId::NetUtility);
    assert!(shadow.open_position().is_none());
    assert_eq!(answer(&mut shadow, 0.2, 1.6), Ok(Answer::Opened));
}

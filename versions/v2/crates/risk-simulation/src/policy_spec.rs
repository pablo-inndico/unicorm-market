#![cfg(test)]
//! The thresholds and the plan terms of a decision are values handed in,
//! never constants and never session state.
use crate::{
    EntryPolicy, EntryView, Fault, OpenTrade, Opening, Session, TradeReport, UtilitySource,
    reference_terms,
};
use v2_execution_economics::PlanTerms;
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, NetUtilityInput, PlanFigures, TradeSide,
};

const T0: u64 = 20_796 * 86_400_000_000;

struct Fixed;
impl ImpactSource for Fixed {
    fn taker_impact(&self, _query: ImpactQuery) -> DepthImpact {
        DepthImpact::Available { quote: 0.03 }
    }
}

struct Utility(f64, f64);
impl UtilitySource for Utility {
    fn net_utility(&self, _figures: &PlanFigures) -> Option<NetUtilityInput> {
        Some(NetUtilityInput {
            expected_bps: self.0,
            uncertainty_bps: self.1,
        })
    }
}

fn terms() -> PlanTerms {
    let mut terms = reference_terms();
    terms.legs.entry = LegLiquidity::Taker;
    terms
}

fn view(spread_bps: f64, book_age_us: u64) -> EntryView<'static> {
    EntryView {
        side: TradeSide::Long,
        midpoint: 100_000.0,
        spread_bps: Some(spread_bps),
        book_age_us: Some(book_age_us),
        book_valid: true,
        impact: &Fixed,
    }
}

fn report(opening: Opening) -> (bool, TradeReport) {
    match opening {
        Opening::Opened(trade) => (true, trade.report),
        Opening::NotOpened(report) => (false, report),
    }
}

#[test]
fn the_reference_policy_reproduces_the_verdicts_the_literals_gave() {
    let cases = [
        (0.2, 1_000, 1.6),
        (0.2, 3_000_001, 1.6),
        (10.1, 1_000, 1.6),
        (0.2, 1_000, 1.4),
    ];
    for (spread_bps, age_us, expected_bps) in cases {
        let utility = Utility(expected_bps, 1.0);
        let view = view(spread_bps, age_us);
        let mut old = Session::new(terms(), T0);
        let before = OpenTrade::open_with_utility(&mut old, "signal", Fault::None, &view, &utility);
        let mut new = Session::new(terms(), T0);
        let policy = EntryPolicy::REFERENCE;
        let after = OpenTrade::open_under(&mut new, "signal", &view, &utility, &policy, terms());
        assert_eq!(
            report(before.unwrap()),
            report(after.unwrap()),
            "{spread_bps} {age_us}"
        );
    }
}

#[test]
fn a_decision_is_taken_under_the_policy_and_the_terms_it_is_handed() {
    let utility = Utility(1.6, 1.0);
    let open = |policy: EntryPolicy, terms: PlanTerms, session: &mut Session| {
        let view = view(0.2, 1_000_000);
        report(OpenTrade::open_under(session, "signal", &view, &utility, &policy, terms).unwrap())
    };
    let reference = EntryPolicy::REFERENCE;
    let mut session = Session::new(terms(), T0);
    assert!(open(reference, terms(), &mut session).0);
    // Each threshold decides on its own.
    let strict = [
        EntryPolicy {
            max_spread_bps: 0.1,
            ..reference
        },
        EntryPolicy {
            stale_after_us: 999_999,
            ..reference
        },
        EntryPolicy {
            minimum_expected_utility_bps: 0.7,
            ..reference
        },
        EntryPolicy {
            uncertainty_lambda: 1.2,
            ..reference
        },
        EntryPolicy {
            liquidation_distance_bps: 79.0,
            ..reference
        },
        EntryPolicy {
            max_concurrent_positions: 0,
            ..reference
        },
        EntryPolicy {
            liquidation_floor_multiple: 63.0,
            ..reference
        },
    ];
    for policy in strict {
        let mut session = Session::new(terms(), T0);
        assert!(!open(policy, terms(), &mut session).0, "{policy:?}");
    }
    // The plan is built from the terms handed in, and the terms of the
    // session are left as they were.
    let mut wide = terms();
    (wide.stop_distance_bps, wide.target_distance_bps) = (20.0, 44.0);
    let mut session = Session::new(terms(), T0);
    let view = view(0.2, 1_000_000);
    let opening = OpenTrade::open_under(&mut session, "signal", &view, &utility, &reference, wide);
    let Opening::Opened(trade) = opening.unwrap() else {
        panic!("not opened")
    };
    assert_eq!(trade.position.stop_distance_bps, 20.0);
    assert_eq!(trade.terms.target_distance_bps, 44.0);
    assert_eq!(session.terms, terms());
}

#[test]
fn every_rule_that_blocks_a_candidate_is_named_in_table_order() {
    use v2_risk_contracts::RuleId;
    let (utility, policy) = (Utility(1.6, 1.0), EntryPolicy::REFERENCE);
    let named = |spread_bps, age_us, utility: &Utility| {
        let mut session = Session::new(terms(), T0);
        let view = view(spread_bps, age_us);
        let rules = crate::vetoes(&mut session, &view, utility, &policy, terms()).unwrap();
        rules.into_iter().map(|(rule, _)| rule).collect::<Vec<_>>()
    };
    assert_eq!(named(0.2, 1_000, &utility), []);
    assert_eq!(named(10.1, 1_000, &utility), [RuleId::Spread]);
    let all = named(10.1, 3_000_001, &Utility(0.1, 1.0));
    assert_eq!(all, [RuleId::StaleData, RuleId::Spread, RuleId::NetUtility]);
}

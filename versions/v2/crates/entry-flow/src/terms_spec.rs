//! The accepted defaults reproduce what the simulation carried as literals.
use v2_operation_settings::OperationCandidate;
use v2_risk_contracts::{
    DepthImpact, ImpactQuery, ImpactSource, LegLiquidity, NetUtilityInput, PlanFigures, TradeSide,
};
use v2_risk_simulation::{
    EntryPolicy, EntryView, Fault, OpenState, OpenTrade, Opening, Session, TradeReport,
    UtilitySource, reference_terms,
};

use crate::terms::Placement;
use crate::{entry_policy, plan_terms, session_terms};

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

/// What the offer became: the plan and the position, or the refusal.
#[derive(Debug, PartialEq)]
enum Outcome {
    Opened(PlanFigures, OpenState),
    Refused(TradeReport),
}

fn report(opening: Opening) -> Outcome {
    match opening {
        Opening::Opened(trade) => Outcome::Opened(*trade.figures(), trade.state()),
        Opening::NotOpened(report) => Outcome::Refused(report),
    }
}

#[test]
fn the_default_settings_reproduce_the_verdicts_of_the_literals() {
    let keys = OperationCandidate::default().execution;
    assert_eq!(entry_policy(&keys), EntryPolicy::REFERENCE);
    // The reference candidate of the simulation, with the taker entry
    // every public-data shadow uses.
    let mut reference = reference_terms();
    reference.legs.entry = LegLiquidity::Taker;
    let placement = Placement {
        side: reference.side,
        midpoint: reference.origin_midpoint,
        spread_bps: reference.origin_spread_bps.unwrap(),
        target_bps: reference.target_distance_bps,
        stop_bps: reference.stop_distance_bps,
    };
    assert_eq!(plan_terms(&keys, &placement), reference);
    // The same candidates get the same verdict and the same plan through
    // the literals and through the settings.
    let cases = [
        (0.2, 1_000, 1.6),
        (0.2, 3_000_001, 1.6),
        (10.1, 1_000, 1.6),
        (0.2, 1_000, 1.4),
    ];
    for (spread_bps, age_us, expected_bps) in cases {
        let view = EntryView {
            side: TradeSide::Long,
            midpoint: 100_000.0,
            spread_bps: Some(spread_bps),
            book_age_us: Some(age_us),
            book_valid: true,
            impact: &Fixed,
        };
        let utility = Utility(expected_bps);
        let mut old = Session::new(reference, T0);
        let before = OpenTrade::open_with_utility(&mut old, "fusion", Fault::None, &view, &utility);
        let mut new = Session::new(session_terms(&keys), T0);
        let (policy, terms) = (entry_policy(&keys), plan_terms(&keys, &placement));
        let after = OpenTrade::open_under(&mut new, "fusion", &view, &utility, &policy, terms);
        assert_eq!(
            report(before.unwrap()),
            report(after.unwrap()),
            "{spread_bps} {age_us}"
        );
    }
}

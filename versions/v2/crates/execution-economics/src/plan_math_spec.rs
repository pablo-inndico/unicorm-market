#![cfg(test)]
use crate::compute_figures;
use crate::test_support::{FixedImpact, Lcg, NO_IMPACT, close, golden_terms};
use v2_risk_contracts::{DepthImpact, FundingReason, LegLiquidity, PlanBuildError, TradeSide};

const CENT: f64 = 0.005;
const ZERO: FixedImpact = FixedImpact(NO_IMPACT);

#[test]
fn cost_plan_golden_long_btcusdt_example() {
    let f = compute_figures(&golden_terms(), &ZERO).unwrap();
    close(f.quantity, 0.030, 1e-12);
    close(f.entry_notional_quote, 3_000.0, 1e-9);
    close(f.margin_used_quote, 300.0, 1e-9);
    close(f.effective_leverage, 10.0, 1e-9);
    assert_eq!(f.target.exit_liquidity, LegLiquidity::Maker);
    close(f.target.exit_price, 100_300.0, 1e-6);
    close(f.target.exit_notional_quote, 3_009.0, 1e-6);
    close(f.target.entry_fee_quote, 0.6000, 1e-9);
    close(f.target.exit_fee_quote, 0.6018, 1e-9);
    assert_eq!(f.target.half_spread_quote, 0.0);
    close(f.target.total_cost_quote, 1.2018, 1e-9);
    close(f.target.total_cost_bps, 4.01, CENT);
    close(f.target.gross_quote, 9.0, 1e-9);
    close(f.target.net_quote, 7.7982, 1e-9);
    close(f.target.net_bps, 25.99, CENT);
    assert_eq!(f.stop.exit_liquidity, LegLiquidity::Taker);
    close(f.stop.exit_price, 99_840.0, 1e-6);
    close(f.stop.exit_notional_quote, 2_995.20, 1e-6);
    close(f.stop.exit_fee_quote, 1.4976, 1e-9);
    close(f.stop.half_spread_quote, 0.001_497_6, 1e-9);
    close(f.stop.total_cost_quote, 2.0991, 1e-4);
    close(f.stop.total_cost_bps, 7.00, CENT);
    close(f.stop.gross_quote, -4.8, 1e-9);
    close(f.stop.net_quote, -6.8991, 1e-4);
    close(f.stop.net_bps, -23.00, CENT);
    close(f.timeout.cost_at_reference_quote, 2.1015, 1e-4);
    close(f.timeout.cost_at_stop_quote, 2.0991, 1e-4);
    close(f.timeout.cost_at_target_quote, 2.1060, 1e-4);
    close(f.worst_case_loss_quote, 6.8991, 1e-4);
    close(f.loss_budget_quote, 7.50, 1e-9);
    assert_eq!(f.funding_reason, FundingReason::NotCrossed);
    assert_eq!(f.target.funding_quote, 0.0);
    assert!(!f.adverse_selection_measured);
}

#[test]
fn cost_plan_golden_short_mirror() {
    let mut terms = golden_terms();
    terms.side = TradeSide::Short;
    let f = compute_figures(&terms, &ZERO).unwrap();
    close(f.target.exit_price, 99_700.0, 1e-6);
    close(f.stop.exit_price, 100_160.0, 1e-6);
    close(f.target.gross_quote, 9.0, 1e-9);
    close(f.stop.gross_quote, -4.8, 1e-9);
    // Leg-price effect, computed explicitly: fee = rate x q x leg price.
    close(f.target.exit_fee_quote, 0.0002 * 0.030 * 99_700.0, 1e-9);
    close(f.stop.exit_fee_quote, 0.0005 * 0.030 * 100_160.0, 1e-9);
    close(
        f.stop.half_spread_quote,
        0.000_000_5 * 0.030 * 100_160.0,
        1e-9,
    );
}

#[test]
fn notional_comes_from_margin_times_leverage_not_default_capital() {
    let f = compute_figures(&golden_terms(), &ZERO).unwrap();
    // V1 charged 12 bps of a hidden 10,000 notional: 12.00.
    assert!(f.stop.total_cost_quote < 12.0 / 5.0);
    close(f.entry_notional_quote, 1_200.0 * 0.25 * 10.0, 1e-9);
}

#[test]
fn wider_stop_reduces_notional_instead_of_rejecting() {
    let mut terms = golden_terms();
    terms.stop_distance_bps = 25.0;
    let f = compute_figures(&terms, &ZERO).unwrap();
    close(f.quantity, 0.023, 1e-12);
    assert!(f.worst_case_loss_quote <= f.loss_budget_quote);
}

#[test]
fn quantity_rounds_down_to_step_and_below_venue_minimum_fails_build() {
    let mut terms = golden_terms();
    terms.size_scale = 0.555;
    let f = compute_figures(&terms, &ZERO).unwrap();
    close(f.quantity, 0.016, 1e-12); // 1,665 / 100,000 = 0.01665 -> 0.016
    terms.size_scale = 0.02; // 60 notional: below the 100 venue minimum
    assert_eq!(
        compute_figures(&terms, &ZERO),
        Err(PlanBuildError::BelowVenueMinimum)
    );
    terms.size_scale = 0.000_1;
    assert_eq!(
        compute_figures(&terms, &ZERO),
        Err(PlanBuildError::BelowVenueMinimum)
    );
}

#[test]
fn build_is_all_or_nothing() {
    let base = golden_terms();
    let fail = |edit: &dyn Fn(&mut crate::PlanTerms)| {
        let mut terms = base;
        edit(&mut terms);
        compute_figures(&terms, &ZERO).unwrap_err()
    };
    assert_eq!(
        fail(&|t| t.capital_quote = 0.0),
        PlanBuildError::MissingCapital
    );
    assert_eq!(
        fail(&|t| t.capital_quote = f64::NAN),
        PlanBuildError::MissingCapital
    );
    assert_eq!(
        fail(&|t| t.fees.taker_bps = 1.0),
        PlanBuildError::MissingFeeSchedule
    );
    assert_eq!(
        fail(&|t| t.leverage = 11.0),
        PlanBuildError::LeverageAboveCap
    );
    assert_eq!(
        fail(&|t| t.exposure_fraction = 0.05),
        PlanBuildError::MarginOutOfRange
    );
    assert_eq!(
        fail(&|t| t.exposure_fraction = 0.50),
        PlanBuildError::MarginOutOfRange
    );
    assert_eq!(
        fail(&|t| t.origin_spread_bps = None),
        PlanBuildError::SpreadUnavailable
    );
    assert_eq!(
        fail(&|t| t.filters = None),
        PlanBuildError::InstrumentFiltersUnavailable
    );
    assert_eq!(
        fail(&|t| t.stop_distance_bps = 0.0),
        PlanBuildError::InvalidIntent
    );
    assert_eq!(
        fail(&|t| t.target_distance_bps = f64::NAN),
        PlanBuildError::InvalidIntent
    );
    assert_eq!(
        fail(&|t| t.size_scale = 1.01),
        PlanBuildError::InvalidSizeScale
    );
    assert_eq!(
        fail(&|t| t.size_scale = 0.0),
        PlanBuildError::InvalidSizeScale
    );
    assert_eq!(
        fail(&|t| t.origin_midpoint = f64::INFINITY),
        PlanBuildError::NonFinite
    );
    assert_eq!(
        fail(&|t| t.crossed_funding_rate = Some(f64::NAN)),
        PlanBuildError::NonFinite
    );
    let blind = FixedImpact(DepthImpact::Unavailable);
    assert_eq!(
        compute_figures(&base, &blind),
        Err(PlanBuildError::FootprintUnavailable)
    );
}

#[test]
fn worst_case_loss_never_exceeds_loss_budget() {
    let mut random = Lcg(42);
    let mut built = 0;
    for _ in 0..2_000 {
        let mut terms = golden_terms();
        terms.side = if random.unit() < 0.5 {
            TradeSide::Long
        } else {
            TradeSide::Short
        };
        terms.capital_quote = random.between(400.0, 2_000.0);
        terms.leverage = random.between(1.0, 10.0);
        terms.loss_fraction = random.between(0.001, 0.02);
        terms.stop_distance_bps = random.between(2.0, 80.0);
        terms.target_distance_bps = random.between(2.0, 120.0);
        terms.origin_midpoint = random.between(20_000.0, 150_000.0);
        terms.origin_spread_bps = Some(random.between(0.0, 3.0));
        terms.size_scale = random.between(0.2, 1.0);
        let impact = FixedImpact(DepthImpact::Available {
            quote: random.between(0.0, 0.4),
        });
        if let Ok(f) = compute_figures(&terms, &impact) {
            built += 1;
            assert!(f.worst_case_loss_quote <= f.loss_budget_quote, "{f:?}");
            assert!(f.entry_notional_quote <= terms.max_notional_quote);
            assert!(f.margin_used_quote <= terms.limits.max_margin_quote + 1e-9);
        }
    }
    assert!(
        built > 200,
        "property must exercise built plans, got {built}"
    );
}

#[test]
fn no_component_appears_twice() {
    let mut random = Lcg(9);
    for _ in 0..300 {
        let mut terms = golden_terms();
        terms.origin_spread_bps = Some(random.between(0.0, 4.0));
        terms.stop_distance_bps = random.between(5.0, 40.0);
        terms.crossed_funding_rate = Some(random.between(-0.000_3, 0.000_3));
        let impact = FixedImpact(DepthImpact::Available {
            quote: random.between(0.0, 0.2),
        });
        let Ok(f) = compute_figures(&terms, &impact) else {
            continue;
        };
        for route in [f.target, f.stop] {
            let sum = route.entry_fee_quote
                + route.exit_fee_quote
                + route.half_spread_quote
                + route.impact_quote
                + route.funding_quote;
            close(route.total_cost_quote, sum, 1e-12);
            close(
                route.net_quote,
                route.gross_quote - route.total_cost_quote,
                1e-12,
            );
        }
        assert_eq!(
            f.target.half_spread_quote, 0.0,
            "maker entry and maker target"
        );
        assert_eq!(f.target.impact_quote, 0.0);
        assert_eq!(f.funding_reason, FundingReason::Crossed);
    }
}

#[test]
fn doubling_notional_doubles_quote_costs_and_keeps_bps() {
    let mut half = golden_terms();
    half.size_scale = 0.5;
    let small = compute_figures(&half, &ZERO).unwrap();
    let full = compute_figures(&golden_terms(), &ZERO).unwrap();
    close(
        full.stop.total_cost_quote,
        2.0 * small.stop.total_cost_quote,
        1e-9,
    );
    close(
        full.target.total_cost_quote,
        2.0 * small.target.total_cost_quote,
        1e-9,
    );
    close(full.stop.total_cost_bps, small.stop.total_cost_bps, 1e-9);
}

#[test]
fn taker_entry_pays_half_spread_and_impact_on_every_route() {
    let mut terms = golden_terms();
    terms.legs.entry = LegLiquidity::Taker;
    terms.origin_spread_bps = Some(2.0);
    let f = compute_figures(&terms, &FixedImpact(DepthImpact::Available { quote: 0.05 })).unwrap();
    let entry_half_spread = 0.0001 * f.entry_notional_quote;
    close(f.target.half_spread_quote, entry_half_spread, 1e-9);
    close(f.target.impact_quote, 0.05, 1e-12);
    close(f.stop.impact_quote, 0.10, 1e-12);
    close(
        f.target.entry_fee_quote,
        0.0005 * f.entry_notional_quote,
        1e-9,
    );
}

#[test]
fn crossed_funding_is_signed_by_side() {
    let mut terms = golden_terms();
    terms.crossed_funding_rate = Some(0.000_1);
    let long = compute_figures(&terms, &ZERO).unwrap();
    close(
        long.stop.funding_quote,
        0.000_1 * long.entry_notional_quote,
        1e-9,
    );
    terms.side = TradeSide::Short;
    let short = compute_figures(&terms, &ZERO).unwrap();
    close(
        short.stop.funding_quote,
        -0.000_1 * short.entry_notional_quote,
        1e-9,
    );
}

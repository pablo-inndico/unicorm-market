#![cfg(test)]
use crate::test_support::{FEES, Lcg, NO_IMPACT, close};
use crate::{exit_cost, exit_quotes, stop_exit_cost};
use v2_risk_contracts::{
    CostUnavailable, DepthImpact, ExitLeg, FeeProfileSource, FeeSchedule, LegLiquidity,
};

fn leg(liquidity: LegLiquidity) -> ExitLeg {
    ExitLeg {
        quantity: 0.030,
        reference_price: 99_840.0,
        liquidity,
        spread_bps: Some(0.01),
        impact: NO_IMPACT,
    }
}

#[test]
fn exit_fee_is_rate_times_quantity_times_leg_price() {
    let taker = exit_cost(&leg(LegLiquidity::Taker), &FEES).unwrap();
    close(taker.notional_quote, 2_995.20, 1e-9);
    close(taker.fee_quote, 1.4976, 1e-9);
    let mut at_target = leg(LegLiquidity::Maker);
    at_target.reference_price = 100_300.0;
    let maker = exit_cost(&at_target, &FEES).unwrap();
    close(maker.fee_quote, 0.6018, 1e-9);
}

#[test]
fn maker_exit_has_zero_half_spread_and_zero_impact() {
    let mut maker = leg(LegLiquidity::Maker);
    maker.spread_bps = Some(4.0);
    maker.impact = DepthImpact::Available { quote: 3.0 };
    let cost = exit_cost(&maker, &FEES).unwrap();
    assert_eq!(cost.half_spread_quote, 0.0);
    assert_eq!(cost.impact_quote, 0.0);
    maker.spread_bps = None;
    maker.impact = DepthImpact::Unavailable;
    assert!(
        exit_cost(&maker, &FEES).is_ok(),
        "maker needs neither input"
    );
}

#[test]
fn taker_exit_charges_half_spread_once() {
    let mut taker = leg(LegLiquidity::Taker);
    taker.spread_bps = Some(2.0);
    let cost = exit_cost(&taker, &FEES).unwrap();
    // (2 bps / 2) x 0.030 x 99,840 = 0.29952
    close(cost.half_spread_quote, 0.299_52, 1e-9);
    close(cost.total_quote(), 1.4976 + 0.299_52, 1e-9);
}

#[test]
fn stop_exit_is_always_taker() {
    let cost = stop_exit_cost(0.030, 99_840.0, Some(0.01), NO_IMPACT, &FEES).unwrap();
    assert_eq!(cost.liquidity, LegLiquidity::Taker);
    close(cost.fee_quote, 1.4976, 1e-9);
    close(cost.half_spread_quote, 0.001_497_6, 1e-9);
    let quotes = exit_quotes(
        0.030,
        100_000.0,
        99_840.0,
        Some(0.01),
        NO_IMPACT,
        NO_IMPACT,
        &FEES,
    );
    assert_eq!(
        quotes.protective_stop.unwrap().liquidity,
        LegLiquidity::Taker
    );
    assert_eq!(quotes.taker_now.unwrap().liquidity, LegLiquidity::Taker);
    assert_eq!(quotes.maker.unwrap().liquidity, LegLiquidity::Maker);
}

#[test]
fn exit_cost_components_sum_to_total() {
    let mut random = Lcg(7);
    for _ in 0..500 {
        let taker = ExitLeg {
            quantity: random.between(0.001, 5.0),
            reference_price: random.between(100.0, 200_000.0),
            liquidity: LegLiquidity::Taker,
            spread_bps: Some(random.between(0.0, 20.0)),
            impact: DepthImpact::Available {
                quote: random.between(0.0, 9.0),
            },
        };
        let cost = exit_cost(&taker, &FEES).unwrap();
        let sum = cost.fee_quote + cost.half_spread_quote + cost.impact_quote;
        close(cost.total_quote(), sum, 1e-12);
        assert!(cost.fee_quote >= 0.0 && cost.half_spread_quote >= 0.0);
    }
}

#[test]
fn exit_cost_scales_linearly_with_quantity() {
    let single = exit_cost(&leg(LegLiquidity::Taker), &FEES).unwrap();
    let mut doubled = leg(LegLiquidity::Taker);
    doubled.quantity *= 2.0;
    let double = exit_cost(&doubled, &FEES).unwrap();
    close(double.fee_quote, 2.0 * single.fee_quote, 1e-12);
    close(
        double.half_spread_quote,
        2.0 * single.half_spread_quote,
        1e-12,
    );
    let bps = |c: &v2_risk_contracts::LegCost| c.fee_quote / c.notional_quote * 10_000.0;
    close(bps(&double), bps(&single), 1e-9);
}

#[test]
fn exit_cost_unavailable_when_footprint_unavailable() {
    let mut taker = leg(LegLiquidity::Taker);
    taker.impact = DepthImpact::Unavailable;
    assert_eq!(
        exit_cost(&taker, &FEES),
        Err(CostUnavailable::FootprintUnavailable)
    );
    let mut blind = leg(LegLiquidity::Taker);
    blind.spread_bps = None;
    assert_eq!(
        exit_cost(&blind, &FEES),
        Err(CostUnavailable::SpreadUnavailable)
    );
}

#[test]
fn exit_cost_rejects_non_finite_inputs() {
    for (quantity, price, spread, impact) in [
        (f64::NAN, 100.0, 1.0, 0.0),
        (1.0, f64::INFINITY, 1.0, 0.0),
        (1.0, 100.0, f64::NAN, 0.0),
        (1.0, 100.0, 1.0, f64::NEG_INFINITY),
    ] {
        let bad = ExitLeg {
            quantity,
            reference_price: price,
            liquidity: LegLiquidity::Taker,
            spread_bps: Some(spread),
            impact: DepthImpact::Available { quote: impact },
        };
        assert_eq!(exit_cost(&bad, &FEES), Err(CostUnavailable::NonFinite));
    }
    let mut zero = leg(LegLiquidity::Taker);
    zero.quantity = 0.0;
    assert_eq!(
        exit_cost(&zero, &FEES),
        Err(CostUnavailable::InvalidQuantity)
    );
    zero = leg(LegLiquidity::Taker);
    zero.reference_price = -1.0;
    assert_eq!(exit_cost(&zero, &FEES), Err(CostUnavailable::InvalidPrice));
    zero = leg(LegLiquidity::Taker);
    zero.spread_bps = Some(-0.5);
    assert_eq!(exit_cost(&zero, &FEES), Err(CostUnavailable::NonFinite));
}

#[test]
fn exit_cost_rejects_taker_fee_below_maker_fee_and_negative_fee() {
    let source = FeeProfileSource::SessionConfiguration;
    for (maker_bps, taker_bps) in [
        (5.0, 2.0),
        (-1.0, 5.0),
        (f64::NAN, 5.0),
        (2.0, f64::INFINITY),
    ] {
        let fees = FeeSchedule {
            maker_bps,
            taker_bps,
            source,
        };
        assert_eq!(
            exit_cost(&leg(LegLiquidity::Taker), &fees),
            Err(CostUnavailable::InvalidFeeSchedule)
        );
    }
}

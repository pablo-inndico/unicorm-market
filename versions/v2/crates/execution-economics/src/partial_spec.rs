#![cfg(test)]
use crate::test_support::FixedImpact;
use crate::test_support::{FEES, NO_IMPACT, close, golden_terms};
use crate::{
    FirstPassage, PositionCostLedger, UtilityError, breakeven_price, compute_figures,
    expected_net_utility_bps, split_partial, stop_exit_cost,
};
use v2_risk_contracts::{DepthImpact, InstrumentFilters, LegLiquidity, TradeSide};

const FILTERS: InstrumentFilters = InstrumentFilters {
    quantity_step: 0.001,
    min_quantity: 0.001,
    min_notional_quote: 100.0,
};

#[test]
fn partial_fraction_rounds_to_step_and_keeps_remainder_above_minimum() {
    let split = split_partial(0.030, 0.5, 100_000.0, &FILTERS).unwrap();
    close(split.close_quantity, 0.015, 1e-12);
    close(split.remainder_quantity, 0.015, 1e-12);
    let uneven = split_partial(0.030, 0.35, 100_000.0, &FILTERS).unwrap();
    close(uneven.close_quantity, 0.010, 1e-12); // 0.0105 rounds down
    close(uneven.remainder_quantity, 0.020, 1e-12);
}

#[test]
fn partial_skipped_when_remainder_below_minimum() {
    // 0.003 BTC at 30,000 = 90 notional per side at best: below the 100 minimum.
    assert_eq!(
        split_partial(0.004, 0.75, 30_000.0, &FILTERS),
        None,
        "remainder 0.001 = 30"
    );
    assert_eq!(
        split_partial(0.030, 0.01, 100_000.0, &FILTERS),
        None,
        "closed part rounds to zero"
    );
    assert_eq!(
        split_partial(0.030, 0.99, 90_000.0, &FILTERS),
        None,
        "remainder 0.001 = 90"
    );
    assert!(
        split_partial(0.030, 0.99, 100_000.0, &FILTERS).is_some(),
        "remainder exactly at the minimum"
    );
    for fraction in [0.0, 1.0, -0.2, 1.5, f64::NAN] {
        assert_eq!(split_partial(0.030, fraction, 100_000.0, &FILTERS), None);
    }
}

#[test]
fn breakeven_stop_covers_entry_and_exit_cost_of_remainder() {
    for side in [TradeSide::Long, TradeSide::Short] {
        // Position 0.030 at 100,000 with maker entry; half is closed, 0.015 remains.
        let ledger = PositionCostLedger::open(FEES, 0.030, 100_000.0, LegLiquidity::Maker).unwrap();
        let entry_fee_of_remainder = ledger.entry_fee_quote() * 0.015 / 0.030;
        let impact = DepthImpact::Available { quote: 0.02 };
        let price = breakeven_price(
            side,
            100_000.0,
            0.015,
            entry_fee_of_remainder,
            Some(2.0),
            impact,
            &FEES,
        )
        .unwrap();
        let exit = stop_exit_cost(0.015, price, Some(2.0), impact, &FEES).unwrap();
        let gross = side.sign() * 0.015 * (price - 100_000.0);
        close(
            gross - entry_fee_of_remainder - exit.total_quote(),
            0.0,
            1e-9,
        );
        assert!(
            side.sign() * (price - 100_000.0) > 0.0,
            "break-even is on the profit side"
        );
    }
    assert_eq!(
        breakeven_price(
            TradeSide::Long,
            100_000.0,
            0.015,
            0.3,
            None,
            NO_IMPACT,
            &FEES
        ),
        None
    );
    assert_eq!(
        breakeven_price(
            TradeSide::Long,
            100_000.0,
            0.015,
            0.3,
            Some(1.0),
            DepthImpact::Unavailable,
            &FEES
        ),
        None
    );
    assert_eq!(
        breakeven_price(
            TradeSide::Long,
            100_000.0,
            0.0,
            0.3,
            Some(1.0),
            NO_IMPACT,
            &FEES
        ),
        None
    );
}

#[test]
fn expected_utility_matches_hand_computed_example() {
    let figures = compute_figures(&golden_terms(), &FixedImpact(NO_IMPACT)).unwrap();
    // Doc 03: 50 % target, 35 % stop, 15 % timeout with +2 bps gross on average.
    let probabilities = FirstPassage {
        target: 0.50,
        stop: 0.35,
        timeout: 0.15,
    };
    let timeout_gross = 2.0 / 10_000.0 * figures.entry_notional_quote;
    let utility = expected_net_utility_bps(&figures, probabilities, timeout_gross).unwrap();
    close(utility, 0.50 * 25.994 - 0.35 * 22.997 - 0.15 * 5.005, 0.01);
    close(utility, 4.2, 0.05);
}

#[test]
fn utility_rejects_probabilities_that_are_not_a_distribution() {
    let figures = compute_figures(&golden_terms(), &FixedImpact(NO_IMPACT)).unwrap();
    for (target, stop, timeout) in [
        (0.5, 0.5, 0.5),
        (0.6, 0.5, -0.1),
        (f64::NAN, 0.5, 0.5),
        (0.2, 0.2, 0.2),
    ] {
        let probabilities = FirstPassage {
            target,
            stop,
            timeout,
        };
        assert_eq!(
            expected_net_utility_bps(&figures, probabilities, 0.0),
            Err(UtilityError::InvalidProbabilities)
        );
    }
    let sure = FirstPassage {
        target: 1.0,
        stop: 0.0,
        timeout: 0.0,
    };
    close(
        expected_net_utility_bps(&figures, sure, 0.0).unwrap(),
        figures.target.net_bps,
        1e-9,
    );
    assert_eq!(
        expected_net_utility_bps(&figures, sure, f64::INFINITY),
        Err(UtilityError::NonFinite)
    );
}

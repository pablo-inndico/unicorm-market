#![cfg(test)]
use crate::test_support::{close, golden_terms};
use crate::{BookDepthImpact, BookLevel, compute_figures, sweep_impact};
use v2_risk_contracts::{DepthImpact, ImpactQuery, ImpactSource, PlanBuildError};

fn level(price: f64, quantity: f64) -> BookLevel {
    BookLevel { price, quantity }
}
fn asks() -> Vec<BookLevel> {
    vec![
        level(100_000.5, 0.010),
        level(100_001.0, 0.020),
        level(100_003.0, 1.0),
    ]
}
fn bids() -> Vec<BookLevel> {
    vec![level(99_999.5, 0.050), level(99_998.0, 0.500)]
}
fn quote(impact: DepthImpact) -> f64 {
    match impact {
        DepthImpact::Available { quote } => quote,
        DepthImpact::Unavailable => panic!("impact unavailable"),
    }
}

#[test]
fn quantity_inside_the_best_level_has_zero_impact() {
    assert_eq!(
        sweep_impact(&asks(), 0.010),
        DepthImpact::Available { quote: 0.0 }
    );
    assert_eq!(
        sweep_impact(&bids(), 0.050),
        DepthImpact::Available { quote: 0.0 }
    );
}

#[test]
fn sweep_charges_each_fill_its_distance_from_the_best_price() {
    // 0.010 at best, 0.020 at +0.5, 0.005 at +2.5.
    close(
        quote(sweep_impact(&asks(), 0.035)),
        0.020 * 0.5 + 0.005 * 2.5,
        1e-12,
    );
    // Bids: 0.050 at best, 0.030 at -1.5.
    close(quote(sweep_impact(&bids(), 0.080)), 0.030 * 1.5, 1e-12);
}

#[test]
fn impact_is_monotone_and_convex_in_quantity() {
    let mut previous = 0.0;
    let mut previous_step = 0.0;
    for n in 1..=40 {
        let impact = quote(sweep_impact(&asks(), n as f64 * 0.005));
        let step = impact - previous;
        assert!(step >= -1e-12 && step >= previous_step - 1e-12, "n {n}");
        previous = impact;
        previous_step = step;
    }
}

#[test]
fn shallow_empty_or_malformed_book_is_unavailable_not_zero() {
    assert_eq!(
        sweep_impact(&asks(), 1.031),
        DepthImpact::Unavailable,
        "deeper than the book"
    );
    assert_eq!(sweep_impact(&[], 0.001), DepthImpact::Unavailable);
    assert_eq!(sweep_impact(&asks(), 0.0), DepthImpact::Unavailable);
    assert_eq!(sweep_impact(&asks(), f64::NAN), DepthImpact::Unavailable);
    for bad in [
        vec![level(f64::NAN, 1.0)],
        vec![level(100.0, -1.0), level(101.0, 5.0)],
        vec![level(0.0, 1.0)],
        vec![level(100.0, 0.001), level(f64::INFINITY, 5.0)],
    ] {
        assert_eq!(sweep_impact(&bad, 0.002), DepthImpact::Unavailable);
    }
}

#[test]
fn buying_sweeps_asks_and_selling_sweeps_bids() {
    let (bids, asks) = (bids(), asks());
    let book = BookDepthImpact {
        bids: &bids,
        asks: &asks,
    };
    let query = |buys_base| ImpactQuery {
        quantity: 0.060,
        reference_price: 100_000.0,
        buys_base,
    };
    close(
        quote(book.taker_impact(query(true))),
        0.020 * 0.5 + 0.030 * 2.5,
        1e-12,
    );
    close(quote(book.taker_impact(query(false))), 0.010 * 1.5, 1e-12);
}

#[test]
fn cost_plan_incorporates_the_owner_value_unchanged() {
    let (bids, asks) = (bids(), asks());
    let book = BookDepthImpact {
        bids: &bids,
        asks: &asks,
    };
    // Golden long of 0.030 BTC: the stop leg sells through bids, inside the best level.
    let figures = compute_figures(&golden_terms(), &book).unwrap();
    assert_eq!(figures.stop.impact_quote, 0.0);
    let thin = [level(99_999.5, 0.010), level(99_990.0, 5.0)];
    let thin_book = BookDepthImpact {
        bids: &thin,
        asks: &asks,
    };
    let figures = compute_figures(&golden_terms(), &thin_book).unwrap();
    close(
        figures.stop.impact_quote,
        (figures.quantity - 0.010) * 9.5,
        1e-9,
    );
    assert!(figures.worst_case_loss_quote <= figures.loss_budget_quote);
    let empty = BookDepthImpact {
        bids: &[],
        asks: &asks,
    };
    assert_eq!(
        compute_figures(&golden_terms(), &empty),
        Err(PlanBuildError::FootprintUnavailable)
    );
}

#[test]
fn one_canonical_sweep_per_side_and_fitted_quantity_across_route_prices() {
    use crate::depth_impact::SWEEPS;
    let (bids, asks) = (bids(), asks());
    let cached = BookDepthImpact {
        bids: &bids,
        asks: &asks,
    }
    .cached();
    let start = SWEEPS.get();
    for (step, quantity) in [0.06, 0.08, 5.0].into_iter().enumerate() {
        for price in [100_000.0, 99_000.0, 101_000.0] {
            for buys_base in [true, false] {
                let value = cached.taker_impact(ImpactQuery {
                    quantity,
                    reference_price: price,
                    buys_base,
                });
                assert_eq!(value == DepthImpact::Unavailable, quantity == 5.0);
            }
        }
        assert_eq!(SWEEPS.get() - start, 2 * (step + 1));
    }
}

//! One frozen input per decision instant, on the exchange clock.
use std::sync::Arc;

use v2_operation_settings::{OperationCandidate, OperationSnapshot};
use v2_runtime_core::{BookValidity, EvidenceSnapshot, MarketStateSnapshot};

use crate::DecisionInput;
use crate::edge_spec::{T0, book, quote};

pub(crate) fn settings(text: &str) -> Arc<OperationSnapshot> {
    OperationCandidate::parse(text).unwrap().accept(1).unwrap()
}

pub(crate) fn market() -> MarketStateSnapshot {
    book(
        &[(99.98, 2.0), (99.93, 1.0)],
        &[(100.02, 3.0), (100.08, 9.0)],
    )
}

/// Evidence leaning up: buyers aggress, bids build, shorts are liquidated.
pub(crate) fn evidence() -> EvidenceSnapshot {
    use v2_runtime_core::MeasurementUnit::{BasisPoints, Ratio};
    let mut evidence = EvidenceSnapshot::unavailable();
    crate::edge_spec::put(
        &mut evidence.executed_flow,
        "buy_sell_imbalance",
        Some(0.6),
        Ratio,
    );
    crate::edge_spec::put(
        &mut evidence.executed_flow,
        "side_persistence",
        Some(0.4),
        Ratio,
    );
    crate::edge_spec::put(
        &mut evidence.spot_perpetual,
        "divergence_bps",
        Some(4.0),
        BasisPoints,
    );
    quote(&mut evidence.liquidity, "multi_level_ofi_quote", 30.0);
    quote(&mut evidence.liquidity, "depth_addition_quote", 70.0);
    quote(&mut evidence.liquidity, "depth_reduction_quote", 40.0);
    quote(
        &mut evidence.forced_flow,
        "observed_buy_liquidation_quote",
        900.0,
    );
    quote(
        &mut evidence.forced_flow,
        "observed_sell_liquidation_quote",
        100.0,
    );
    evidence
}

#[test]
fn the_instant_is_the_latest_exchange_time_of_what_was_read_under_the_settings_used() {
    let settings = settings("direction.mode = measure");
    let mut evidence = evidence();
    evidence.spot_perpetual.event_time_us = T0 + 7;
    evidence.derivatives.event_time_us = T0 + 900;
    let input = DecisionInput::freeze(&market(), &evidence, T0 + 50_000, &settings);
    // The spot family is ahead of the book; an unread family does not count.
    assert_eq!(input.instant().exchange_time_us(), T0 + 7);
    assert_eq!(
        input.instant().settings_fingerprint(),
        settings.fingerprint()
    );
    let _ = BookValidity::Valid;
}

#[test]
fn the_book_is_judged_on_the_receive_clock_and_only_a_valid_book_gives_a_midpoint() {
    let settings = settings("direction.mode = measure");
    // The book was received at T0 + 40 ms and goes stale after
    // `intake.book_stale_after_us`, three seconds unless set.
    let fresh = DecisionInput::freeze(&market(), &evidence(), T0 + 3_040_000, &settings);
    assert_eq!(fresh.book(), BookValidity::Valid);
    assert_eq!(fresh.midpoint(), Some(100.0));
    assert_eq!(fresh.bands().len(), 4);
    let stale = DecisionInput::freeze(&market(), &evidence(), T0 + 3_040_001, &settings);
    assert_eq!(stale.book(), BookValidity::Stale);
    let strict = crate::fixtures::settings("intake.book_stale_after_us = 1000000");
    let sooner = DecisionInput::freeze(&market(), &evidence(), T0 + 1_040_001, &strict);
    assert_eq!(sooner.book(), BookValidity::Stale);
    assert_eq!((stale.midpoint(), stale.bands().len()), (None, 0));
    let mut gapped = market();
    gapped.validity = BookValidity::GapDetected;
    let broken = DecisionInput::freeze(&gapped, &evidence(), T0 + 50_000, &settings);
    assert_eq!(broken.book(), BookValidity::GapDetected);
    assert_eq!(broken.midpoint(), None);
}

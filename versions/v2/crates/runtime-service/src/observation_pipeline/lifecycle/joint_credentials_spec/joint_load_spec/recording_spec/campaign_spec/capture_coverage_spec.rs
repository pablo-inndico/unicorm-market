//! Fact-population accounting is separate from healthy capture coverage.
use v2_market_observation::ObservationFamily as F;

pub(super) fn ordinary_fact_capture_error(
    family: F,
    recorded: u64,
    dropped: u64,
    unbound: u64,
    expected: u64,
) -> Option<String> {
    if recorded + dropped + unbound != expected {
        return Some(format!(
            "capture population {family:?}: records={recorded} drops={dropped} observed_unbound={unbound} expected={expected}"
        ));
    }
    if family != F::ExecutedTrade && unbound != 0 {
        return Some(format!(
            "healthy fact capture coverage unavailable {family:?}: observed_unbound={unbound}; balanced counts do not establish completeness"
        ));
    }
    None
}

#[test]
fn balanced_unbound_reference_is_not_healthy_capture() {
    assert!(
        ordinary_fact_capture_error(F::ReferencePrice, 0, 0, 1, 1).is_some(),
        "reconciled Unbound is unavailable coverage, never healthy complete capture"
    );
}

#[test]
fn healthy_bound_population_and_injected_trade_loss_keep_their_scopes() {
    assert!(ordinary_fact_capture_error(F::ReferencePrice, 1, 0, 0, 1).is_none());
    // Trade is deliberately partial; this checks counts, not replay authority.
    assert!(ordinary_fact_capture_error(F::ExecutedTrade, 1, 1, 0, 2).is_none());
}

#[test]
fn missing_population_fails_even_without_unbound() {
    assert!(ordinary_fact_capture_error(F::ReferencePrice, 1, 0, 0, 2).is_some());
    assert!(ordinary_fact_capture_error(F::ExecutedTrade, 1, 1, 0, 3).is_some());
}

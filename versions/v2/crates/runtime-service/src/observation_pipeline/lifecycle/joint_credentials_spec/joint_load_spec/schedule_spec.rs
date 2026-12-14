//! Original numerical workload, independent of wall-clock pacing and payload construction.
use v2_market_observation::ObservationFamily as F;
pub(super) const DURATION_MS: u64 = 60_000;
pub(super) const BURST_START_MS: u64 = 30_000;
pub(super) const BURST_END_MS: u64 = 35_000;

pub(super) fn due(family: F, tick_ms: u64) -> u64 {
    assert!(tick_ms < DURATION_MS);
    let multiplier = if (BURST_START_MS..BURST_END_MS).contains(&tick_ms) {
        2
    } else {
        1
    };
    let count = match family {
        F::ExecutedTrade => 20,
        F::RpiDepth => 1,
        F::ReferencePrice | F::ForcedLiquidation => u64::from(tick_ms.is_multiple_of(5)),
        F::CurrentOpenInterest
        | F::HistoricalOpenInterest
        | F::GlobalAccountRatio
        | F::TopTraderAccountRatio
        | F::TopTraderPositionRatio
        | F::FundingPolicy
        | F::ProviderBasis => u64::from(tick_ms.is_multiple_of(100)),
        F::DerivedMetric => 0,
    };
    count * multiplier
}

#[test]
fn declared_sixty_second_mix_and_burst_preserve_every_rate_row() {
    for family in F::ALL {
        let expected = match family {
            F::ExecutedTrade => 1_300_000,
            F::RpiDepth => 65_000,
            F::ReferencePrice | F::ForcedLiquidation => 13_000,
            F::DerivedMetric => 0,
            _ => 650,
        };
        let total: u64 = (0..DURATION_MS).map(|tick| due(family, tick)).sum();
        assert_eq!(
            total, expected,
            "wrong original9.5 family count: {family:?}"
        );
        assert_eq!(due(family, BURST_START_MS), 2 * due(family, 0));
        assert_eq!(due(family, BURST_END_MS), due(family, 0));
    }
    // Both short declared source bursts and the combined five-second burst
    // remain explicit; derived values are never emitted as provider inputs.
    assert_eq!(BURST_END_MS - BURST_START_MS, 5_000);
}

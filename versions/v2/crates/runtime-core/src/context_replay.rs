use crate::{
    ContextAggregator, ContextWindowPolicy, DurationMicros, MarketStateSnapshot, OperationProfile,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HorizonCoverage {
    pub operation_horizon_us: DurationMicros,
    pub fast_window_us: DurationMicros,
    pub slow_window_us: DurationMicros,
    pub fast_ready_observations: u64,
    pub slow_ready_observations: u64,
    pub candidate_observations: u64,
    pub net_value_observations: u64,
    pub signal_life_us: DurationMicros,
}

/// Replays canonical observations through candidate policies without selecting
/// a horizon or creating entry authority.
#[must_use]
pub fn measure_horizon_coverage(
    events: &[(u64, MarketStateSnapshot, Option<f64>)],
    horizons_us: &[DurationMicros],
) -> Vec<HorizonCoverage> {
    horizons_us
        .iter()
        .copied()
        .map(|horizon| {
            let policy = ContextWindowPolicy::from_operation_horizon(horizon);
            let profile = OperationProfile::from_policy(policy, 0.0, 0.0, 0.0);
            let mut aggregator = ContextAggregator::new(policy, profile);
            let mut fast_ready_observations = 0;
            let mut slow_ready_observations = 0;
            for (at_us, market, fallback_price) in events {
                let snapshot = aggregator.update(*at_us, market, *fallback_price);
                fast_ready_observations += u64::from(snapshot.fast.ready);
                slow_ready_observations += u64::from(snapshot.slow.ready);
            }
            let snapshot = aggregator.snapshot();
            HorizonCoverage {
                operation_horizon_us: horizon,
                fast_window_us: policy.fast_window_us,
                slow_window_us: policy.slow_window_us,
                fast_ready_observations,
                slow_ready_observations,
                candidate_observations: snapshot.candidate_observations,
                net_value_observations: snapshot.net_value_observations,
                signal_life_us: snapshot.signal_life_us,
            }
        })
        .collect()
}

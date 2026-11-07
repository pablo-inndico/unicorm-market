use super::*;
use crate::{BookDepth, BookLevel, BookValidity, SettingsCandidate, SettingsPort};

fn market(at: u64, bid_quantity: f64, ask_quantity: f64) -> MarketStateSnapshot {
    MarketStateSnapshot {
        symbol: "BTCUSDT".to_owned(),
        depth: BookDepth::L1,
        validity: BookValidity::Valid,
        last_update_id: at,
        last_exchange_time_us: at,
        last_receive_time_us: at,
        bids: vec![BookLevel {
            price: 100.0,
            quantity: bid_quantity,
        }]
        .into(),
        asks: vec![BookLevel {
            price: 101.0,
            quantity: ask_quantity,
        }]
        .into(),
        gap_count: 0,
        update_count: at,
        ..MarketStateSnapshot::default()
    }
}

#[test]
fn bounded_windows_are_not_ready_before_their_time_coverage_exists() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let mut aggregator = ContextAggregator::unavailable(policy);
    let first = aggregator.update(5_000_000, &market(1, 2.0, 1.0), None);
    let mut second = first.clone();
    for index in 2..=25 {
        second = aggregator.update(index * 5_000_000, &market(index, 2.0, 1.0), None);
    }
    assert!(!first.fast.ready);
    assert!(second.fast.ready);
    assert!(!second.slow.ready);
    assert_eq!(second.slow.coverage_bps, 333);
    assert_eq!(second.fast.sample_coverage_bps, 10_000);
}

#[test]
fn slow_context_measures_persistence_without_becoming_directional_authority() {
    let policy = ContextWindowPolicy::from_operation_horizon(20_000_000);
    let profile = OperationProfile::from_policy(policy, 5.0, 5.0, 2.0);
    let mut aggregator = ContextAggregator::new(policy, profile);
    let mut snapshot = ContextSnapshot {
        policy,
        fast: ContextFeatures::unavailable(policy.fast_window_us),
        slow: ContextFeatures::unavailable(policy.slow_window_us),
        signal_life_us: 0,
        candidate_observations: 0,
        net_value_observations: 0,
        barrier_status: "UNAVAILABLE",
        payoff_status: "UNAVAILABLE",
        explicit_cost_bps: 0.0,
        uncertainty_bps: 0.0,
        conservative_cost_bps: 0.0,
        cadence_us: policy.decision_cadence_us,
        last_sample_index: None,
        last_tick_us: 0,
        expected_samples: 0,
        observed_samples: 0,
        missing_samples: 0,
        late_samples: 0,
        latest_source_age_us: 0,
        source_revision: 0,
        source_fingerprint: 0,
    };
    for second in 0..=15 {
        snapshot = aggregator.update(
            (second * 1_000_000) + 1_000_000,
            &market(second + 1, 2.0, 1.0),
            None,
        );
    }
    assert!(snapshot.candidate_observations > 0);
    assert!(snapshot.signal_life_us >= 15_000_000);
    assert_eq!(snapshot.barrier_status, "UNAVAILABLE");
    assert_eq!(snapshot.net_value_observations, 0);
}

#[test]
fn replay_comparison_reports_coverage_without_picking_a_winner() {
    let events = (0..=20)
        .map(|second| {
            (
                (second * 1_000_000) + 1_000_000,
                market(second + 1, 2.0, 1.0),
                None,
            )
        })
        .collect::<Vec<_>>();
    let coverage = measure_horizon_coverage(&events, &[20_000_000, 600_000_000]);
    assert_eq!(coverage.len(), 2);
    assert!(coverage[0].fast_ready_observations > 0);
    assert_eq!(coverage[0].net_value_observations, 0);
    assert_eq!(coverage[1].slow_ready_observations, 0);
    assert_eq!(coverage[0].operation_horizon_us, 20_000_000);
}

#[test]
fn ten_minute_policy_samples_by_time_not_event_count() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    assert_eq!(policy.decision_cadence_us, 5_000_000);
    let mut aggregator = ContextAggregator::unavailable(policy);
    for _ in 0..100 {
        aggregator.sample_at(5_000_000, &market(1, 2.0, 1.0), None);
    }
    let burst = aggregator.snapshot();
    assert_eq!(burst.observed_samples, 1);
    assert_eq!(burst.late_samples, 0);

    aggregator.sample_at(20_000_000, &market(2, 2.0, 1.0), None);
    let gap = aggregator.snapshot();
    assert_eq!(gap.expected_samples, 4);
    assert_eq!(gap.observed_samples, 2);
    assert_eq!(gap.missing_samples, 2);
}

#[test]
fn declared_sixty_minute_slow_window_can_become_ready_with_bounded_capacity() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let mut aggregator = ContextAggregator::unavailable(policy);
    for index in 1..=721_u64 {
        aggregator.sample_at(
            index * policy.decision_cadence_us,
            &market(index, 2.0, 1.0),
            None,
        );
    }
    let snapshot = aggregator.snapshot();
    assert!(snapshot.fast.ready);
    assert!(snapshot.slow.ready);
    assert_eq!(snapshot.slow.observations, 721);
    assert_eq!(snapshot.slow.sample_coverage_bps, 10_000);
    assert_eq!(snapshot.missing_samples, 0);
}

#[test]
fn late_tick_cannot_rewrite_a_published_sample() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let mut aggregator = ContextAggregator::unavailable(policy);
    aggregator.sample_at(10_000_000, &market(1, 2.0, 1.0), None);
    let before = aggregator.snapshot();
    aggregator.sample_at(5_000_000, &market(2, 9.0, 1.0), None);
    let after = aggregator.snapshot();
    assert_eq!(after.last_tick_us, before.last_tick_us);
    assert_eq!(after.observed_samples, before.observed_samples);
    assert_eq!(after.late_samples, before.late_samples + 1);
}

#[test]
fn remote_clock_skew_does_not_reject_locally_causal_book_state() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let mut aggregator = ContextAggregator::unavailable(policy);
    let mut state = market(4_900_000, 2.0, 1.0);
    state.last_exchange_time_us = 5_100_000;
    state.last_receive_time_us = 4_950_000;

    let snapshot = aggregator.sample_at(5_000_000, &state, None);

    assert_eq!(snapshot.observed_samples, 1);
    assert_eq!(snapshot.latest_source_age_us, 50_000);
    assert_eq!(snapshot.late_samples, 0);
}

#[test]
fn full_window_replay_is_deterministic_and_bounded_during_bursts_and_timer_delay() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let started = std::time::Instant::now();
    let replay = || {
        let mut aggregator = ContextAggregator::unavailable(policy);
        for index in 1..=721_u64 {
            if index == 360 {
                continue;
            }
            let tick = index * policy.decision_cadence_us;
            for _ in 0..20 {
                aggregator.sample_at(tick, &market(tick, 2.0, 1.0), None);
            }
        }
        aggregator.snapshot()
    };

    let first = replay();
    let second = replay();
    assert_eq!(first, second);
    assert_eq!(first.expected_samples, 721);
    assert_eq!(first.observed_samples, 720);
    assert_eq!(first.missing_samples, 1);
    assert_eq!(first.slow.observations, 720);
    assert!(first.slow.ready);
    eprintln!(
        "full_window_replay_benchmark samples=14420x2 elapsed_us={}",
        started.elapsed().as_micros()
    );
}

#[test]
fn missing_current_market_state_revokes_ready_context_without_carrying_freshness() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let mut aggregator = ContextAggregator::unavailable(policy);
    for index in 1..=721_u64 {
        let tick = index * policy.decision_cadence_us;
        aggregator.sample_at(tick, &market(tick, 2.0, 1.0), None);
    }
    assert!(aggregator.snapshot().slow.ready);

    let next_tick = 722 * policy.decision_cadence_us;
    let mut unavailable = market(next_tick - policy.decision_cadence_us, 2.0, 1.0);
    unavailable.validity = BookValidity::Stale;
    let snapshot = aggregator.sample_at(next_tick, &unavailable, None);

    assert_eq!(snapshot.observed_samples, 721);
    assert_eq!(snapshot.missing_samples, 1);
    assert_eq!(snapshot.latest_source_age_us, policy.decision_cadence_us);
    assert!(!snapshot.fast.ready);
    assert!(!snapshot.slow.ready);
    assert!(!snapshot.fast.valid_book);
    assert!(!snapshot.slow.valid_book);
}

#[test]
fn restart_warms_from_new_causal_state_instead_of_claiming_old_coverage() {
    let policy = ContextWindowPolicy::from_operation_horizon(600_000_000);
    let mut before_restart = ContextAggregator::unavailable(policy);
    for index in 1..=100_u64 {
        let tick = index * policy.decision_cadence_us;
        before_restart.sample_at(tick, &market(tick, 2.0, 1.0), None);
    }
    assert!(before_restart.snapshot().fast.ready);

    let mut restarted = ContextAggregator::unavailable(policy);
    let tick = 101 * policy.decision_cadence_us;
    let snapshot = restarted.sample_at(tick, &market(tick, 2.0, 1.0), None);
    assert_eq!(snapshot.expected_samples, 1);
    assert_eq!(snapshot.observed_samples, 1);
    assert_eq!(snapshot.fast.observations, 1);
    assert!(!snapshot.fast.ready);
    assert!(!snapshot.slow.ready);
}

#[test]
fn settings_reapply_preserves_context_only_for_the_same_market_and_temporal_policy() {
    let settings = SettingsPort::new();
    let first = settings
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("initial settings");
    let mut aggregator = ContextAggregator::from_settings(Some(first));
    let initial_policy = aggregator.snapshot().policy;
    aggregator.sample_at(5_000_000, &market(5_000_000, 2.0, 1.0), None);

    let mut economics_only = SettingsCandidate::minimal("BTCUSDT");
    economics_only.leverage = 2.0;
    let second = settings.apply(economics_only).expect("economics settings");
    let second_revision = second.revision();
    aggregator.apply_settings_snapshot(second);
    assert_eq!(aggregator.snapshot().observed_samples, 1);
    assert_eq!(aggregator.snapshot().source_revision, second_revision);

    let mut new_policy = SettingsCandidate::minimal("BTCUSDT");
    new_policy.operation_horizon_us = 1_200_000_000;
    let third = settings.apply(new_policy).expect("temporal settings");
    aggregator.apply_settings_snapshot(third);
    let reset = aggregator.snapshot();
    assert_eq!(reset.observed_samples, 0);
    assert_eq!(reset.expected_samples, 0);
    assert_ne!(reset.policy, initial_policy);
}

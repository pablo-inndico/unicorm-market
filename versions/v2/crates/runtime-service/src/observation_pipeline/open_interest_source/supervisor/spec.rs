use v2_market_data_binance::{
    HistoricalOpenInterestStatus, SampledWorkerReason, SampledWorkerState, SampledWorkerStatus,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort};

use super::{
    HistoricalSourceTotals, HistoryPlanPublishOutcome, HistorySupervisorStatus,
    OpenInterestHistoryPlan, OpenInterestHistorySupervisor,
};

fn worker(
    generation: u64,
    requests: u64,
    rate_limits: u64,
    dropped_rows: u64,
) -> HistoricalOpenInterestStatus {
    HistoricalOpenInterestStatus {
        worker: SampledWorkerStatus {
            family: "historical_open_interest",
            state: SampledWorkerState::Healthy,
            reason: SampledWorkerReason::None,
            source_revision: 1,
            source_fingerprint: 2,
            sampler_generation: generation,
            request_sequence: requests,
            requests,
            provider_weight: 0,
            rate_limits,
            queue_depth: 0,
            queue_high_water: usize::from(requests > 0),
            dropped_outputs: 0,
            backoff_us: 0,
            unavailable_reason: None,
        },
        dropped_rows,
        queue_capacity: 32,
    }
}

#[test]
fn cumulative_quality_survives_worker_generation_restart() {
    let mut totals = HistoricalSourceTotals::default();
    totals.retire(&worker(1, 100, 3, 4));

    assert_eq!(totals.combined(Some(&worker(2, 5, 1, 2))), (105, 4, 6));
}

fn settings(pair: &str, enabled: bool) -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal(pair);
    candidate
        .observation_policy
        .historical_open_interest_sampler = enabled;
    port.apply(candidate).expect("settings")
}

#[test]
fn provenance_rotation_keeps_the_same_transport_key() {
    let first = settings("BTCUSDT", true);
    let port = SettingsPort::new();
    let mut candidate = first.candidate().clone();
    candidate.leverage = 2.0;
    let second = port.apply(candidate).expect("rotated settings");

    assert_eq!(
        OpenInterestHistoryPlan::new(first, None).key(),
        OpenInterestHistoryPlan::new(second, None).key()
    );
    assert_ne!(
        OpenInterestHistoryPlan::new(settings("BTCUSDT", true), None).key(),
        OpenInterestHistoryPlan::new(settings("ETHUSDT", true), None).key()
    );
}

#[test]
fn start_failure_is_distinct_from_failure_after_a_successful_start() {
    assert!(super::is_start_failure(true, false, false));
    assert!(!super::is_start_failure(true, false, true));
    assert!(!super::is_start_failure(true, true, true));
    assert!(!super::is_start_failure(false, false, false));
}

#[test]
fn supervisor_status_equality_requires_the_exact_settings_authority() {
    let shared = settings("BTCUSDT", true);
    let same_values = settings("BTCUSDT", true);
    let first = HistorySupervisorStatus {
        enabled: true,
        settings: Some(shared.clone()),
        ..HistorySupervisorStatus::default()
    };
    let same_authority = HistorySupervisorStatus {
        settings: Some(shared),
        ..first.clone()
    };
    let different_authority = HistorySupervisorStatus {
        settings: Some(same_values),
        ..first.clone()
    };

    assert_eq!(first, same_authority);
    assert_ne!(first, different_authority);
}

#[test]
fn history_transport_key_changes_only_for_its_real_lifecycle_inputs() {
    let baseline = settings("BTCUSDT", true);
    let baseline_key = OpenInterestHistoryPlan::new(baseline.clone(), None).key();

    let port = SettingsPort::new();
    let mut unrelated = baseline.candidate().clone();
    unrelated.leverage = 2.0;
    unrelated.open_interest_freshness_us += 1;
    unrelated.open_interest_poll_us += 1;
    let unrelated = port.apply(unrelated).expect("unrelated settings");
    assert_eq!(
        baseline_key,
        OpenInterestHistoryPlan::new(unrelated, None).key(),
        "historical OI uses the fixed provider period, not the current-OI poll cadence"
    );

    let mut disabled = baseline.candidate().clone();
    disabled.observation_policy.historical_open_interest_sampler = false;
    let disabled = port.apply(disabled).expect("disabled history");
    assert_ne!(
        baseline_key,
        OpenInterestHistoryPlan::new(disabled, None).key()
    );

    let mut backoff = baseline.candidate().clone();
    backoff.recovery_backoff_us += 1;
    let backoff = port.apply(backoff).expect("history backoff");
    assert_ne!(
        baseline_key,
        OpenInterestHistoryPlan::new(backoff, None).key()
    );
}

#[test]
fn disabled_plan_is_published_without_starting_a_network_source() {
    let supervisor = OpenInterestHistorySupervisor::start().expect("supervisor");
    let plan = OpenInterestHistoryPlan::new(settings("BTCUSDT", false), None);
    let published = (0..1_000).any(|_| {
        let outcome = supervisor.try_publish(plan.clone());
        std::thread::yield_now();
        matches!(
            outcome,
            HistoryPlanPublishOutcome::Published | HistoryPlanPublishOutcome::Replaced
        )
    });
    assert!(published, "latest-plan mailbox remained contended");
}

#[test]
fn refused_history_mailbox_is_post_commit_maintenance_and_only_latest_pending_target_is_retried() {
    use crate::observation_pipeline::{ObservationPipeline, plan::InstallOutcome};
    use std::sync::Arc;
    let pipeline = ObservationPipeline::new();
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let a = port.apply(candidate.clone()).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !pipeline.apply_settings(a.clone()) || !pipeline.ordinary_ready_for_test(&a) {
        assert!(std::time::Instant::now() < deadline, "initial activation");
        std::thread::yield_now();
    }
    let source_a = pipeline.active_ingress_for_test();
    let held = pipeline
        .open_interest_history_supervisor
        .mailbox
        .latest
        .lock()
        .unwrap();
    candidate.leverage = 2.0;
    let b = port.apply(candidate.clone()).unwrap();
    assert!(matches!(
        pipeline.install_settings(b),
        InstallOutcome::Pending
    ));
    candidate.leverage = 3.0;
    let c = port.apply(candidate).unwrap();
    assert!(matches!(
        pipeline.install_settings(c.clone()),
        InstallOutcome::Pending
    ));
    {
        let plan = pipeline.active.read().unwrap();
        let plan = plan.as_ref().unwrap();
        assert!(Arc::ptr_eq(&plan.settings, &c));
        assert_eq!(plan.acknowledgements & 4, 0);
        assert!(plan.active.is_none());
    }
    drop(held);
    loop {
        assert!(pipeline.apply_settings(c.clone()));
        if pipeline
            .active
            .read()
            .unwrap()
            .as_ref()
            .unwrap()
            .acknowledgements
            & 4
            != 0
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "latest post-commit mailbox retry"
        );
        std::thread::yield_now();
    }
    drop(source_a);
    loop {
        pipeline.apply_settings(c.clone());
        if pipeline.ordinary_ready_for_test(&c) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "C activation after A destruction"
        );
        std::thread::yield_now();
    }
    let plan = pipeline.active.read().unwrap();
    assert!(Arc::ptr_eq(&plan.as_ref().unwrap().settings, &c));
    assert!(plan.as_ref().unwrap().active.is_some());
}

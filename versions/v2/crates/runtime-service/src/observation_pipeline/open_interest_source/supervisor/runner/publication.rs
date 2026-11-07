use super::{
    HistoricalSourceTotals, HistorySupervisorStatus, OpenInterestHistoryPlan, WorkerGeneration,
    is_start_failure,
};
use crate::observation_pipeline::mapper;
use std::sync::RwLock;
use v2_market_data_binance::HistoricalOpenInterestSampler;

pub(super) fn publish_status(
    target: &RwLock<HistorySupervisorStatus>,
    generation: WorkerGeneration,
    sampler: Option<&HistoricalOpenInterestSampler>,
    last_failed_worker: Option<&v2_market_data_binance::HistoricalOpenInterestStatus>,
    plan: Option<&OpenInterestHistoryPlan>,
    quality_sequence: &mut u64,
    totals: HistoricalSourceTotals,
) {
    let enabled = plan.is_some_and(|plan| {
        plan.settings
            .candidate()
            .observation_policy
            .historical_open_interest_sampler
    });
    let active_status = sampler.map(HistoricalOpenInterestSampler::status);
    let (requests, rate_limits, dropped_rows) = totals.combined(active_status.as_ref());
    let mut next = HistorySupervisorStatus {
        enabled,
        generation: generation.id,
        start_failed: is_start_failure(enabled, sampler.is_some(), generation.ever_started),
        settings: plan.map(|plan| plan.settings.clone()),
        worker: active_status.or_else(|| last_failed_worker.cloned()),
        requests,
        rate_limits,
        dropped_rows,
        retirement: Default::default(),
    };
    let writable = match target.try_write() {
        Ok(status) => Some(status),
        Err(std::sync::TryLockError::Poisoned(poison)) => Some(poison.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    };
    let changed = writable.is_some_and(|mut status| {
        next.retirement = status.retirement.clone();
        if *status == next {
            return false;
        }
        *status = next.clone();
        true
    });
    if changed && let Some(plan) = plan {
        *quality_sequence = quality_sequence.saturating_add(1).max(1);
        if let Some(observation) = super::super::super::map_history_quality(
            &next,
            &plan.settings,
            *quality_sequence,
            crate::now_us(),
        ) && let Some(item) = mapper::direct_work_item(observation, &plan.settings)
            && let Some(ingress) = plan.ingress.as_ref()
        {
            let _ = ingress.try_publish(item);
        }
    }
}

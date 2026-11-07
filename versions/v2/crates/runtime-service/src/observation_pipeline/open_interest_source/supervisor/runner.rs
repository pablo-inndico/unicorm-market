use std::{
    sync::{Arc, RwLock, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

use v2_market_data_binance::HistoricalOpenInterestSampler;

use super::retirement::{RetirementReason, retire_active};
use super::{
    HistoricalSourceTotals, HistorySupervisorStatus, HistoryTransportKey, Mailbox,
    OpenInterestHistoryPlan, is_start_failure,
    transport::{publish_batch, start_sampler},
};
mod publication;
use publication::publish_status;
#[cfg(test)]
mod loss_spec;

mod projection;
use projection::retry_projection_update;

#[derive(Clone, Copy)]
struct WorkerGeneration {
    id: u64,
    ever_started: bool,
}

pub(super) fn supervise(
    mailbox: Arc<Mailbox>,
    running: Arc<AtomicBool>,
    status: Arc<RwLock<HistorySupervisorStatus>>,
) {
    let mut active: Option<HistoricalOpenInterestSampler> = None;
    let mut active_key: Option<HistoryTransportKey> = None;
    let mut target: Option<OpenInterestHistoryPlan> = None;
    let mut generation = 0_u64;
    let mut quality_sequence = 0_u64;
    let mut last_status_publish = Instant::now();
    let mut restart_after: Option<Instant> = None;
    let mut ever_started = false;
    let mut last_failed_worker = None;
    let mut projection_update_pending = false;
    let mut totals = HistoricalSourceTotals::default();
    while running.load(std::sync::atomic::Ordering::Acquire) {
        retry_projection_update(
            active.as_ref(),
            target.as_ref(),
            &mut projection_update_pending,
        );
        if let Some(plan) = take_latest(&mailbox, &running) {
            apply_plan(
                plan,
                &mut active,
                &mut active_key,
                &mut target,
                &mut generation,
                &mut restart_after,
                &mut ever_started,
                &mut last_failed_worker,
                &status,
                &mut quality_sequence,
                &mut projection_update_pending,
                &mut totals,
                start_sampler,
            );
        }
        if let Some(failed) = poll_active(
            &mut active,
            target.as_ref(),
            &mut restart_after,
            active_key.as_ref(),
            &mut totals,
            &status,
            &mut quality_sequence,
        ) {
            last_failed_worker = Some(failed);
        }
        restart_if_due(
            &mut active,
            target.as_ref(),
            &mut generation,
            &mut restart_after,
            &mut ever_started,
            &mut last_failed_worker,
        );
        if last_status_publish.elapsed() >= Duration::from_millis(100) {
            publish_status(
                &status,
                WorkerGeneration {
                    id: generation,
                    ever_started,
                },
                active.as_ref(),
                last_failed_worker.as_ref(),
                target.as_ref(),
                &mut quality_sequence,
                totals,
            );
            last_status_publish = Instant::now();
        }
        thread::sleep(Duration::from_millis(1));
    }
    retire_active(
        &mut active,
        target.as_ref(),
        totals,
        &status,
        &mut quality_sequence,
        RetirementReason::SupervisorStop,
    );
}

#[allow(clippy::too_many_arguments)]
fn apply_plan(
    plan: OpenInterestHistoryPlan,
    active: &mut Option<HistoricalOpenInterestSampler>,
    active_key: &mut Option<HistoryTransportKey>,
    target: &mut Option<OpenInterestHistoryPlan>,
    generation: &mut u64,
    restart_after: &mut Option<Instant>,
    ever_started: &mut bool,
    last_failed_worker: &mut Option<v2_market_data_binance::HistoricalOpenInterestStatus>,
    status: &RwLock<HistorySupervisorStatus>,
    quality_sequence: &mut u64,
    projection_update_pending: &mut bool,
    totals: &mut HistoricalSourceTotals,
    start: impl FnOnce(&OpenInterestHistoryPlan, u64) -> Result<HistoricalOpenInterestSampler, String>,
) {
    let key = plan.key();
    if active_key.as_ref() == Some(&key) {
        if let Some(sampler) = active.as_ref() {
            *projection_update_pending = sampler
                .update_request_projection(
                    plan.settings.revision(),
                    plan.settings.fingerprint(),
                    plan.settings.candidate().max_cross_source_skew_us,
                )
                .is_err();
        }
        *target = Some(plan);
        return;
    }
    retire_active(
        active,
        target.as_ref(),
        *totals,
        status,
        quality_sequence,
        RetirementReason::Replacement,
    );
    *totals = HistoricalSourceTotals::default();
    *active_key = Some(key.clone());
    *target = Some(plan.clone());
    *ever_started = false;
    *last_failed_worker = None;
    *projection_update_pending = false;
    if key.enabled {
        let next_generation = generation.saturating_add(1).max(1);
        *active = start(&plan, next_generation).ok();
        if active.is_some() {
            *generation = next_generation;
            *restart_after = None;
            *ever_started = true;
        } else {
            *restart_after = Some(Instant::now() + Duration::from_micros(key.recovery_backoff_us));
        }
    } else {
        *restart_after = None;
    }
    publish_status(
        status,
        WorkerGeneration {
            id: *generation,
            ever_started: *ever_started,
        },
        active.as_ref(),
        last_failed_worker.as_ref(),
        Some(&plan),
        quality_sequence,
        *totals,
    );
}

fn poll_active(
    active: &mut Option<HistoricalOpenInterestSampler>,
    target: Option<&OpenInterestHistoryPlan>,
    restart_after: &mut Option<Instant>,
    active_key: Option<&HistoryTransportKey>,
    totals: &mut HistoricalSourceTotals,
    status: &RwLock<HistorySupervisorStatus>,
    quality_sequence: &mut u64,
) -> Option<v2_market_data_binance::HistoricalOpenInterestStatus> {
    let (Some(sampler), Some(plan)) = (active.as_ref(), target) else {
        return None;
    };
    plan.ingress.as_ref()?;
    match sampler.poll() {
        Ok(Some(batch)) => publish_batch(batch, plan),
        Ok(None) => {}
        Err(_) => {
            let failed_status = retire_active(
                active,
                Some(plan),
                *totals,
                status,
                quality_sequence,
                RetirementReason::Disconnected,
            );
            if let Some(final_status) = failed_status.as_ref() {
                totals.retire(final_status);
            }
            let failed_status = failed_status.map(|mut status| {
                status.worker.state = v2_market_data_binance::SampledWorkerState::Unavailable;
                status.worker.reason = v2_market_data_binance::SampledWorkerReason::Transport;
                status.worker.unavailable_reason =
                    Some("historical OI worker output disconnected".to_owned());
                status
            });
            *restart_after = active_key
                .map(|key| Instant::now() + Duration::from_micros(key.recovery_backoff_us));
            return failed_status;
        }
    }
    None
}

fn restart_if_due(
    active: &mut Option<HistoricalOpenInterestSampler>,
    target: Option<&OpenInterestHistoryPlan>,
    generation: &mut u64,
    restart_after: &mut Option<Instant>,
    ever_started: &mut bool,
    last_failed_worker: &mut Option<v2_market_data_binance::HistoricalOpenInterestStatus>,
) {
    if active.is_some() || !restart_after.is_some_and(|deadline| Instant::now() >= deadline) {
        return;
    }
    let Some(plan) = target else { return };
    let next_generation = generation.saturating_add(1).max(1);
    *active = start_sampler(plan, next_generation).ok();
    if active.is_some() {
        *generation = next_generation;
        *restart_after = None;
        *ever_started = true;
        *last_failed_worker = None;
    } else {
        *restart_after = Some(
            Instant::now() + Duration::from_micros(plan.settings.candidate().recovery_backoff_us),
        );
    }
}

fn take_latest(mailbox: &Mailbox, running: &AtomicBool) -> Option<OpenInterestHistoryPlan> {
    if let Ok(mut latest) = mailbox.latest.try_lock()
        && latest.is_some()
    {
        return latest.take();
    }
    let mut latest = mailbox.latest.lock().ok()?;
    if latest.is_none() && running.load(std::sync::atomic::Ordering::Acquire) {
        latest = mailbox
            .wake
            .wait_timeout(latest, Duration::from_millis(1))
            .ok()?
            .0;
    }
    latest.take()
}

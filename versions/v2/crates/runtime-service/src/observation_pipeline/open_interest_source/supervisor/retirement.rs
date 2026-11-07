//! Bounded operational receipts; never an archive or a current-source counter.
use std::sync::{Arc, RwLock};

use v2_market_data_binance::{HistoricalOpenInterestSampler, HistoricalOpenInterestStatus};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    HistoricalSourceTotals, HistorySupervisorStatus, HistoryTransportKey, OpenInterestHistoryPlan,
};
use crate::observation_pipeline::{ingress::IngressOutcome, mapper};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RetirementReason {
    Replacement,
    Disconnected,
    SupervisorStop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TerminalPublication {
    NoIngress,
    Unmappable,
    Ingress(IngressOutcome),
}

#[derive(Clone, Debug)]
pub(super) struct RetirementReceipt {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) transport: HistoryTransportKey,
    pub(super) worker: HistoricalOpenInterestStatus,
    pub(super) cumulative: (u64, u64, u64),
    pub(super) terminal_at_us: u64,
    pub(super) shutdown: Result<(), String>,
    pub(super) publication: TerminalPublication,
    pub(super) reason: RetirementReason,
}

impl PartialEq for RetirementReceipt {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.settings, &other.settings)
            && self.transport == other.transport
            && self.worker == other.worker
            && self.cumulative == other.cumulative
            && self.terminal_at_us == other.terminal_at_us
            && self.shutdown == other.shutdown
            && self.publication == other.publication
            && self.reason == other.reason
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RetirementLedger {
    pub(super) latest: Option<Arc<RetirementReceipt>>,
    pub(super) retired_generations: u64,
    pub(super) overwritten_receipts: u64,
    pub(super) unscoped_requests: u64,
    pub(super) unscoped_rate_limits: u64,
    pub(super) unscoped_dropped_rows: u64,
}

impl RetirementLedger {
    pub(super) fn record(&mut self, receipt: RetirementReceipt) {
        self.retired_generations = self.retired_generations.saturating_add(1);
        self.overwritten_receipts = self
            .overwritten_receipts
            .saturating_add(u64::from(self.latest.is_some()));
        self.unscoped_requests = self
            .unscoped_requests
            .saturating_add(receipt.worker.worker.requests);
        self.unscoped_rate_limits = self
            .unscoped_rate_limits
            .saturating_add(receipt.worker.worker.rate_limits);
        self.unscoped_dropped_rows = self
            .unscoped_dropped_rows
            .saturating_add(receipt.worker.dropped_rows);
        self.latest = Some(Arc::new(receipt));
    }
}

/// Called only on the dedicated supervisor, before releasing the old plan.
pub(super) fn retire_active(
    active: &mut Option<HistoricalOpenInterestSampler>,
    plan: Option<&OpenInterestHistoryPlan>,
    totals: HistoricalSourceTotals,
    status: &RwLock<HistorySupervisorStatus>,
    quality_sequence: &mut u64,
    reason: RetirementReason,
) -> Option<HistoricalOpenInterestStatus> {
    let mut sampler = active.take()?;
    let (worker, shutdown) = sampler.finish();
    let plan = plan.expect("an active historical source owns its original plan");
    let cumulative = totals.combined(Some(&worker));
    let terminal_at_us = crate::now_us();
    let quality = HistorySupervisorStatus {
        enabled: plan.key().enabled,
        generation: worker.worker.sampler_generation,
        start_failed: false,
        settings: Some(plan.settings.clone()),
        worker: Some(worker.clone()),
        requests: cumulative.0,
        rate_limits: cumulative.1,
        dropped_rows: cumulative.2,
        retirement: RetirementLedger::default(),
    };
    *quality_sequence = quality_sequence.saturating_add(1).max(1);
    let publication = match plan.ingress.as_ref() {
        None => TerminalPublication::NoIngress,
        Some(ingress) => super::super::map_history_quality(
            &quality,
            &plan.settings,
            *quality_sequence,
            terminal_at_us,
        )
        .and_then(|observation| mapper::direct_work_item(observation, &plan.settings))
        .map_or(TerminalPublication::Unmappable, |item| {
            TerminalPublication::Ingress(ingress.try_publish(item))
        }),
    };
    let receipt = RetirementReceipt {
        settings: plan.settings.clone(),
        transport: plan.key(),
        worker: worker.clone(),
        cumulative,
        terminal_at_us,
        shutdown,
        publication,
        reason,
    };
    // Join/drain/publication happened outside this off-path metadata guard.
    status
        .write()
        .unwrap_or_else(|poison| poison.into_inner())
        .retirement
        .record(receipt);
    Some(worker)
}

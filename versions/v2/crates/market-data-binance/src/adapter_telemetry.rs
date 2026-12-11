use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, SyncSender, sync_channel},
};

use v2_runtime_core::MarketEvent;

use crate::{AdapterLossBoundary, ParsedFuturesEvent};

const LOSS_BOUNDARY_CAPACITY: usize = 256;
/// Longest failure detail kept for operators; longer text is cut on a char boundary.
const RECOVERY_DETAIL_BYTES: usize = 240;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PublicationAdmission {
    Accepted,
    Full,
    Disconnected,
}

pub(crate) struct AdapterTelemetry {
    pub(crate) capacity: AtomicU64,
    pub(crate) depth: AtomicU64,
    pub(crate) high_water: AtomicU64,
    pub(crate) drops: AtomicU64,
    pub(crate) parse_errors: AtomicU64,
    pub(crate) reconnects: AtomicU64,
    pub(crate) recovery_attempts: AtomicU64,
    pub(crate) source_generation: AtomicU64,
    pub(crate) last_first_update_id: AtomicU64,
    pub(crate) last_final_update_id: AtomicU64,
    pub(crate) last_previous_final_update_id: AtomicU64,
    pub(crate) loss_boundaries: AtomicU64,
    pub(crate) loss_source_generation: AtomicU64,
    pub(crate) loss_first_update_id: AtomicU64,
    pub(crate) loss_final_update_id: AtomicU64,
    pub(crate) loss_previous_final_update_id: AtomicU64,
    pub(crate) recovery_started_us: AtomicU64,
    pub(crate) recovery_cause: AtomicU64,
    recovery_detail: Mutex<String>,
    loss_sender: SyncSender<AdapterLossBoundary>,
    loss_receiver: Mutex<Receiver<AdapterLossBoundary>>,
    pub(crate) loss_lineage_overflows: AtomicU64,
    /// Set once by a worker that ended after exhausting its reconnect budget.
    pub(crate) retries_exhausted: std::sync::atomic::AtomicBool,
}

impl Default for AdapterTelemetry {
    fn default() -> Self {
        let (loss_sender, loss_receiver) = sync_channel(LOSS_BOUNDARY_CAPACITY);
        Self {
            capacity: AtomicU64::new(0),
            depth: AtomicU64::new(0),
            high_water: AtomicU64::new(0),
            drops: AtomicU64::new(0),
            parse_errors: AtomicU64::new(0),
            reconnects: AtomicU64::new(0),
            recovery_attempts: AtomicU64::new(0),
            source_generation: AtomicU64::new(0),
            last_first_update_id: AtomicU64::new(0),
            last_final_update_id: AtomicU64::new(0),
            last_previous_final_update_id: AtomicU64::new(0),
            loss_boundaries: AtomicU64::new(0),
            loss_source_generation: AtomicU64::new(0),
            loss_first_update_id: AtomicU64::new(0),
            loss_final_update_id: AtomicU64::new(0),
            loss_previous_final_update_id: AtomicU64::new(0),
            recovery_started_us: AtomicU64::new(0),
            recovery_cause: AtomicU64::new(0),
            recovery_detail: Mutex::new(String::with_capacity(RECOVERY_DETAIL_BYTES)),
            loss_sender,
            loss_receiver: Mutex::new(loss_receiver),
            loss_lineage_overflows: AtomicU64::new(0),
            retries_exhausted: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl AdapterTelemetry {
    /// Keeps why the latest attempt failed; written only by the route's worker.
    pub(crate) fn record_recovery(&self, cause_code: u64, detail: &str) {
        let mut end = detail.len().min(RECOVERY_DETAIL_BYTES);
        while !detail.is_char_boundary(end) {
            end -= 1;
        }
        if let Ok(mut slot) = self.recovery_detail.lock() {
            slot.clear();
            slot.push_str(&detail[..end]);
        }
        self.recovery_cause.store(cause_code, Ordering::Relaxed);
        self.recovery_attempts.fetch_add(1, Ordering::Relaxed);
    }

    /// Cause name and detail of an unresolved recovery; both clear on bootstrap.
    pub(crate) fn recovery_explanation(&self) -> (Option<String>, Option<String>) {
        let code = self.recovery_cause.load(Ordering::Relaxed);
        if code == 0 {
            return (None, None);
        }
        let detail = self.recovery_detail.lock().ok().map(|d| d.clone());
        (
            Some(recovery_cause_name(code).to_owned()),
            detail.filter(|d| !d.is_empty()),
        )
    }

    pub(crate) fn record_loss_boundary(&self, cause_code: u64, sequence_bearing: bool) {
        let boundary_id = self.loss_boundaries.fetch_add(1, Ordering::Relaxed) + 1;
        let previous = self.loss_previous_final_update_id.load(Ordering::Relaxed);
        let boundary = AdapterLossBoundary {
            boundary_id,
            cause: recovery_cause_name(cause_code).to_owned(),
            source_generation: self.source_generation.load(Ordering::Relaxed),
            first_update_id: if sequence_bearing {
                self.loss_first_update_id.load(Ordering::Relaxed)
            } else {
                0
            },
            final_update_id: if sequence_bearing {
                self.loss_final_update_id.load(Ordering::Relaxed)
            } else {
                0
            },
            previous_final_update_id: (sequence_bearing && previous > 0).then_some(previous),
        };
        if self.loss_sender.try_send(boundary).is_err() {
            self.loss_lineage_overflows.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn drain_loss_boundaries(&self) -> Vec<AdapterLossBoundary> {
        let Ok(receiver) = self.loss_receiver.try_lock() else {
            return Vec::new();
        };
        let mut boundaries = Vec::new();
        while let Ok(boundary) = receiver.try_recv() {
            boundaries.push(boundary);
        }
        boundaries
    }
}

pub(crate) fn recovery_cause_name(code: u64) -> &'static str {
    match code {
        1 => "transport",
        2 => "parse",
        3 => "admission-full",
        4 => "admission-disconnected",
        5 => "sequence-continuity",
        6 => "snapshot",
        _ => "unknown",
    }
}

pub(crate) fn publish_event(
    sender: &SyncSender<MarketEvent>,
    event: MarketEvent,
    telemetry: &AdapterTelemetry,
) -> PublicationAdmission {
    let depth = telemetry.depth.fetch_add(1, Ordering::Relaxed) + 1;
    match sender.try_send(event) {
        Ok(()) => {
            telemetry.high_water.fetch_max(
                depth.min(telemetry.capacity.load(Ordering::Relaxed)),
                Ordering::Relaxed,
            );
            PublicationAdmission::Accepted
        }
        Err(std::sync::mpsc::TrySendError::Full(event)) => {
            record_rejected_event(telemetry, &event);
            telemetry.depth.fetch_sub(1, Ordering::Relaxed);
            telemetry.drops.fetch_add(1, Ordering::Relaxed);
            PublicationAdmission::Full
        }
        Err(std::sync::mpsc::TrySendError::Disconnected(event)) => {
            record_rejected_event(telemetry, &event);
            telemetry.depth.fetch_sub(1, Ordering::Relaxed);
            telemetry.drops.fetch_add(1, Ordering::Relaxed);
            PublicationAdmission::Disconnected
        }
    }
}

pub(crate) fn publish_futures_event(
    sender: &SyncSender<ParsedFuturesEvent>,
    event: ParsedFuturesEvent,
    telemetry: &AdapterTelemetry,
) -> PublicationAdmission {
    let depth = telemetry.depth.fetch_add(1, Ordering::Relaxed) + 1;
    match sender.try_send(event) {
        Ok(()) => {
            telemetry.high_water.fetch_max(
                depth.min(telemetry.capacity.load(Ordering::Relaxed)),
                Ordering::Relaxed,
            );
            PublicationAdmission::Accepted
        }
        Err(std::sync::mpsc::TrySendError::Full(event)) => {
            record_rejected_event(telemetry, &event.event);
            telemetry.depth.fetch_sub(1, Ordering::Relaxed);
            telemetry.drops.fetch_add(1, Ordering::Relaxed);
            PublicationAdmission::Full
        }
        Err(std::sync::mpsc::TrySendError::Disconnected(event)) => {
            record_rejected_event(telemetry, &event.event);
            telemetry.depth.fetch_sub(1, Ordering::Relaxed);
            telemetry.drops.fetch_add(1, Ordering::Relaxed);
            PublicationAdmission::Disconnected
        }
    }
}

pub(crate) fn record_rejected_event(telemetry: &AdapterTelemetry, event: &MarketEvent) {
    match event {
        MarketEvent::DepthSnapshot(value) => {
            telemetry
                .loss_source_generation
                .store(value.source_generation, Ordering::Relaxed);
            telemetry
                .loss_first_update_id
                .store(value.last_update_id, Ordering::Relaxed);
            telemetry
                .loss_final_update_id
                .store(value.last_update_id, Ordering::Relaxed);
            telemetry
                .loss_previous_final_update_id
                .store(0, Ordering::Relaxed);
        }
        MarketEvent::Depth(value) => {
            telemetry
                .loss_source_generation
                .store(value.source_generation, Ordering::Relaxed);
            telemetry
                .loss_first_update_id
                .store(value.first_update_id, Ordering::Relaxed);
            telemetry
                .loss_final_update_id
                .store(value.final_update_id, Ordering::Relaxed);
            telemetry.loss_previous_final_update_id.store(
                value.previous_final_update_id.unwrap_or_default(),
                Ordering::Relaxed,
            );
        }
        _ => {}
    }
}

pub(crate) fn record_admitted_depth(
    telemetry: &AdapterTelemetry,
    first_update_id: u64,
    final_update_id: u64,
    previous_final_update_id: Option<u64>,
) {
    telemetry
        .last_first_update_id
        .store(first_update_id, Ordering::Relaxed);
    telemetry.last_previous_final_update_id.store(
        previous_final_update_id.unwrap_or_default(),
        Ordering::Relaxed,
    );
    telemetry
        .last_final_update_id
        .store(final_update_id, Ordering::Release);
}

pub(crate) fn event_receive_lag(event: &MarketEvent) -> Option<u64> {
    match event {
        MarketEvent::Trade(value) => lag(value.received_time_us, value.exchange_time_us),
        MarketEvent::DepthSnapshot(value) => lag(value.received_time_us, value.exchange_time_us),
        MarketEvent::Depth(value) => lag(value.received_time_us, value.exchange_time_us),
        MarketEvent::MarkPrice(value) => lag(value.received_time_us, value.exchange_time_us),
        MarketEvent::AggressorTrade(value) => {
            lag(value.source.receive_time_us, value.source.event_time_us)
        }
        MarketEvent::ReferencePrice(value) => {
            lag(value.source.receive_time_us, value.source.event_time_us)
        }
        MarketEvent::OpenInterest(value) => {
            lag(value.source.receive_time_us, value.source.event_time_us)
        }
        MarketEvent::Liquidation(value) => {
            lag(value.source.receive_time_us, value.source.event_time_us)
        }
        MarketEvent::SpotTrade(value) => {
            lag(value.source.receive_time_us, value.source.event_time_us)
        }
        MarketEvent::SpotBook(value) => {
            lag(value.source.receive_time_us, value.source.event_time_us)
        }
    }
}

fn lag(received_time_us: u64, event_time_us: u64) -> Option<u64> {
    received_time_us.checked_sub(event_time_us)
}

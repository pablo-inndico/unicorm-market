use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use v2_market_observation::{ObservationFamily, TypedObservation};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    HistoricalOpenInterestDisposition, ObservationLossCause, ObservationLossLineage,
    ObservationRecord,
};

mod accounting;
mod diagnostics;
mod set;
mod shadow;
mod tickets;
pub use accounting::{
    HistoricalDispositionAccounting, ObservationLossAccounting, ObservationLossRetention,
};
#[cfg(test)]
mod accounting_spec;

use tickets::HistoricalTicket;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationRecorderStatus {
    pub family: ObservationFamily,
    pub available: bool,
    pub capacity: usize,
    pub depth: usize,
    pub high_water: usize,
    pub byte_capacity: usize,
    pub bytes: usize,
    pub byte_high_water: usize,
    pub drops: u64,
    pub lineage_overflow: u64,
    pub segments: u64,
    pub records: u64,
    pub market_records: u64,
    pub complete: bool,
    pub last_error: Option<String>,
    pub lifecycle: ObservationRecorderLifecycle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationRecorderLifecycle {
    NeverStarted,
    Starting,
    Running,
    Terminal,
}

pub(crate) struct RecorderMessage {
    pub(super) record: ObservationRecord,
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) charged_bytes: usize,
    pub(super) historical_ticket_id: Option<u64>,
}

pub(crate) struct RecorderStatus {
    pub(super) capacity: usize,
    loss_capacity: usize,
    pub(super) historical_audit_capacity: usize,
    pub(super) loss_shadow_capacity: usize,
    // Monotonic: 0 live-accounted, 1 terminal-shadow-only, 2 unaccounted.
    pub(super) metadata_state: AtomicUsize,
    pub(super) depth: AtomicUsize,
    pub(super) high_water: AtomicUsize,
    pub(super) byte_capacity: usize,
    pub(super) bytes: AtomicUsize,
    pub(super) byte_high_water: AtomicUsize,
    pub(super) drops: AtomicU64,
    pub(super) lineage_overflow: AtomicU64,
    pub(super) segments: AtomicU64,
    pub(super) records: AtomicU64,
    pub(super) market_records: AtomicU64,
    pub(super) complete: AtomicU64,
    pub(super) losses: Mutex<VecDeque<ObservationLossLineage>>,
    pub(super) full_capture_losses: Mutex<VecDeque<ObservationLossLineage>>,
    pub(super) full_capture_lineage_overflow: AtomicU64,
    pub(super) historical_dispositions: Mutex<VecDeque<HistoricalOpenInterestDisposition>>,
    pub(super) disposition_overflow: [AtomicU64; 4],
    pub(super) full_capture_dispositions: Mutex<VecDeque<HistoricalOpenInterestDisposition>>,
    pub(super) full_capture_disposition_overflow: [AtomicU64; 4],
    pub(super) last_error: Mutex<Option<String>>,
    fault_revision: AtomicU64,
    text_revision: AtomicU64,
    revision_exhausted: AtomicBool,
    historical_ticket_sequence: AtomicU64,
    historical_tickets: Mutex<VecDeque<HistoricalTicket>>,
    lifecycle: AtomicUsize,
}

impl RecorderStatus {
    pub(super) fn new(
        capacity: usize,
        loss_capacity: usize,
        byte_capacity: usize,
        historical: bool,
    ) -> Self {
        let historical_audit_capacity = usize::from(historical) * loss_capacity;
        let loss_shadow_capacity = if historical {
            loss_capacity
        } else {
            loss_capacity.min(32)
        };
        let historical_ticket_capacity = usize::from(historical) * capacity;
        Self {
            capacity,
            loss_capacity,
            historical_audit_capacity,
            loss_shadow_capacity,
            metadata_state: AtomicUsize::new(0),
            depth: AtomicUsize::new(0),
            high_water: AtomicUsize::new(0),
            byte_capacity,
            bytes: AtomicUsize::new(0),
            byte_high_water: AtomicUsize::new(0),
            drops: AtomicU64::new(0),
            lineage_overflow: AtomicU64::new(0),
            segments: AtomicU64::new(0),
            records: AtomicU64::new(0),
            market_records: AtomicU64::new(0),
            complete: AtomicU64::new(0),
            losses: Mutex::new(VecDeque::with_capacity(loss_capacity)),
            full_capture_losses: Mutex::new(VecDeque::with_capacity(loss_shadow_capacity)),
            full_capture_lineage_overflow: AtomicU64::new(0),
            historical_dispositions: Mutex::new(VecDeque::with_capacity(historical_audit_capacity)),
            disposition_overflow: std::array::from_fn(|_| AtomicU64::new(0)),
            full_capture_dispositions: Mutex::new(VecDeque::with_capacity(
                historical_audit_capacity,
            )),
            full_capture_disposition_overflow: std::array::from_fn(|_| AtomicU64::new(0)),
            last_error: Mutex::new(None),
            fault_revision: AtomicU64::new(0),
            text_revision: AtomicU64::new(0),
            revision_exhausted: AtomicBool::new(false),
            historical_ticket_sequence: AtomicU64::new(0),
            historical_tickets: Mutex::new(VecDeque::with_capacity(historical_ticket_capacity)),
            lifecycle: AtomicUsize::new(0),
        }
    }

    pub(super) fn lose(&self, observation: TypedObservation, cause: ObservationLossCause) {
        let _ = self
            .drops
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                Some(current.saturating_add(1))
            });
        self.push_loss(ObservationLossLineage::from_observation(observation, cause));
    }

    pub(super) fn push_loss(&self, lineage: ObservationLossLineage) -> bool {
        self.shadow_loss(&lineage);
        self.enqueue_loss(lineage)
    }

    pub(super) fn enqueue_loss(&self, lineage: ObservationLossLineage) -> bool {
        let Ok(mut losses) = self.losses.try_lock() else {
            saturating_increment(&self.lineage_overflow);
            return false;
        };
        if losses.len() == self.loss_capacity {
            saturating_increment(&self.lineage_overflow);
            false
        } else {
            losses.push_back(lineage);
            true
        }
    }

    pub(super) fn begin_start(&self) -> bool {
        self.lifecycle
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(super) fn start_failed(&self) {
        let _ = self
            .lifecycle
            .compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(super) fn started(&self) {
        let _ = self
            .lifecycle
            .compare_exchange(1, 2, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(super) fn terminal(&self) {
        let _ = self
            .lifecycle
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                matches!(state, 1 | 2).then_some(3)
            });
    }

    pub(super) fn lifecycle(&self) -> ObservationRecorderLifecycle {
        match self.lifecycle.load(Ordering::Acquire) {
            0 => ObservationRecorderLifecycle::NeverStarted,
            1 => ObservationRecorderLifecycle::Starting,
            2 => ObservationRecorderLifecycle::Running,
            _ => ObservationRecorderLifecycle::Terminal,
        }
    }
}

pub(super) fn saturating_increment(value: &AtomicU64) {
    let _ = value.fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
        Some(current.saturating_add(1))
    });
}

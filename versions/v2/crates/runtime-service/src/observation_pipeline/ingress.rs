use super::{
    family_capacity, mapper::ObservationWorkItem, open_interest_audit::CaptureBindingAuthority,
};
use crate::evidence_pipeline_worker::RecorderCaptureLink;
#[cfg(all(test, unix))]
use crate::observation_pipeline_spec::processing_timing_spec::queue_owner as queue_probe;
use std::collections::VecDeque;
#[cfg(test)]
use std::sync::RwLock;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc::{Receiver, TryRecvError, sync_channel},
};
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

mod admission;
mod binding;
mod construction;
mod currency_fence;
#[cfg(test)]
mod currency_spec;
pub(super) mod gate;
mod liquidation_loss;
mod losses;
pub(crate) mod trade_currency;
mod trade_family;
#[cfg(test)]
pub(crate) use liquidation_loss::spec::item as liquidation_item_for_test;
pub(crate) use liquidation_loss::{
    LiquidationLossReadError, LiquidationLossTracker, valid_origin as valid_liquidation_origin,
};
mod payload;
mod point_admission;
pub(crate) mod point_currency;
mod positioning;
mod publication_snapshot;
mod refusals;
mod snapshot;
mod top_account;
mod top_position;
pub(crate) mod wake;
pub(crate) use losses::{BoundIngressLoss, BoundLossDrain};
#[cfg(test)]
mod inactive_spec;
#[cfg(test)]
mod losses_spec;
#[cfg(test)]
pub(crate) use admission::AdmissionPhase;
use gate::PublicationGate;
pub(crate) use snapshot::{FamilyIngressSnapshot, ObservationIngressSnapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IngressOutcome {
    Accepted,
    Full,
    Disconnected,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ObservationIngressLoss {
    pub(crate) family: ObservationFamily,
    pub(crate) source_generation: u64,
    pub(crate) provider_sequence: u64,
    pub(crate) event_time_us: u64,
    pub(crate) receive_time_us: u64,
}

struct FamilyTelemetry {
    refusals: refusals::RefusalTelemetry,
    liquidation_loss: Option<Arc<LiquidationLossTracker>>,
    capacity: usize,
    loss_capacity: usize,
    depth: AtomicUsize,
    high_water: AtomicUsize,
    drops: AtomicU64,
    loss_boundaries: AtomicUsize,
    lineage_overflow: AtomicU64,
    unbound_lineage_overflow: AtomicU64,
    poisoned: AtomicBool,
    fair_service_turns: AtomicU64,
    generation: AtomicU64,
    losses: Mutex<VecDeque<BoundIngressLoss>>,
}

impl FamilyTelemetry {
    fn new(
        capacity: usize,
        loss_capacity: usize,
        liquidation_loss: Option<Arc<LiquidationLossTracker>>,
    ) -> Self {
        let telemetry = Self {
            refusals: Default::default(),
            liquidation_loss,
            capacity,
            loss_capacity,
            depth: AtomicUsize::new(0),
            high_water: AtomicUsize::new(0),
            drops: AtomicU64::new(0),
            loss_boundaries: AtomicUsize::new(0),
            lineage_overflow: AtomicU64::new(0),
            unbound_lineage_overflow: AtomicU64::new(0),
            poisoned: AtomicBool::new(false),
            fair_service_turns: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            losses: Mutex::new(VecDeque::with_capacity(loss_capacity)),
        };
        // Initialize platform lock storage at queue setup, not on the first
        // rejected hot-path publication. This fresh lock cannot be contended.
        drop(telemetry.losses.try_lock().expect("new loss queue lock"));
        telemetry
    }

    fn reserve(&self) -> usize {
        self.depth.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn accepted(&self, reserved_depth: usize) {
        self.high_water.fetch_max(reserved_depth, Ordering::Relaxed);
    }

    fn rejected(&self) {
        self.depth.fetch_sub(1, Ordering::Relaxed);
    }

    fn consumed(&self) {
        self.depth.fetch_sub(1, Ordering::Relaxed);
        self.fair_service_turns.fetch_add(1, Ordering::Relaxed);
    }

    fn admit_generation(&self, generation: u64) -> bool {
        let current = self.generation.load(Ordering::Acquire);
        if generation < current {
            return false;
        }
        if generation > current
            && self
                .generation
                .compare_exchange(current, generation, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            self.drops.store(0, Ordering::Relaxed);
            self.loss_boundaries.store(0, Ordering::Relaxed);
            self.lineage_overflow.store(0, Ordering::Relaxed);
            self.high_water
                .store(self.depth.load(Ordering::Relaxed), Ordering::Relaxed);
        }
        generation >= self.generation.load(Ordering::Acquire)
    }
}

struct FamilySender {
    family: ObservationFamily,
    sender: wake::WakeSender<ObservationWorkItem>,
    telemetry: Arc<FamilyTelemetry>,
}

struct FamilyReceiver {
    receiver: Receiver<ObservationWorkItem>,
    telemetry: Arc<FamilyTelemetry>,
}

#[derive(Clone)]
pub(crate) struct ObservationIngress {
    pub(super) point_currency: Arc<point_currency::PointCurrency>,
    trade_currency: Arc<trade_currency::TradeCurrency>,
    partitions: Arc<payload::IngressPayload>,
    settings: SharedSettingsSnapshot,
    base_status: Option<RecorderCaptureLink>,
    capture_authority: CaptureBindingAuthority,
    gate: PublicationGate,
}

pub(crate) struct ObservationReceiver {
    trade_family: trade_family::TradeFamilyProgress,
    partitions: Box<[FamilyReceiver]>,
    next_partition: usize,
    wake: Arc<wake::OwnerWake>,
}

fn buffered_family(family: ObservationFamily, settings: &SharedSettingsSnapshot) -> bool {
    // The reserved local lane has no provider enable flag.
    family == ObservationFamily::DerivedMetric || super::family_enabled(family, settings)
}

impl ObservationIngress {
    #[cfg(test)]
    pub(crate) fn bounded(settings: SharedSettingsSnapshot) -> (Self, ObservationReceiver) {
        Self::bounded_linked(settings, None, CaptureBindingAuthority::default())
    }

    pub(crate) fn liquidation_loss(&self) -> Option<Arc<LiquidationLossTracker>> {
        self.partitions[usize::from(ObservationFamily::ForcedLiquidation.code() - 1)]
            .telemetry
            .liquidation_loss
            .clone()
    }

    /// Only validated captured producer contexts call this source-knowledge seam.
    pub(super) fn observe_market_epoch(
        &self,
        family: v2_market_observation::MarketFamily,
        epoch: u64,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        if epoch == 0 || !Arc::ptr_eq(settings, &self.settings) {
            return false;
        }
        if self.trade_currency.market.known(family) == Some(epoch) {
            return true;
        }
        let Some(_lease) = self.gate.try_enter() else {
            return false;
        };
        self.trade_currency.market.observe(family, epoch)
    }

    pub(super) fn release_probe(&self) -> crate::observation_pipeline::completion::ReleaseProbe {
        self.partitions.release_probe()
    }

    #[cfg(test)]
    pub(crate) fn take_losses(&self) -> Vec<ObservationIngressLoss> {
        let mut drained = Vec::new();
        for partition in self.partitions.iter() {
            if let Ok(mut losses) = partition.telemetry.losses.try_lock() {
                drained.extend(losses.drain(..).map(|item| item.loss));
            }
        }
        drained
    }
}

impl ObservationReceiver {
    pub(crate) fn try_next(&mut self) -> Option<ObservationWorkItem> {
        for _ in 0..self.partitions.len() {
            let index = self.next_partition;
            self.next_partition = (index + 1) % self.partitions.len();
            #[cfg(all(test, unix))]
            let pop_probe = queue_probe::pop_begin(index);
            match self.partitions[index].receiver.try_recv() {
                Ok(item) => {
                    #[cfg(all(test, unix))]
                    queue_probe::pop_end(pop_probe, &item);
                    self.partitions[index].telemetry.consumed();
                    return Some(item);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
            }
        }
        None
    }
}

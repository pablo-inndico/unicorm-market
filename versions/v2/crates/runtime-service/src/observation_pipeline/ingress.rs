use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
};

use v2_market_dataset::DatasetRecorderStatus;
use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    family_capacity, mapper::ObservationWorkItem, open_interest_audit::CaptureBindingAuthority,
};

mod admission;
mod binding;
pub(super) mod gate;
mod liquidation_loss;
mod losses;
#[cfg(test)]
pub(crate) use liquidation_loss::spec::item as liquidation_item_for_test;
pub(crate) use liquidation_loss::{
    LiquidationLossReadError, LiquidationLossTracker, valid_origin as valid_liquidation_origin,
};
mod payload;
mod positioning;
mod snapshot;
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

    fn snapshot(&self, family: ObservationFamily) -> FamilyIngressSnapshot {
        let drops = self.drops.load(Ordering::Relaxed);
        let lineage_overflow = self.lineage_overflow.load(Ordering::Relaxed);
        FamilyIngressSnapshot {
            family,
            capacity: self.capacity,
            depth: self.depth.load(Ordering::Relaxed),
            high_water: self.high_water.load(Ordering::Relaxed),
            drops,
            loss_boundaries: self.loss_boundaries.load(Ordering::Relaxed),
            lineage_overflow,
            authoritative: drops == 0
                && lineage_overflow == 0
                && !self.poisoned.load(Ordering::Acquire),
            fair_service_turns: self.fair_service_turns.load(Ordering::Relaxed),
            generation: self.generation.load(Ordering::Acquire),
        }
    }
}

struct FamilySender {
    family: ObservationFamily,
    sender: SyncSender<ObservationWorkItem>,
    telemetry: Arc<FamilyTelemetry>,
}

struct FamilyReceiver {
    receiver: Receiver<ObservationWorkItem>,
    telemetry: Arc<FamilyTelemetry>,
}

#[derive(Clone)]
pub(crate) struct ObservationIngress {
    partitions: Arc<payload::IngressPayload>,
    settings: SharedSettingsSnapshot,
    base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
    capture_authority: CaptureBindingAuthority,
    gate: PublicationGate,
}

pub(crate) struct ObservationReceiver {
    partitions: Box<[FamilyReceiver]>,
    next_partition: usize,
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

    pub(crate) fn bounded_linked(
        settings: SharedSettingsSnapshot,
        base_status: Option<Arc<RwLock<DatasetRecorderStatus>>>,
        capture_authority: CaptureBindingAuthority,
    ) -> (Self, ObservationReceiver) {
        let policy = &settings.candidate().observation_policy;
        let mut senders = Vec::with_capacity(ObservationFamily::ALL.len());
        let mut receivers = Vec::with_capacity(ObservationFamily::ALL.len());
        for family in ObservationFamily::ALL {
            let capacity = family_capacity(family, policy);
            let buffer = if buffered_family(family, &settings) {
                capacity
            } else {
                0
            };
            let (sender, receiver) = sync_channel(buffer);
            let observer = (family == ObservationFamily::ForcedLiquidation
                && policy.forced_liquidation_bridge)
                .then(|| Arc::new(LiquidationLossTracker::new(settings.clone())));
            let telemetry = Arc::new(FamilyTelemetry::new(
                capacity,
                policy.loss_lineage_capacity,
                observer,
            ));
            senders.push(FamilySender {
                family,
                sender,
                telemetry: Arc::clone(&telemetry),
            });
            receivers.push(FamilyReceiver {
                receiver,
                telemetry,
            });
        }
        (
            Self {
                partitions: payload::IngressPayload::new(senders),
                settings,
                base_status,
                capture_authority,
                gate: PublicationGate::default(),
            },
            ObservationReceiver {
                partitions: receivers.into_boxed_slice(),
                next_partition: 0,
            },
        )
    }

    pub(crate) fn liquidation_loss(&self) -> Option<Arc<LiquidationLossTracker>> {
        self.partitions[usize::from(ObservationFamily::ForcedLiquidation.code() - 1)]
            .telemetry
            .liquidation_loss
            .clone()
    }

    pub(crate) fn snapshot(&self) -> ObservationIngressSnapshot {
        ObservationIngressSnapshot {
            families: self
                .partitions
                .iter()
                .map(|value| value.telemetry.snapshot(value.family))
                .collect(),
        }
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
            match self.partitions[index].receiver.try_recv() {
                Ok(item) => {
                    self.partitions[index].telemetry.consumed();
                    return Some(item);
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
            }
        }
        None
    }
}

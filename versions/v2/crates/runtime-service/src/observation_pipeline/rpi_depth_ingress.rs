use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
    },
};

use v2_market_observation::RpiDepthLossCause;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    rpi_depth_ingress_loss::{RpiDepthLossBoundary, loss_from_item},
    rpi_depth_mapper::RpiDepthWorkItem,
};

const DEFAULT_RPI_INGRESS_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RpiDepthIngressOutcome {
    Accepted,
    Full,
    Disconnected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RpiDepthIngressSnapshot {
    pub(crate) item_capacity: usize,
    pub(crate) byte_capacity: usize,
    pub(crate) depth: usize,
    pub(crate) bytes: usize,
    pub(crate) item_high_water: usize,
    pub(crate) byte_high_water: usize,
    pub(crate) drops: u64,
    pub(crate) loss_boundaries: usize,
    pub(crate) lineage_overflow: u64,
}

struct RpiDepthIngressTelemetry {
    item_capacity: usize,
    byte_capacity: usize,
    depth: AtomicUsize,
    bytes: AtomicUsize,
    item_high_water: AtomicUsize,
    byte_high_water: AtomicUsize,
    drops: AtomicU64,
    loss_capacity: usize,
    loss_boundaries: AtomicUsize,
    lineage_overflow: AtomicU64,
    losses: Mutex<VecDeque<RpiDepthLossBoundary>>,
}

#[derive(Clone)]
pub(crate) struct RpiDepthIngress {
    sender: SyncSender<RpiDepthWorkItem>,
    telemetry: Arc<RpiDepthIngressTelemetry>,
}

pub(crate) struct RpiDepthReceiver {
    receiver: Receiver<RpiDepthWorkItem>,
    telemetry: Arc<RpiDepthIngressTelemetry>,
}

impl RpiDepthIngress {
    pub(crate) fn bounded(settings: SharedSettingsSnapshot) -> (Self, RpiDepthReceiver) {
        Self::with_limits_and_loss(
            settings.candidate().observation_policy.depth_queue_capacity,
            DEFAULT_RPI_INGRESS_BYTES,
            settings
                .candidate()
                .observation_policy
                .loss_lineage_capacity,
        )
    }

    #[cfg(test)]
    pub(crate) fn with_limits(
        item_capacity: usize,
        byte_capacity: usize,
    ) -> (Self, RpiDepthReceiver) {
        Self::with_limits_and_loss(item_capacity, byte_capacity, item_capacity.max(1))
    }

    fn with_limits_and_loss(
        item_capacity: usize,
        byte_capacity: usize,
        loss_capacity: usize,
    ) -> (Self, RpiDepthReceiver) {
        assert!(
            item_capacity > 0,
            "RPI ingress item capacity must be positive"
        );
        assert!(
            byte_capacity > 0,
            "RPI ingress byte capacity must be positive"
        );
        let (sender, receiver) = sync_channel(item_capacity);
        let telemetry = Arc::new(RpiDepthIngressTelemetry {
            item_capacity,
            byte_capacity,
            depth: AtomicUsize::new(0),
            bytes: AtomicUsize::new(0),
            item_high_water: AtomicUsize::new(0),
            byte_high_water: AtomicUsize::new(0),
            drops: AtomicU64::new(0),
            loss_capacity,
            loss_boundaries: AtomicUsize::new(0),
            lineage_overflow: AtomicU64::new(0),
            losses: Mutex::new(VecDeque::with_capacity(loss_capacity)),
        });
        (
            Self {
                sender,
                telemetry: Arc::clone(&telemetry),
            },
            RpiDepthReceiver {
                receiver,
                telemetry,
            },
        )
    }

    pub(crate) fn try_publish(&self, item: RpiDepthWorkItem) -> RpiDepthIngressOutcome {
        let charge = item.charged_bytes;
        if !reserve(&self.telemetry.depth, 1, self.telemetry.item_capacity) {
            self.record_loss(&item, RpiDepthLossCause::AdmissionItemLimit);
            return RpiDepthIngressOutcome::Full;
        }
        if !reserve(&self.telemetry.bytes, charge, self.telemetry.byte_capacity) {
            self.telemetry.depth.fetch_sub(1, Ordering::AcqRel);
            self.record_loss(&item, RpiDepthLossCause::AdmissionByteLimit);
            return RpiDepthIngressOutcome::Full;
        }
        match self.sender.try_send(item) {
            Ok(()) => {
                let depth = self.telemetry.depth.load(Ordering::Acquire);
                let bytes = self.telemetry.bytes.load(Ordering::Acquire);
                self.telemetry
                    .item_high_water
                    .fetch_max(depth, Ordering::Relaxed);
                self.telemetry
                    .byte_high_water
                    .fetch_max(bytes, Ordering::Relaxed);
                RpiDepthIngressOutcome::Accepted
            }
            Err(TrySendError::Full(item)) => {
                self.release(item.charged_bytes);
                self.record_loss(&item, RpiDepthLossCause::AdmissionItemLimit);
                RpiDepthIngressOutcome::Full
            }
            Err(TrySendError::Disconnected(item)) => {
                self.release(item.charged_bytes);
                self.record_loss(&item, RpiDepthLossCause::IngressDisconnected);
                RpiDepthIngressOutcome::Disconnected
            }
        }
    }

    pub(crate) fn snapshot(&self) -> RpiDepthIngressSnapshot {
        RpiDepthIngressSnapshot {
            item_capacity: self.telemetry.item_capacity,
            byte_capacity: self.telemetry.byte_capacity,
            depth: self.telemetry.depth.load(Ordering::Acquire),
            bytes: self.telemetry.bytes.load(Ordering::Acquire),
            item_high_water: self.telemetry.item_high_water.load(Ordering::Relaxed),
            byte_high_water: self.telemetry.byte_high_water.load(Ordering::Relaxed),
            drops: self.telemetry.drops.load(Ordering::Relaxed),
            loss_boundaries: self.telemetry.loss_boundaries.load(Ordering::Relaxed),
            lineage_overflow: self.telemetry.lineage_overflow.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn take_losses(&self) -> Vec<RpiDepthLossBoundary> {
        let losses = self.telemetry.losses.try_lock().map_or_else(
            |_| Vec::new(),
            |mut losses| losses.drain(..).collect::<Vec<_>>(),
        );
        self.telemetry
            .loss_boundaries
            .fetch_sub(losses.len(), Ordering::Relaxed);
        losses
    }

    fn release(&self, charge: usize) {
        self.telemetry.bytes.fetch_sub(charge, Ordering::AcqRel);
        self.telemetry.depth.fetch_sub(1, Ordering::AcqRel);
    }

    fn record_loss(&self, item: &RpiDepthWorkItem, cause: RpiDepthLossCause) {
        self.telemetry.drops.fetch_add(1, Ordering::Relaxed);
        let Some(loss) = loss_from_item(item, cause) else {
            self.telemetry
                .lineage_overflow
                .fetch_add(1, Ordering::Relaxed);
            return;
        };
        let Ok(mut losses) = self.telemetry.losses.try_lock() else {
            self.telemetry
                .lineage_overflow
                .fetch_add(1, Ordering::Relaxed);
            return;
        };
        if losses.len() == self.telemetry.loss_capacity {
            self.telemetry
                .lineage_overflow
                .fetch_add(1, Ordering::Relaxed);
        } else {
            losses.push_back(loss);
            self.telemetry
                .loss_boundaries
                .fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl RpiDepthReceiver {
    pub(crate) fn try_next(&mut self) -> Option<RpiDepthWorkItem> {
        match self.receiver.try_recv() {
            Ok(item) => {
                self.telemetry
                    .bytes
                    .fetch_sub(item.charged_bytes, Ordering::AcqRel);
                self.telemetry.depth.fetch_sub(1, Ordering::AcqRel);
                Some(item)
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }
}

fn reserve(counter: &AtomicUsize, amount: usize, capacity: usize) -> bool {
    let mut current = counter.load(Ordering::Acquire);
    loop {
        let Some(next) = current.checked_add(amount) else {
            return false;
        };
        if next > capacity {
            return false;
        }
        match counter.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

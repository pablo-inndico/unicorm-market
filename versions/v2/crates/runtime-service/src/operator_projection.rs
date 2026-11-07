use std::{
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc::{SyncSender, TrySendError, sync_channel},
    },
    thread,
};

use v2_runtime_core::{MarketObservationSnapshot, MarketVisualProjector, MarketVisualSnapshot};

const VISUAL_BYPASS_CAPACITY: usize = 1;

/// Non-blocking ingress for the secondary operator projection.
#[derive(Clone)]
pub(crate) struct OperatorProjection {
    sender: SyncSender<MarketObservationSnapshot>,
    latest: Arc<RwLock<MarketVisualSnapshot>>,
    drops: Arc<AtomicU64>,
}

impl OperatorProjection {
    pub(crate) fn start() -> Self {
        let (sender, receiver) = sync_channel(VISUAL_BYPASS_CAPACITY);
        let latest = Arc::new(RwLock::new(MarketVisualSnapshot::unavailable(120_000_000)));
        let worker_latest = Arc::clone(&latest);
        thread::Builder::new()
            .name("v2-operator-projection".to_owned())
            .spawn(move || {
                let mut projector = MarketVisualProjector::new(120_000_000, 5);
                while let Ok(observation) = receiver.recv() {
                    projector.apply_observation(&observation);
                    if let Ok(mut published) = worker_latest.write() {
                        *published = projector.snapshot();
                    }
                }
            })
            .expect("operator projection worker must start");
        Self {
            sender,
            latest,
            drops: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn try_publish(&self, observation: MarketObservationSnapshot) {
        if matches!(
            self.sender.try_send(observation),
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_))
        ) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn snapshot(&self) -> MarketVisualSnapshot {
        self.latest.read().map_or_else(
            |_| MarketVisualSnapshot::unavailable(120_000_000),
            |snapshot| snapshot.clone(),
        )
    }

    pub(crate) fn drops(&self) -> u64 {
        self.drops.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
#[path = "operator_projection_spec.rs"]
mod spec;

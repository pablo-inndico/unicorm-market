//! One bounded FIFO; general losses cannot consume reserved depth headroom.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel},
};

use crate::evidence_pipeline::QueuedLossWorkItem;

#[derive(Clone)]
pub(crate) struct LossSender {
    sender: SyncSender<Envelope>,
    general: Arc<AtomicUsize>,
    general_limit: usize,
}

pub(crate) struct LossReceiver(Receiver<Envelope>);

struct Envelope {
    item: QueuedLossWorkItem,
    _permit: Option<GeneralPermit>,
}

struct GeneralPermit(Arc<AtomicUsize>);

impl Drop for GeneralPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Preserve the requested physical item capacity and actual FIFO send order.
/// A reservation limits competing general losses; depth can still fill the FIFO.
pub(crate) fn loss_channel(capacity: usize) -> (LossSender, LossReceiver) {
    let (sender, receiver) = sync_channel(capacity);
    (
        LossSender {
            sender,
            general: Arc::new(AtomicUsize::new(0)),
            general_limit: capacity - 32.min(capacity / 2),
        },
        LossReceiver(receiver),
    )
}

impl LossSender {
    /// Nonblocking admission retaining original attribution and the full Settings.
    /// Every rejection returns its original owned item for overflow handling.
    #[allow(
        clippy::result_large_err,
        reason = "Match the existing bounded channel API without allocating on rejection"
    )]
    pub(crate) fn try_send(
        &self,
        item: QueuedLossWorkItem,
    ) -> Result<(), TrySendError<QueuedLossWorkItem>> {
        let permit = if item.item.attribution.event_family == "depth" {
            None
        } else {
            let previous = self.general.fetch_add(1, Ordering::Relaxed);
            if previous >= self.general_limit {
                self.general.fetch_sub(1, Ordering::Relaxed);
                return Err(TrySendError::Full(item));
            }
            Some(GeneralPermit(Arc::clone(&self.general)))
        };
        match self.sender.try_send(Envelope {
            item,
            _permit: permit,
        }) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(envelope)) => Err(TrySendError::Full(envelope.item)),
            Err(TrySendError::Disconnected(envelope)) => {
                Err(TrySendError::Disconnected(envelope.item))
            }
        }
    }
}

impl LossReceiver {
    /// Receiving releases the general permit before handing work to the worker.
    /// No head cache or additional pending item is introduced.
    pub(crate) fn try_recv(&self) -> Result<QueuedLossWorkItem, TryRecvError> {
        self.0.try_recv().map(|Envelope { item, _permit }| {
            drop(_permit);
            item
        })
    }
}

#[cfg(test)]
#[path = "evidence_loss_lanes_spec.rs"]
mod spec;

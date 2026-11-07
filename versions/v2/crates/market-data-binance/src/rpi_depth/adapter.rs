use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
};

use super::{
    connect::RpiSocketAbortRegistry,
    contract::{RpiDepthConfig, RpiDepthError, RpiDepthErrorCode, RpiDepthPayload, RpiDepthStatus},
    worker,
};
use crate::{FuturesMarketFamily, SourceProvenanceAuthority};

pub(crate) const RPI_SOURCE_QUEUE_BYTE_CAPACITY: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RpiDepthQueueError {
    Full,
    Disconnected,
}

struct ChargedPayload {
    payload: RpiDepthPayload,
    bytes: usize,
}

pub(crate) struct RpiDepthPayloadSender {
    sender: SyncSender<ChargedPayload>,
    retained_bytes: Arc<AtomicUsize>,
    byte_capacity: usize,
}

pub(crate) struct RpiDepthPayloadReceiver {
    receiver: Receiver<ChargedPayload>,
    retained_bytes: Arc<AtomicUsize>,
}

pub(crate) fn bounded_payload_channel(
    item_capacity: usize,
    byte_capacity: usize,
) -> (RpiDepthPayloadSender, RpiDepthPayloadReceiver) {
    let (sender, receiver) = mpsc::sync_channel(item_capacity);
    let retained_bytes = Arc::new(AtomicUsize::new(0));
    (
        RpiDepthPayloadSender {
            sender,
            retained_bytes: Arc::clone(&retained_bytes),
            byte_capacity,
        },
        RpiDepthPayloadReceiver {
            receiver,
            retained_bytes,
        },
    )
}

impl RpiDepthPayloadSender {
    pub(crate) fn try_send(&self, payload: RpiDepthPayload) -> Result<(), RpiDepthQueueError> {
        let bytes = payload.charged_bytes();
        if self
            .retained_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(bytes)
                    .filter(|next| *next <= self.byte_capacity)
            })
            .is_err()
        {
            return Err(RpiDepthQueueError::Full);
        }
        match self.sender.try_send(ChargedPayload { payload, bytes }) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                self.release(bytes);
                Err(RpiDepthQueueError::Full)
            }
            Err(TrySendError::Disconnected(_)) => {
                self.release(bytes);
                Err(RpiDepthQueueError::Disconnected)
            }
        }
    }

    fn release(&self, bytes: usize) {
        self.retained_bytes.fetch_sub(bytes, Ordering::AcqRel);
    }
}

impl RpiDepthPayloadReceiver {
    pub(crate) fn try_recv(&self) -> Result<RpiDepthPayload, TryRecvError> {
        self.receiver.try_recv().map(|value| {
            self.retained_bytes.fetch_sub(value.bytes, Ordering::AcqRel);
            value.payload
        })
    }
}

pub struct RpiDepthAdapter {
    receiver: RpiDepthPayloadReceiver,
    cancelled: Arc<AtomicBool>,
    abort_registry: Arc<RpiSocketAbortRegistry>,
    status: Arc<Mutex<RpiDepthStatus>>,
    provenance: SourceProvenanceAuthority,
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl RpiDepthAdapter {
    pub fn start(config: RpiDepthConfig) -> Result<Self, RpiDepthError> {
        validate(&config)?;
        let (sender, receiver) =
            bounded_payload_channel(config.channel_capacity, RPI_SOURCE_QUEUE_BYTE_CAPACITY);
        let cancelled = Arc::new(AtomicBool::new(false));
        let abort_registry = Arc::new(RpiSocketAbortRegistry::default());
        let status = Arc::new(Mutex::new(RpiDepthStatus::default()));
        let provenance = SourceProvenanceAuthority::new(
            config.identity.source_revision,
            config.identity.source_fingerprint,
        );
        let worker_cancelled = Arc::clone(&cancelled);
        let worker_registry = Arc::clone(&abort_registry);
        let worker_status = Arc::clone(&status);
        let worker_provenance = provenance.clone();
        let join = std::thread::Builder::new()
            .name("v2-binance-rpi-depth".to_owned())
            .spawn(move || {
                worker::run(
                    config,
                    sender,
                    worker_cancelled,
                    worker_registry,
                    worker_status,
                    worker_provenance,
                );
            })
            .map_err(|error| {
                RpiDepthError::new(
                    RpiDepthErrorCode::Transport,
                    format!("RPI worker failed to start: {error}"),
                )
            })?;
        Ok(Self {
            receiver,
            cancelled,
            abort_registry,
            status,
            provenance,
            join: Mutex::new(Some(join)),
        })
    }

    pub fn poll(&self) -> Option<RpiDepthPayload> {
        match self.receiver.try_recv() {
            Ok(mut payload) => {
                let provenance = self.provenance.load();
                payload
                    .update_provenance(provenance.source_revision, provenance.source_fingerprint);
                Some(payload)
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        }
    }

    pub fn update_provenance(&self, source_revision: u64, source_fingerprint: u64) {
        self.provenance.update(source_revision, source_fingerprint);
    }

    #[must_use]
    pub fn status(&self) -> RpiDepthStatus {
        self.status
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default()
    }

    /// Returns an immutable status snapshot without waiting for the worker lock.
    #[must_use]
    pub fn try_status(&self) -> Option<RpiDepthStatus> {
        self.status.try_lock().ok().map(|value| value.clone())
    }

    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.abort_registry.abort_current();
        if let Ok(mut join) = self.join.lock()
            && let Some(worker) = join.take()
        {
            let _ = worker.join();
        }
    }
}

impl Drop for RpiDepthAdapter {
    fn drop(&mut self) {
        self.stop();
    }
}

fn validate(config: &RpiDepthConfig) -> Result<(), RpiDepthError> {
    if config.identity.market_family != FuturesMarketFamily::UsdM {
        return Err(RpiDepthError::new(
            RpiDepthErrorCode::UnsupportedRoute,
            "RPI depth supports Binance USD-M only",
        ));
    }
    if config.identity.symbol.trim().is_empty()
        || config.identity.pair.trim().is_empty()
        || config.channel_capacity == 0
        || config.reconnect_limit == 0
        || config.websocket_endpoint.trim().is_empty()
        || config.exchange_info_endpoint.trim().is_empty()
        || config.snapshot_endpoint.trim().is_empty()
    {
        return Err(RpiDepthError::new(
            RpiDepthErrorCode::InvalidProviderValue,
            "invalid RPI depth configuration",
        ));
    }
    Ok(())
}

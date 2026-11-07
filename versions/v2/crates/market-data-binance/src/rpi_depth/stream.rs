use std::{
    collections::VecDeque,
    io::Read,
    mem::size_of,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    thread,
    time::Duration,
};

use reqwest::{Url, blocking::Client, redirect, retry};
use tungstenite::{Error as WebSocketError, Message};

use super::connect::{RpiWebSocket, set_established_timeout};
use super::contract::{
    RpiDepthConfig, RpiDepthError, RpiDepthErrorCode, RpiRequestTelemetry, RpiRestRequestKind,
    RpiTransportPolicy,
};
use crate::SourceProvenanceAuthority;

pub(crate) const RPI_BOOTSTRAP_BUFFER_BYTE_CAPACITY: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RpiBufferedFrame {
    bytes: Vec<u8>,
    transport_receive_time_us: u64,
}

impl RpiBufferedFrame {
    pub(crate) fn new(bytes: Vec<u8>, transport_receive_time_us: u64) -> Self {
        Self {
            bytes,
            transport_receive_time_us,
        }
    }

    pub(crate) fn charged_bytes(&self) -> usize {
        size_of::<Self>().saturating_add(self.bytes.capacity())
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) const fn transport_receive_time_us(&self) -> u64 {
        self.transport_receive_time_us
    }
}

pub(crate) struct RpiBootstrapBuffer {
    frames: VecDeque<RpiBufferedFrame>,
    item_capacity: usize,
    byte_capacity: usize,
    retained_bytes: usize,
}

impl RpiBootstrapBuffer {
    pub(crate) fn with_limits(item_capacity: usize, byte_capacity: usize) -> Self {
        Self {
            frames: VecDeque::with_capacity(item_capacity),
            item_capacity,
            byte_capacity,
            retained_bytes: 0,
        }
    }

    pub(crate) fn try_push(&mut self, frame: RpiBufferedFrame) -> Result<(), RpiDepthError> {
        let next_bytes = self
            .retained_bytes
            .checked_add(frame.charged_bytes())
            .ok_or_else(bootstrap_overflow)?;
        if self.frames.len() >= self.item_capacity || next_bytes > self.byte_capacity {
            return Err(bootstrap_overflow());
        }
        self.retained_bytes = next_bytes;
        self.frames.push_back(frame);
        Ok(())
    }

    pub(crate) fn pop_front(&mut self) -> Option<RpiBufferedFrame> {
        let frame = self.frames.pop_front()?;
        self.retained_bytes = self.retained_bytes.saturating_sub(frame.charged_bytes());
        Some(frame)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.frames.len()
    }

    #[cfg(test)]
    pub(crate) const fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }
}

pub(crate) fn buffer_until_snapshot(
    websocket: &mut RpiWebSocket,
    rest: &RpiRestClient,
    snapshot_url: &str,
    policy: RpiTransportPolicy,
    cancelled: Arc<AtomicBool>,
    item_capacity: usize,
) -> Result<(Vec<u8>, RpiBootstrapBuffer), RpiDepthError> {
    let bootstrap_poll = policy
        .established_read_timeout
        .min(Duration::from_millis(10));
    set_established_timeout(websocket, bootstrap_poll)?;
    let result = thread::scope(|scope| {
        let (sender, receiver) = mpsc::sync_channel(1);
        let request_cancelled = Arc::clone(&cancelled);
        scope.spawn(move || {
            let result = rest.get(
                snapshot_url,
                RpiRestRequestKind::Snapshot,
                &request_cancelled,
            );
            let _ = sender.send(result);
        });
        let mut buffer =
            RpiBootstrapBuffer::with_limits(item_capacity, RPI_BOOTSTRAP_BUFFER_BYTE_CAPACITY);
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(cancelled_error());
            }
            match websocket.read() {
                Ok(Message::Text(value)) => {
                    buffer.try_push(RpiBufferedFrame::new(value.into_bytes(), crate::now_us()))?
                }
                Ok(Message::Binary(value)) => {
                    buffer.try_push(RpiBufferedFrame::new(value, crate::now_us()))?
                }
                Ok(Message::Ping(value)) => websocket
                    .send(Message::Pong(value))
                    .map_err(websocket_error)?,
                Ok(Message::Close(_)) => return Err(transport("RPI WebSocket closed")),
                Ok(_) => {}
                Err(WebSocketError::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => return Err(websocket_error(error)),
            }
            match receiver.try_recv() {
                Ok(snapshot) => return snapshot.map(|bytes| (bytes, buffer)),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    return Err(transport("RPI snapshot worker disconnected"));
                }
            }
        }
    });
    let restored = set_established_timeout(websocket, policy.established_read_timeout);
    match (result, restored) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

fn bootstrap_overflow() -> RpiDepthError {
    RpiDepthError::new(
        RpiDepthErrorCode::OversizedPayload,
        "RPI bootstrap buffer exceeds its item or byte bound",
    )
}

#[derive(Clone)]
pub struct RpiRestClient {
    host: String,
    client: Client,
    policy: RpiTransportPolicy,
    telemetry: Arc<RpiRequestTelemetry>,
}

impl RpiRestClient {
    pub fn new(
        host: &str,
        address: SocketAddr,
        policy: RpiTransportPolicy,
        telemetry: Arc<RpiRequestTelemetry>,
    ) -> Result<Self, RpiDepthError> {
        if host.trim().is_empty() {
            return Err(invalid("RPI REST host is empty"));
        }
        let client = Client::builder()
            .retry(retry::never())
            .no_proxy()
            .redirect(redirect::Policy::none())
            .connect_timeout(policy.connect_timeout)
            .timeout(policy.request_timeout)
            .resolve(host, address)
            .build()
            .map_err(|error| transport(format!("RPI REST client failed: {error}")))?;
        Ok(Self {
            host: host.to_owned(),
            client,
            policy,
            telemetry,
        })
    }

    pub fn get(
        &self,
        endpoint: &str,
        kind: RpiRestRequestKind,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, RpiDepthError> {
        if cancelled.load(Ordering::Acquire) {
            return Err(cancelled_error());
        }
        let url =
            Url::parse(endpoint).map_err(|error| invalid(format!("invalid RPI URL: {error}")))?;
        if url.host_str() != Some(self.host.as_str()) {
            return Err(invalid("RPI URL host differs from pre-resolved host"));
        }
        self.telemetry.record(kind);
        let response = self
            .client
            .get(url)
            .timeout(self.policy.request_timeout)
            .send()
            .map_err(|error| transport(format!("RPI REST request failed: {error}")))?;
        if response.status().is_redirection() {
            return Err(transport("RPI REST redirect rejected"));
        }
        if !response.status().is_success() {
            return Err(transport(format!(
                "RPI REST status rejected: {}",
                response.status()
            )));
        }
        let maximum = self.policy.max_response_bytes;
        let mut body = Vec::with_capacity(maximum.min(64 * 1024));
        response
            .take(maximum.saturating_add(1) as u64)
            .read_to_end(&mut body)
            .map_err(|error| transport(format!("RPI REST body failed: {error}")))?;
        if body.len() > maximum {
            return Err(RpiDepthError::new(
                RpiDepthErrorCode::OversizedPayload,
                "RPI REST body exceeds byte bound",
            ));
        }
        if cancelled.load(Ordering::Acquire) {
            return Err(cancelled_error());
        }
        Ok(body)
    }
}

pub(crate) fn identity_with_provenance(
    config: &RpiDepthConfig,
    provenance: &SourceProvenanceAuthority,
) -> super::contract::RpiDepthIdentity {
    let provenance = provenance.load();
    config
        .identity
        .with_provenance(provenance.source_revision, provenance.source_fingerprint)
}

pub(crate) const fn delta_reaches_snapshot(final_update_id: u64, snapshot_update_id: u64) -> bool {
    final_update_id >= snapshot_update_id
}

fn invalid(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::InvalidProviderValue, message)
}

fn transport(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::Transport, message)
}

fn websocket_error(error: WebSocketError) -> RpiDepthError {
    transport(format!("RPI WebSocket failed: {error}"))
}

fn cancelled_error() -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::Cancelled, "RPI REST cancelled")
}

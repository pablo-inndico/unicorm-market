use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use reqwest::Url;
use tungstenite::{Error as WebSocketError, Message};

use super::{
    adapter::{RpiDepthPayloadSender, RpiDepthQueueError},
    connect::{
        RpiSocketAbortRegistry, RpiWebSocket, connect_preselected_websocket_until, endpoint_port,
        endpoint_with_query, resolve_host, resolve_host_until, shared_rest_host, websocket_url,
    },
    contract::{
        RpiDepthConfig, RpiDepthError, RpiDepthErrorCode, RpiDepthParseContext, RpiDepthPayload,
        RpiDepthStatus, RpiRequestTelemetry, RpiRestRequestKind,
    },
    deadline::{interruptible_backoff, reconnect_backoff},
    parser::{parse_rpi_delta, parse_rpi_instrument_grid, parse_rpi_snapshot},
    stream::{
        RpiRestClient, buffer_until_snapshot, delta_reaches_snapshot, identity_with_provenance,
    },
};
use crate::{SourceProvenanceAuthority, now_us};

pub(crate) fn run(
    config: RpiDepthConfig,
    sender: RpiDepthPayloadSender,
    cancelled: Arc<AtomicBool>,
    registry: Arc<RpiSocketAbortRegistry>,
    status: Arc<Mutex<RpiDepthStatus>>,
    provenance: SourceProvenanceAuthority,
) {
    for attempt in 0..config.reconnect_limit {
        if cancelled.load(Ordering::Acquire) {
            return;
        }
        let generation = config
            .generation_floor
            .saturating_add(u64::from(attempt))
            .saturating_add(1);
        update_status(&status, |value| {
            value.generation = generation;
            value.recoveries = u64::from(attempt);
            value.last_error = None;
        });
        match run_generation(
            &config,
            generation,
            &sender,
            Arc::clone(&cancelled),
            Arc::clone(&registry),
            &status,
            &provenance,
        ) {
            Ok(()) => return,
            Err(error) => update_status(&status, |value| {
                value.last_error = Some(Arc::from(error.to_string()));
            }),
        }
        if !interruptible_backoff(
            &cancelled,
            reconnect_backoff(config.reconnect_backoff, attempt),
        ) {
            return;
        }
    }
}

fn run_generation(
    config: &RpiDepthConfig,
    generation: u64,
    sender: &RpiDepthPayloadSender,
    cancelled: Arc<AtomicBool>,
    registry: Arc<RpiSocketAbortRegistry>,
    status: &Arc<Mutex<RpiDepthStatus>>,
    provenance: &SourceProvenanceAuthority,
) -> Result<(), RpiDepthError> {
    let grid_url = endpoint_with_query(
        &config.exchange_info_endpoint,
        &[("symbol", config.identity.symbol.as_str())],
    )?;
    let snapshot_url = endpoint_with_query(
        &config.snapshot_endpoint,
        &[
            ("symbol", config.identity.symbol.as_str()),
            ("limit", "1000"),
        ],
    )?;
    let rest_host = shared_rest_host(&grid_url, &snapshot_url)?;
    let rest_port = endpoint_port(&grid_url)?;
    let rest_addresses = resolve_host(
        &rest_host,
        rest_port,
        config.transport.request_timeout,
        &cancelled,
    )?;
    let rest_address = rest_addresses
        .select_if_active(generation, &cancelled)
        .ok_or_else(cancelled_error)?;
    let telemetry = Arc::new(RpiRequestTelemetry::default());
    let rest = RpiRestClient::new(
        &rest_host,
        rest_address,
        config.transport,
        Arc::clone(&telemetry),
    )?;
    let grid_bytes = rest.get(
        grid_url.as_str(),
        RpiRestRequestKind::ExchangeInfo,
        &cancelled,
    )?;
    let metadata = parse_rpi_instrument_grid(&grid_bytes, &config.identity, now_us(), generation)?;
    require_active(&cancelled)?;

    let websocket_url = websocket_url(config)?;
    let websocket_parsed = Url::parse(&websocket_url)
        .map_err(|error| invalid(format!("invalid RPI WebSocket endpoint: {error}")))?;
    let websocket_host = websocket_parsed
        .host_str()
        .ok_or_else(|| invalid("RPI WebSocket host is absent"))?;
    let establishment_deadline = Instant::now() + config.transport.establishment_timeout;
    let websocket_addresses = resolve_host_until(
        websocket_host,
        endpoint_port(&websocket_parsed)?,
        establishment_deadline,
        &cancelled,
    )?;
    let websocket_address = websocket_addresses
        .select_if_active(generation, &cancelled)
        .ok_or_else(cancelled_error)?;
    let mut websocket = connect_preselected_websocket_until(
        &websocket_url,
        websocket_address,
        config.transport,
        establishment_deadline,
        Arc::clone(&cancelled),
        registry,
    )?;
    require_active(&cancelled)?;

    let (snapshot_bytes, mut buffered) = buffer_until_snapshot(
        &mut websocket,
        &rest,
        snapshot_url.as_str(),
        config.transport,
        Arc::clone(&cancelled),
        config.channel_capacity,
    )?;
    let received = now_us();
    let snapshot = parse_rpi_snapshot(
        &snapshot_bytes,
        &metadata,
        &RpiDepthParseContext {
            identity: identity_with_provenance(config, provenance),
            source_generation: generation,
            transport_receive_time_us: received,
            admission_time_us: now_us(),
            apply_ordinal: 0,
        },
    )?;
    let snapshot_update_id = snapshot
        .snapshot_update_id()
        .ok_or_else(|| invalid("RPI snapshot parser returned a delta"))?;
    publish(sender, snapshot, status)?;
    let mut deltas = DeltaSink {
        config,
        generation,
        metadata,
        sender,
        status,
        provenance,
        snapshot_update_id,
        ordinal: 1,
    };
    while let Some(frame) = buffered.pop_front() {
        deltas.admit(frame.bytes(), frame.transport_receive_time_us())?;
    }
    read_deltas(&mut websocket, cancelled, &mut deltas)
}

struct DeltaSink<'a> {
    config: &'a RpiDepthConfig,
    generation: u64,
    metadata: super::metadata::RpiDepthMetadata,
    sender: &'a RpiDepthPayloadSender,
    status: &'a Arc<Mutex<RpiDepthStatus>>,
    provenance: &'a SourceProvenanceAuthority,
    snapshot_update_id: u64,
    ordinal: u64,
}

impl DeltaSink<'_> {
    fn admit(&mut self, bytes: &[u8], transport_receive_time_us: u64) -> Result<(), RpiDepthError> {
        let payload = parse_rpi_delta(
            bytes,
            &self.metadata,
            &RpiDepthParseContext {
                identity: identity_with_provenance(self.config, self.provenance),
                source_generation: self.generation,
                transport_receive_time_us,
                admission_time_us: now_us(),
                apply_ordinal: self.ordinal,
            },
        )?;
        if !delta_reaches_snapshot(
            payload
                .final_update_id()
                .ok_or_else(|| invalid("RPI delta parser returned a snapshot"))?,
            self.snapshot_update_id,
        ) {
            return Ok(());
        }
        publish(self.sender, payload, self.status)?;
        self.ordinal = self.ordinal.saturating_add(1);
        Ok(())
    }
}

fn read_deltas(
    websocket: &mut RpiWebSocket,
    cancelled: Arc<AtomicBool>,
    deltas: &mut DeltaSink<'_>,
) -> Result<(), RpiDepthError> {
    loop {
        require_active(&cancelled)?;
        match websocket.read() {
            Ok(Message::Text(value)) => deltas.admit(value.as_bytes(), now_us())?,
            Ok(Message::Binary(value)) => deltas.admit(&value, now_us())?,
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
    }
}

fn publish(
    sender: &RpiDepthPayloadSender,
    payload: RpiDepthPayload,
    status: &Arc<Mutex<RpiDepthStatus>>,
) -> Result<(), RpiDepthError> {
    match sender.try_send(payload) {
        Ok(()) => {
            update_status(status, |value| {
                value.received = value.received.saturating_add(1)
            });
            Ok(())
        }
        Err(RpiDepthQueueError::Full) => {
            update_status(status, |value| value.drops = value.drops.saturating_add(1));
            Err(transport("RPI source queue full"))
        }
        Err(RpiDepthQueueError::Disconnected) => Err(cancelled_error()),
    }
}

fn require_active(cancelled: &AtomicBool) -> Result<(), RpiDepthError> {
    (!cancelled.load(Ordering::Acquire))
        .then_some(())
        .ok_or_else(cancelled_error)
}

fn update_status(status: &Arc<Mutex<RpiDepthStatus>>, update: impl FnOnce(&mut RpiDepthStatus)) {
    if let Ok(mut status) = status.lock() {
        update(&mut status);
    }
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
    RpiDepthError::new(RpiDepthErrorCode::Cancelled, "RPI worker cancelled")
}

use std::{
    future::Future,
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use hickory_resolver::Resolver;
use tokio::runtime::Builder;
use tungstenite::{
    WebSocket, client_tls_with_config, protocol::WebSocketConfig, stream::MaybeTlsStream,
};

pub use super::deadline::RpiSocketAbortRegistry;
use super::{
    contract::{
        MAX_RPI_FRAME_BYTES, RpiDepthConfig, RpiDepthError, RpiDepthErrorCode,
        RpiGenerationAddresses, RpiTransportPolicy,
    },
    deadline::{DeadlineWatchdog, remaining},
    parser::rpi_stream_name,
};
use reqwest::Url;

pub type RpiWebSocket = WebSocket<MaybeTlsStream<TcpStream>>;

pub fn resolve_future_with_deadline<F>(
    future: F,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<Vec<SocketAddr>, RpiDepthError>
where
    F: Future<Output = Result<Vec<SocketAddr>, String>>,
{
    if cancelled.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    let runtime = runtime()?;
    let result = runtime.block_on(async move {
        tokio::select! {
            biased;
            _ = super::io_cancel::until_cancelled(cancelled) => Err(cancelled_error()),
            result = tokio::time::timeout(timeout, future) => result
                .map_err(|_| timeout_error("RPI DNS deadline expired"))?
                .map_err(|error| transport_error(format!("RPI DNS failed: {error}"))),
        }
    })?;
    if cancelled.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    Ok(result)
}

pub fn resolve_host(
    host: &str,
    port: u16,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<RpiGenerationAddresses, RpiDepthError> {
    if cancelled.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    let host = host.trim_end_matches('.').to_owned();
    let addresses = resolve_future_with_deadline(
        async move {
            let resolver = Resolver::builder_tokio()
                .map_err(|error| error.to_string())?
                .build()
                .map_err(|error| error.to_string())?;
            let lookup = resolver
                .lookup_ip(host)
                .await
                .map_err(|error| error.to_string())?;
            Ok::<_, String>(
                lookup
                    .iter()
                    .map(|address| SocketAddr::new(address, port))
                    .collect::<Vec<_>>(),
            )
        },
        timeout,
        cancelled,
    )?;
    if cancelled.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    RpiGenerationAddresses::new(addresses)
}

pub(crate) fn endpoint_with_query(
    endpoint: &str,
    pairs: &[(&str, &str)],
) -> Result<Url, RpiDepthError> {
    let mut url = Url::parse(endpoint)
        .map_err(|error| invalid(format!("invalid RPI REST endpoint: {error}")))?;
    url.query_pairs_mut().extend_pairs(pairs.iter().copied());
    Ok(url)
}

pub(crate) fn websocket_url(config: &RpiDepthConfig) -> Result<String, RpiDepthError> {
    let endpoint = config.websocket_endpoint.trim_end_matches('/');
    if endpoint.is_empty() {
        return Err(invalid("RPI WebSocket endpoint is empty"));
    }
    Ok(format!(
        "{endpoint}/{}",
        rpi_stream_name(&config.identity.symbol)
    ))
}

pub(crate) fn shared_rest_host(grid: &Url, snapshot: &Url) -> Result<String, RpiDepthError> {
    let grid_host = grid
        .host_str()
        .ok_or_else(|| invalid("RPI grid host is absent"))?;
    (snapshot.host_str() == Some(grid_host))
        .then(|| grid_host.to_owned())
        .ok_or_else(|| invalid("RPI REST endpoints must share one pre-resolved host"))
}

pub(crate) fn endpoint_port(url: &Url) -> Result<u16, RpiDepthError> {
    url.port_or_known_default()
        .ok_or_else(|| invalid("RPI endpoint port is absent"))
}

pub(crate) fn resolve_host_until(
    host: &str,
    port: u16,
    deadline: Instant,
    cancelled: &AtomicBool,
) -> Result<RpiGenerationAddresses, RpiDepthError> {
    resolve_host(host, port, remaining(deadline)?, cancelled)
}

pub fn connect_preselected_websocket(
    endpoint: &str,
    address: SocketAddr,
    policy: RpiTransportPolicy,
    cancelled: Arc<AtomicBool>,
    registry: Arc<RpiSocketAbortRegistry>,
) -> Result<RpiWebSocket, RpiDepthError> {
    let deadline = Instant::now() + policy.establishment_timeout;
    connect_preselected_websocket_until(endpoint, address, policy, deadline, cancelled, registry)
}

pub fn connect_preselected_websocket_until(
    endpoint: &str,
    address: SocketAddr,
    policy: RpiTransportPolicy,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
    registry: Arc<RpiSocketAbortRegistry>,
) -> Result<RpiWebSocket, RpiDepthError> {
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::Enter);
    if cancelled.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    let connect_timeout = policy.connect_timeout.min(remaining(deadline)?);
    let socket = TcpStream::connect_timeout(&address, connect_timeout)
        .map_err(|error| transport_error(format!("RPI TCP connect failed: {error}")))?;
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::TcpConnected);
    socket
        .set_nodelay(true)
        .map_err(|error| transport_error(format!("RPI TCP nodelay failed: {error}")))?;
    set_socket_timeout(&socket, remaining(deadline)?)?;
    registry.install(
        socket
            .try_clone()
            .map_err(|error| transport_error(format!("RPI socket clone failed: {error}")))?,
    )?;
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::SocketRegistered);
    let watchdog = DeadlineWatchdog::start(deadline, Arc::clone(&registry));
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::WatchdogSpawned);
    if cancelled.load(Ordering::Acquire) {
        registry.abort_current();
    }
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::HandshakeEnter);
    let handshake = super::tls::connector().and_then(|connector| {
        client_tls_with_config(
            endpoint,
            socket,
            Some(rpi_websocket_config()),
            Some(connector),
        )
        .map(|(stream, _)| stream)
        .map_err(|error| transport_error(format!("RPI WebSocket handshake failed: {error}")))
    });
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::HandshakeExit);
    watchdog.disarm_and_join();
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::WatchdogJoined);
    if cancelled.load(Ordering::Acquire) {
        registry.abort_current();
    }
    registry.clear();
    #[cfg(test)]
    registry.mark_phase(super::phase_probe::Phase::RegistryCleared);
    let mut stream = handshake?;
    if cancelled.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    set_established_timeout(&mut stream, policy.established_read_timeout)?;
    Ok(stream)
}

pub(crate) fn rpi_websocket_config() -> WebSocketConfig {
    WebSocketConfig {
        max_message_size: Some(MAX_RPI_FRAME_BYTES),
        max_frame_size: Some(MAX_RPI_FRAME_BYTES),
        ..WebSocketConfig::default()
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, RpiDepthError> {
    Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|error| transport_error(format!("RPI DNS runtime failed: {error}")))
}

fn set_socket_timeout(socket: &TcpStream, timeout: Duration) -> Result<(), RpiDepthError> {
    socket
        .set_read_timeout(Some(timeout))
        .and_then(|()| socket.set_write_timeout(Some(timeout)))
        .map_err(|error| transport_error(format!("RPI socket timeout failed: {error}")))
}

pub(crate) fn set_established_timeout(
    stream: &mut RpiWebSocket,
    timeout: Duration,
) -> Result<(), RpiDepthError> {
    let socket = match stream.get_mut() {
        MaybeTlsStream::Plain(socket) => socket,
        MaybeTlsStream::NativeTls(stream) => stream.get_mut(),
        MaybeTlsStream::Rustls(stream) => &mut stream.sock,
        _ => return Err(transport_error("unsupported RPI TLS stream")),
    };
    set_socket_timeout(socket, timeout)
}

fn cancelled_error() -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::Cancelled, "RPI operation cancelled")
}

fn invalid(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::InvalidProviderValue, message)
}

fn timeout_error(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::Timeout, message)
}

fn transport_error(message: impl Into<String>) -> RpiDepthError {
    RpiDepthError::new(RpiDepthErrorCode::Transport, message)
}

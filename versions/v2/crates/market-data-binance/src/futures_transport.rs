//! Bounded transport for the Binance Futures routes.
//!
//! Every wait in a futures recovery attempt has an explicit bound: TCP
//! establishment, the WebSocket handshake, each REST request, and (for the
//! continuously updating depth route) silence on an established stream. An
//! expired bound fails the attempt, which records an explicit loss boundary and
//! lets the existing recovery loop publish a strictly newer source generation.
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use reqwest::{Url, blocking::Client};
use serde_json::Value;
use tungstenite::{WebSocket, client_tls_with_config, stream::MaybeTlsStream};
use v2_runtime_core::{DepthSnapshot, InstrumentGrid};

use super::Failure;
use crate::{AdapterConfig, now_us, parse_instrument_grid, parse_snapshot_with_grid};

#[path = "address_memory.rs"]
mod address_memory;
pub(crate) use address_memory::AddressMemory;

/// WebSocket carried by a TCP stream whose timeouts this module owns.
pub(crate) type FuturesSocket = WebSocket<MaybeTlsStream<BoundedStream>>;

/// TCP stream whose expired read/write bound is `TimedOut`, never `WouldBlock`.
///
/// The OS reports an expired socket timeout as `WouldBlock`. During the TLS
/// handshake native-tls passes that on as a non-blocking interruption, which
/// tungstenite treats as a bug and panics on ("TLS handshake not blocked").
/// As `TimedOut` it is an ordinary handshake failure, so the attempt ends as
/// a transport loss.
pub(crate) struct BoundedStream(TcpStream);

fn expired(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::WouldBlock {
        io::Error::new(io::ErrorKind::TimedOut, error)
    } else {
        error
    }
}

impl Read for BoundedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(expired)
    }
}

impl Write for BoundedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf).map_err(expired)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().map_err(expired)
    }
}

/// Opens the stream within `timeout` for each establishment phase.
///
/// The handshake runs with the same read/write bound; a stalled handshake is a
/// transport failure instead of an unbounded wait.
pub(crate) fn connect_bounded(endpoint: &str, timeout: Duration) -> Result<FuturesSocket, Failure> {
    connect_remembering(AddressMemory::process(), endpoint, timeout)
}

/// `connect_bounded` on an explicit address memory.
pub(crate) fn connect_remembering(
    memory: &AddressMemory,
    endpoint: &str,
    timeout: Duration,
) -> Result<FuturesSocket, Failure> {
    let url = Url::parse(endpoint).map_err(|error| Failure::transport(error.to_string()))?;
    let host = url
        .host_str()
        .ok_or_else(|| Failure::transport("stream endpoint has no host".to_owned()))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| Failure::transport("stream endpoint has no port".to_owned()))?;
    let target = (host.to_owned(), port);
    let addresses = memory.lookup(host, port, timeout, move || {
        target.to_socket_addrs().map(Iterator::collect)
    })?;
    let mut last_error = "stream endpoint resolved to no address".to_owned();
    for address in addresses {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => {
                let bounded = stream
                    .set_read_timeout(Some(timeout))
                    .and_then(|()| stream.set_write_timeout(Some(timeout)));
                bounded.map_err(|error| Failure::transport(error.to_string()))?;
                let (socket, _) =
                    client_tls_with_config(endpoint, BoundedStream(stream), None, None)
                        .map_err(|error| Failure::transport(format!("handshake: {error}")))?;
                return Ok(socket);
            }
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(Failure::transport(last_error))
}

/// Runs name resolution on a helper thread and waits at most `timeout`.
///
/// The system resolver cannot be cancelled. A stalled lookup is left to finish
/// on its detached thread while this attempt fails as a transport loss.
pub(crate) fn resolve_within<F>(timeout: Duration, resolve: F) -> Result<Vec<SocketAddr>, Failure>
where
    F: FnOnce() -> io::Result<Vec<SocketAddr>> + Send + 'static,
{
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("binance-dns".to_owned())
        .spawn(move || {
            let _ = sender.send(resolve());
        })
        .map_err(|error| Failure::transport(format!("DNS thread: {error}")))?;
    match receiver.recv_timeout(timeout) {
        Ok(Ok(addresses)) => Ok(addresses),
        Ok(Err(error)) => Err(Failure::transport(format!("DNS: {error}"))),
        Err(RecvTimeoutError::Timeout) => Err(Failure::transport(format!(
            "DNS resolution exceeded {} ms",
            timeout.as_millis()
        ))),
        Err(RecvTimeoutError::Disconnected) => Err(Failure::transport(
            "DNS resolver thread ended without a result".to_owned(),
        )),
    }
}

/// Replaces the handshake read bound with the stream's idle bound.
///
/// `None` restores a blocking read for routes that may be legitimately quiet.
pub(crate) fn set_stream_read_timeout(
    socket: &mut FuturesSocket,
    limit: Option<Duration>,
) -> Result<(), Failure> {
    let stream = match socket.get_mut() {
        MaybeTlsStream::Plain(stream) => &mut stream.0,
        MaybeTlsStream::NativeTls(stream) => &mut stream.get_mut().0,
        MaybeTlsStream::Rustls(stream) => &mut stream.sock.0,
        _ => return Err(Failure::transport("unsupported TLS stream".to_owned())),
    };
    stream
        .set_read_timeout(limit)
        .map_err(|error| Failure::transport(error.to_string()))
}

/// Tracks the last message on an established stream.
pub(crate) struct StreamLiveness {
    limit: Option<Duration>,
    last_message: Instant,
}

impl StreamLiveness {
    pub(crate) fn new(limit: Option<Duration>) -> Self {
        Self {
            limit,
            last_message: Instant::now(),
        }
    }

    pub(crate) fn observe(&mut self) {
        self.last_message = Instant::now();
    }

    /// Fails once the stream has been silent for longer than its idle bound.
    pub(crate) fn check(&self) -> Result<(), Failure> {
        match self.limit {
            Some(limit) if self.last_message.elapsed() > limit => Err(Failure::transport(format!(
                "stream silent for more than {} ms",
                limit.as_millis()
            ))),
            _ => Ok(()),
        }
    }
}

/// Parses the snapshot with the attempt's grid. A snapshot that does not fit
/// it drops the grid, so the next attempt fetches exchangeInfo again.
pub(crate) fn fetch_snapshot(
    config: &AdapterConfig,
    source_generation: u64,
    cached_grid: &mut Option<InstrumentGrid>,
) -> Result<DepthSnapshot, String> {
    let grid = instrument_grid(config, cached_grid)?;
    let query = [
        ("symbol", config.symbol.to_ascii_uppercase()),
        ("limit", "1000".to_owned()),
    ];
    let payload = get_json(config, &config.snapshot_endpoint, &query)?;
    parse_snapshot_with_grid(&config.symbol, &payload, now_us(), source_generation, grid)
        .inspect_err(|_| *cached_grid = None)
}

/// The grid already known to this adapter, or a fresh one from exchangeInfo.
pub(crate) fn instrument_grid(
    config: &AdapterConfig,
    cached_grid: &mut Option<InstrumentGrid>,
) -> Result<InstrumentGrid, String> {
    match *cached_grid {
        Some(grid) => Ok(grid),
        None => Ok(*cached_grid.insert(fetch_grid(config)?)),
    }
}

pub(crate) fn fetch_grid(config: &AdapterConfig) -> Result<InstrumentGrid, String> {
    let payload = get_json(config, &config.exchange_info_endpoint, &[])?;
    parse_instrument_grid(&config.symbol, &payload)
}

fn get_json(
    config: &AdapterConfig,
    endpoint: &str,
    query: &[(&str, String)],
) -> Result<Value, String> {
    let memory = AddressMemory::process();
    get_json_remembering(memory, config.transport_timeout, endpoint, query)
}

/// Resolves the host through `memory` and pins the request to that answer, so
/// a REST call shares the stream's bound and its fallback when DNS is silent.
pub(crate) fn get_json_remembering(
    memory: &AddressMemory,
    timeout: Duration,
    endpoint: &str,
    query: &[(&str, String)],
) -> Result<Value, String> {
    let url = Url::parse(endpoint).map_err(|error| error.to_string())?;
    let mut builder = Client::builder().connect_timeout(timeout).timeout(timeout);
    if let (Some(host), Some(port)) = (url.domain(), url.port_or_known_default()) {
        let target = (host.to_owned(), port);
        let addresses = memory
            .lookup(host, port, timeout, move || {
                target.to_socket_addrs().map(Iterator::collect)
            })
            .map_err(|failure| failure.detail().to_owned())?;
        builder = builder.resolve_to_addrs(host, &addresses);
    }
    builder
        .build()
        .map_err(|error| error.to_string())?
        .get(endpoint)
        .query(query)
        .send()
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "dns_bound_spec.rs"]
mod dns_bound_spec;

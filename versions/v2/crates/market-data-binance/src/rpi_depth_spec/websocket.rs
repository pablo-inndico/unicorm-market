use std::{
    io::Write,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::net::{drain_request, spawn_server, transport_policy};
use crate::rpi_depth::{
    MAX_RPI_FRAME_BYTES, RpiBootstrapBuffer, RpiBufferedFrame, RpiRequestTelemetry, RpiRestClient,
    RpiSocketAbortRegistry, RpiTransportPolicy, buffer_until_snapshot,
    connect_preselected_websocket, resolve_future_with_deadline, rpi_websocket_config,
};
use tungstenite::{Message, accept};

fn policy() -> RpiTransportPolicy {
    transport_policy()
}

#[test]
fn bootstrap_buffer_preserves_transport_order_and_enforces_both_bounds() {
    let first = RpiBufferedFrame::new(vec![1_u8; 32], 11);
    let second = RpiBufferedFrame::new(vec![2_u8; 32], 12);
    let one_frame_bytes = first.charged_bytes();
    let mut buffer = RpiBootstrapBuffer::with_limits(1, one_frame_bytes);

    assert!(buffer.try_push(first).is_ok());
    assert!(buffer.try_push(second).is_err(), "item bound must reject");
    assert_eq!(buffer.len(), 1);
    assert_eq!(buffer.retained_bytes(), one_frame_bytes);
    let retained = buffer.pop_front().expect("first frame");
    assert_eq!(retained.transport_receive_time_us(), 11);
    assert_eq!(retained.bytes(), &[1_u8; 32]);
    assert_eq!(buffer.retained_bytes(), 0);

    let oversized = RpiBufferedFrame::new(vec![3_u8; 64], 13);
    let mut byte_limited =
        RpiBootstrapBuffer::with_limits(2, oversized.charged_bytes().saturating_sub(1));
    assert!(
        byte_limited.try_push(oversized).is_err(),
        "byte bound must reject"
    );
    assert_eq!(byte_limited.len(), 0);
}

#[test]
fn websocket_parser_rejects_frames_before_allocating_above_the_provider_bound() {
    let config = rpi_websocket_config();

    assert_eq!(config.max_message_size, Some(MAX_RPI_FRAME_BYTES));
    assert_eq!(config.max_frame_size, Some(MAX_RPI_FRAME_BYTES));
}

#[test]
fn real_websocket_deltas_are_bounded_while_snapshot_rest_is_delayed() {
    let websocket_release = Arc::new(AtomicBool::new(false));
    let server_release = Arc::clone(&websocket_release);
    let (websocket_address, websocket_accepts, websocket_worker) = spawn_server(move |stream| {
        stream.set_nonblocking(false).expect("blocking test socket");
        stream
            .set_read_timeout(None)
            .expect("no server read timeout");
        stream
            .set_write_timeout(None)
            .expect("no server write timeout");
        let mut websocket = accept(stream).expect("server WebSocket handshake");
        websocket
            .send(Message::Text("first".to_owned()))
            .expect("first delta");
        websocket
            .send(Message::Binary(vec![2_u8; 64]))
            .expect("second delta");
        let deadline = Instant::now() + Duration::from_millis(500);
        while !server_release.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
    });
    let (rest_address, rest_accepts, rest_worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        thread::sleep(Duration::from_millis(80));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
            .expect("snapshot response");
    });
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let mut websocket = connect_preselected_websocket(
        &format!("ws://rpi.test:{}/ws", websocket_address.port()),
        websocket_address,
        policy(),
        Arc::new(AtomicBool::new(false)),
        registry,
    )
    .expect("client WebSocket");
    let telemetry = Arc::new(RpiRequestTelemetry::default());
    let rest = RpiRestClient::new("rpi.test", rest_address, policy(), telemetry)
        .expect("pre-resolved REST client");
    let cancelled = Arc::new(AtomicBool::new(false));

    let (snapshot, mut buffered) = buffer_until_snapshot(
        &mut websocket,
        &rest,
        &format!("http://rpi.test:{}/snapshot", rest_address.port()),
        policy(),
        cancelled,
        4,
    )
    .expect("bounded concurrent bootstrap");

    assert_eq!(snapshot, b"{}");
    assert_eq!(buffered.len(), 2);
    let first = buffered.pop_front().expect("first buffered delta");
    let second = buffered.pop_front().expect("second buffered delta");
    assert_eq!(first.bytes(), b"first");
    assert_eq!(second.bytes(), &[2_u8; 64]);
    assert!(first.transport_receive_time_us() > 0);
    assert!(second.transport_receive_time_us() >= first.transport_receive_time_us());
    assert_eq!(websocket_accepts.load(Ordering::Relaxed), 1);
    assert_eq!(rest_accepts.load(Ordering::Relaxed), 1);
    websocket_release.store(true, Ordering::Release);
    websocket_worker.join().expect("WebSocket server");
    rest_worker.join().expect("REST server");
}

#[test]
fn cancellation_before_dns_prevents_resolver_work() {
    let cancelled = AtomicBool::new(true);
    let calls = Arc::new(AtomicU64::new(0));
    let future_calls = Arc::clone(&calls);
    let future = async move {
        future_calls.fetch_add(1, Ordering::Relaxed);
        Ok(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443)])
    };

    assert!(resolve_future_with_deadline(future, Duration::from_millis(100), &cancelled).is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn preselected_websocket_never_uses_default_hostname_resolution() {
    let (address, accepts, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        stream
            .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")
            .expect("response");
    });
    let registry = Arc::new(RpiSocketAbortRegistry::default());

    assert!(
        connect_preselected_websocket(
            &format!(
                "ws://hostname-that-must-not-resolve.invalid:{}/ws",
                address.port()
            ),
            address,
            policy(),
            Arc::new(AtomicBool::new(false)),
            registry,
        )
        .is_err()
    );
    worker.join().expect("server");
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
}

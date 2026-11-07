use std::{
    future::pending,
    io::Write,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::net::{drain_request, spawn_server, transport_policy};
use crate::rpi_depth::{
    RpiSocketAbortRegistry, RpiTransportPolicy, connect_preselected_websocket,
    connect_preselected_websocket_until, resolve_future_with_deadline,
};

static TIMING_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn stalled_rest_and_websocket_dns_each_consume_one_absolute_deadline() {
    let _guard = TIMING_LOCK.lock().expect("timing lock");
    for route in ["rest", "websocket"] {
        let cancelled = AtomicBool::new(false);
        let started = Instant::now();
        let result = resolve_future_with_deadline(
            pending::<Result<Vec<SocketAddr>, String>>(),
            Duration::from_millis(100),
            &cancelled,
        );

        assert!(result.is_err(), "{route} DNS must time out");
        assert!(started.elapsed() < Duration::from_millis(200));
    }
}

#[test]
fn dns_and_upgrade_share_one_non_resetting_establishment_deadline() {
    let _guard = TIMING_LOCK.lock().expect("timing lock");
    let (address, accepts, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        for byte in b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n" {
            if stream.write_all(&[*byte]).is_err() {
                break;
            }
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(10));
        }
    });
    let mut policy = transport_policy();
    policy.establishment_timeout = Duration::from_millis(400);
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let started = Instant::now();
    let deadline = started + Duration::from_millis(120);

    thread::sleep(Duration::from_millis(80));
    assert!(
        connect_preselected_websocket_until(
            &format!("ws://rpi.test:{}/ws", address.port()),
            address,
            policy,
            deadline,
            Arc::new(AtomicBool::new(false)),
            Arc::clone(&registry),
        )
        .is_err()
    );
    assert!(started.elapsed() < Duration::from_millis(250));
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    assert_eq!(registry.active_count(), 0);
    worker.join().expect("server");
}

#[test]
fn trickled_http_upgrade_is_forced_closed_by_joined_watchdog() {
    let _guard = TIMING_LOCK.lock().expect("timing lock");
    let (address, accepts, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        let prefix = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n";
        for byte in prefix {
            if stream.write_all(&[*byte]).is_err() {
                break;
            }
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(8));
        }
    });
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let started = Instant::now();

    assert!(
        connect_preselected_websocket(
            &format!("ws://rpi.test:{}/ws", address.port()),
            address,
            transport_policy(),
            Arc::new(AtomicBool::new(false)),
            Arc::clone(&registry),
        )
        .is_err()
    );
    assert!(started.elapsed() < Duration::from_millis(275));
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    assert_eq!(registry.active_count(), 0);
    worker.join().expect("server");
}

#[test]
fn trickled_tls_handshake_is_forced_closed_by_joined_watchdog() {
    use crate::rpi_depth::phase_probe::OwnedServer;
    let _guard = TIMING_LOCK.lock().expect("timing lock");
    let (address, accepts, worker) = spawn_server(|mut stream| {
        for _ in 0..250 {
            if stream.write_all(&[0x16]).is_err() {
                break;
            }
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(10));
        }
    });
    let server = OwnedServer::new(worker);
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let started = Instant::now();
    let probe = registry.enable_phase_probe(started);
    let result = connect_preselected_websocket(
        &format!("wss://rpi.test:{}/ws", address.port()),
        address,
        transport_policy(),
        Arc::new(AtomicBool::new(false)),
        Arc::clone(&registry),
    );
    let elapsed = started.elapsed();
    let joined = server.join();
    let phases = probe.report();
    println!(
        "RPI_TLS_PHASES_US={:?};lost={};duplicates={};returned_us={}",
        phases.labeled_us(),
        phases.lost,
        phases.duplicates,
        elapsed.as_micros(),
    );
    assert!(result.is_err());
    assert!(
        elapsed < Duration::from_millis(1_250),
        "watchdog returned after {elapsed:?}"
    );
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    assert_eq!(registry.active_count(), 0);
    joined.expect("server");
    assert!(phases.complete(), "incomplete TLS diagnostic phase capture");
}

#[test]
fn supervisor_cancellation_forces_socket_abort_before_join_budget() {
    let _guard = TIMING_LOCK.lock().expect("timing lock");
    let (address, _, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        for _ in 0..50 {
            if stream.write_all(b"H").is_err() {
                break;
            }
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(10));
        }
    });
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let cancelled = Arc::new(AtomicBool::new(false));
    let connector_cancelled = Arc::clone(&cancelled);
    let connector_registry = Arc::clone(&registry);
    let endpoint = format!("ws://rpi.test:{}/ws", address.port());
    let started = Instant::now();
    let connector = thread::spawn(move || {
        connect_preselected_websocket(
            &endpoint,
            address,
            RpiTransportPolicy::default(),
            connector_cancelled,
            connector_registry,
        )
    });
    thread::sleep(Duration::from_millis(30));
    cancelled.store(true, Ordering::Release);
    registry.abort_current();

    assert!(connector.join().expect("connector").is_err());
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(registry.active_count(), 0);
    worker.join().expect("server");
}

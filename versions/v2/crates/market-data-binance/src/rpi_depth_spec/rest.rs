use std::{
    io::Write,
    net::SocketAddr,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::net::{drain_request, spawn_same_host_redirect, spawn_server};
use crate::rpi_depth::{
    RpiGenerationAddresses, RpiRequestTelemetry, RpiRestClient, RpiRestRequestKind,
    RpiTransportPolicy,
};

const HOST: &str = "rpi.test";

fn test_policy() -> RpiTransportPolicy {
    RpiTransportPolicy {
        connect_timeout: Duration::from_millis(50),
        establishment_timeout: Duration::from_millis(150),
        request_timeout: Duration::from_millis(150),
        established_read_timeout: Duration::from_millis(50),
        max_response_bytes: 64,
    }
}

fn client(
    address: SocketAddr,
    policy: RpiTransportPolicy,
) -> (RpiRestClient, Arc<RpiRequestTelemetry>) {
    let telemetry = Arc::new(RpiRequestTelemetry::default());
    let client =
        RpiRestClient::new(HOST, address, policy, Arc::clone(&telemetry)).expect("RPI client");
    (client, telemetry)
}

fn url(address: SocketAddr, path: &str) -> String {
    format!("http://{HOST}:{}{path}", address.port())
}

#[test]
fn delayed_headers_use_one_absolute_request_deadline() {
    let (address, accepts, worker) = spawn_server(|stream| {
        drain_request(&stream);
        thread::sleep(Duration::from_millis(300));
    });
    let (client, _) = client(address, test_policy());
    let started = Instant::now();

    assert!(
        client
            .get(
                &url(address, "/exchangeInfo"),
                RpiRestRequestKind::ExchangeInfo,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert!(started.elapsed() < Duration::from_millis(275));
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    worker.join().expect("server");
}

#[test]
fn trickled_chunked_body_does_not_restart_the_request_deadline() {
    let (address, accepts, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .expect("headers");
        for _ in 0..10 {
            let _ = stream.write_all(b"1\r\na\r\n");
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(35));
        }
    });
    let (client, _) = client(address, test_policy());
    let started = Instant::now();

    assert!(
        client
            .get(
                &url(address, "/rpiDepth"),
                RpiRestRequestKind::Snapshot,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert!(started.elapsed() < Duration::from_millis(275));
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    worker.join().expect("server");
}

#[test]
fn response_body_above_byte_cap_fails_closed() {
    let (address, _, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        let body = vec![b'x'; 65];
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .expect("headers");
        stream.write_all(&body).expect("body");
    });
    let (client, _) = client(address, test_policy());

    assert!(
        client
            .get(
                &url(address, "/rpiDepth"),
                RpiRestRequestKind::Snapshot,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    worker.join().expect("server");
}

#[test]
fn protocol_nack_is_one_request_one_weight_and_no_internal_retry() {
    let (address, accepts, worker) = spawn_server(|stream| {
        drain_request(&stream);
        drop(stream);
    });
    let (client, telemetry) = client(address, test_policy());

    assert!(
        client
            .get(
                &url(address, "/rpiDepth"),
                RpiRestRequestKind::Snapshot,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    worker.join().expect("server");
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    assert_eq!(telemetry.requests(), 1);
    assert_eq!(telemetry.weight(), 20);
}

#[test]
fn redirect_is_rejected_without_a_follow_on_socket() {
    let (trap_address, trap_accepts, trap_worker) = spawn_server(|_| {});
    let (address, accepts, worker) = spawn_server(move |mut stream| {
        drain_request(&stream);
        write!(
            stream,
            "HTTP/1.1 302 Found\r\nLocation: http://redirect.test:{}/escape\r\nContent-Length: 0\r\n\r\n",
            trap_address.port()
        )
        .expect("redirect");
    });
    let (client, _) = client(address, test_policy());

    assert!(
        client
            .get(
                &url(address, "/rpiDepth"),
                RpiRestRequestKind::Snapshot,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    worker.join().expect("origin");
    trap_worker.join().expect("trap");
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    assert_eq!(trap_accepts.load(Ordering::Relaxed), 0);
}

#[test]
fn same_host_redirect_is_rejected_without_a_second_request() {
    let (address, accepts, worker) = spawn_same_host_redirect();
    let (client, telemetry) = client(address, test_policy());

    assert!(
        client
            .get(
                &url(address, "/first"),
                RpiRestRequestKind::ExchangeInfo,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    worker.join().expect("server");
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
    assert_eq!(telemetry.requests(), 1);
}

#[test]
fn blocked_preselected_address_never_attempts_second_resolved_address() {
    // Both peers block: the address set is sorted, so which one generation 0
    // selects depends on the ports the OS hands out.
    let blocking = |stream| {
        drain_request(&stream);
        thread::sleep(Duration::from_millis(300));
    };
    let (first, first_accepts, first_worker) = spawn_server(blocking);
    let (second, second_accepts, second_worker) = spawn_server(blocking);
    let addresses = RpiGenerationAddresses::new(vec![first, second]).expect("addresses");
    let selected = addresses.select(0).expect("selected");
    let (client, _) = client(selected, test_policy());
    let cancelled = AtomicBool::new(false);

    assert!(
        client
            .get(
                &url(selected, "/rpiDepth"),
                RpiRestRequestKind::Snapshot,
                &cancelled
            )
            .is_err()
    );
    cancelled.store(true, Ordering::Release);
    first_worker.join().expect("first");
    second_worker.join().expect("second");
    let (selected_accepts, other_accepts) = if selected == first {
        (first_accepts, second_accepts)
    } else {
        (second_accepts, first_accepts)
    };
    assert_eq!(selected_accepts.load(Ordering::Relaxed), 1);
    assert_eq!(other_accepts.load(Ordering::Relaxed), 0);
    assert!(addresses.select_if_active(1, &cancelled).is_none());
}

#[test]
fn rpi_rest_ignores_system_proxy() {
    if std::env::var_os("V2_RPI_PROXY_CHILD").is_none() {
        let status = Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "spec::rpi_depth::rest::rpi_rest_ignores_system_proxy",
                "--nocapture",
            ])
            .env("V2_RPI_PROXY_CHILD", "1")
            .env("ALL_PROXY", "http://proxy.test:9")
            .env("HTTP_PROXY", "http://proxy.test:9")
            .env_remove("NO_PROXY")
            .status()
            .expect("proxy-isolated child");
        assert!(status.success());
        return;
    }

    let (address, accepts, worker) = spawn_server(|mut stream| {
        drain_request(&stream);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
            .expect("response");
    });
    let (client, _) = client(address, test_policy());
    assert!(
        client
            .get(
                &url(address, "/exchangeInfo"),
                RpiRestRequestKind::ExchangeInfo,
                &AtomicBool::new(false)
            )
            .is_ok()
    );
    worker.join().expect("origin");
    assert_eq!(accepts.load(Ordering::Relaxed), 1);
}

#[test]
fn cancellation_during_rest_finishes_below_supervisor_join_budget() {
    let (address, _, worker) = spawn_server(|stream| {
        drain_request(&stream);
        thread::sleep(Duration::from_millis(300));
    });
    let (client, _) = client(address, test_policy());
    let cancelled = Arc::new(AtomicBool::new(false));
    let request_cancelled = Arc::clone(&cancelled);
    let request_url = url(address, "/exchangeInfo");
    let started = Instant::now();
    let request = thread::spawn(move || {
        client.get(
            &request_url,
            RpiRestRequestKind::ExchangeInfo,
            &request_cancelled,
        )
    });
    thread::sleep(Duration::from_millis(20));
    cancelled.store(true, Ordering::Release);

    assert!(request.join().expect("request").is_err());
    assert!(started.elapsed() < Duration::from_millis(275));
    worker.join().expect("server");
}

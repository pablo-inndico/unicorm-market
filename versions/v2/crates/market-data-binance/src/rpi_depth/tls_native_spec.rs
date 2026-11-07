use super::super::{RpiSocketAbortRegistry, RpiTransportPolicy, connect_preselected_websocket};
use super::{fixture, *};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
use tungstenite::{HandshakeError, error::TlsError, stream::MaybeTlsStream};

#[test]
#[ignore = "owned local TLS fixture; separately admitted exact native execution"]
fn trusted_fixture_handshake_exercises_the_real_rustls_socket_timeout_arm() {
    let config = fixture::trusted_config();
    let server = fixture::Server::start(false);
    let mut connection =
        fixture::client(Some(Connector::Rustls(config)), "rpi.test", server.address)
            .expect("verified local TLS and WebSocket handshake");
    let timeout = Duration::from_millis(37);
    let result = super::super::connect::set_established_timeout(&mut connection, timeout);
    let applied = match connection.get_ref() {
        MaybeTlsStream::Rustls(stream) => stream.sock.read_timeout().unwrap(),
        _ => panic!("trusted fixture must use the RPI Rustls transport"),
    };
    drop(connection);
    server.finish();
    result.unwrap();
    assert_eq!(applied, Some(timeout));
}

#[test]
#[ignore = "owned local TLS fixture; separately admitted exact native execution"]
fn production_root_bundle_rejects_the_public_test_ca() {
    let server = fixture::Server::start(false);
    let failure = fixture::client(Some(connector().unwrap()), "rpi.test", server.address)
        .expect_err("test CA must not become production trust");
    server.finish();
    assert!(
        matches!(
            fixture::certificate_error(&failure),
            Some(rustls::CertificateError::UnknownIssuer)
        ),
        "{failure:?}"
    );
}

#[test]
#[ignore = "owned local TLS fixture; separately admitted exact native execution"]
fn a_trusted_fixture_root_does_not_disable_hostname_verification() {
    let config = fixture::trusted_config();
    let server = fixture::Server::start(false);
    let failure = fixture::client(
        Some(Connector::Rustls(config)),
        "wrong.test",
        server.address,
    )
    .expect_err("foreign hostname must fail verification");
    server.finish();
    assert!(
        matches!(
            fixture::certificate_error(&failure),
            Some(
                rustls::CertificateError::NotValidForName
                    | rustls::CertificateError::NotValidForNameContext { .. }
            )
        ),
        "{failure:?}"
    );
}

#[test]
#[ignore = "owned local TLS fixture; separately admitted exact native execution"]
fn incomplete_valid_tls_record_is_aborted_within_the_original_establishment_budget() {
    let server = fixture::Server::start(true);
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let policy = RpiTransportPolicy {
        connect_timeout: Duration::from_millis(50),
        establishment_timeout: Duration::from_millis(150),
        ..RpiTransportPolicy::default()
    };
    let started = Instant::now();
    let phases = registry.enable_phase_probe(started);
    let result = connect_preselected_websocket(
        &format!("wss://rpi.test:{}/ws", server.address.port()),
        server.address,
        policy,
        Arc::new(AtomicBool::new(false)),
        registry.clone(),
    );
    let elapsed = started.elapsed();
    server.finish();
    let phases = phases.report();
    println!(
        "RPI_VALID_TLS_PHASES_US={:?};elapsed_us={}",
        phases.labeled_us(),
        elapsed.as_micros()
    );
    assert!(result.is_err());
    assert!(
        elapsed < Duration::from_millis(275),
        "TLS deadline returned after {elapsed:?}"
    );
    assert!(phases.complete());
    assert_eq!(registry.active_count(), 0);
}

#[test]
#[ignore = "owned local TLS fixture; separately admitted exact native execution"]
fn normal_none_connector_keeps_native_tls_and_rejects_the_untrusted_fixture() {
    let server = fixture::Server::start(false);
    let failure = fixture::client(None, "rpi.test", server.address)
        .expect_err("normal default must reject the test CA");
    server.finish();
    assert!(
        matches!(
            failure.as_ref(),
            HandshakeError::Failure(tungstenite::Error::Tls(TlsError::Native(_)))
        ),
        "normal None backend changed: {failure:?}"
    );
}

#[test]
#[ignore = "owned local TLS fixture; separately admitted exact native execution"]
fn cancellation_interrupts_an_inflight_tls_wait_and_joins_before_its_deadline() {
    use std::sync::atomic::Ordering;
    let server = fixture::Server::start(true);
    let registry = Arc::new(RpiSocketAbortRegistry::default());
    let cancelled = Arc::new(AtomicBool::new(false));
    let origin = Instant::now();
    let phases = registry.enable_phase_probe(origin);
    let address = server.address;
    let policy = RpiTransportPolicy {
        connect_timeout: Duration::from_millis(50),
        establishment_timeout: Duration::from_secs(2),
        ..RpiTransportPolicy::default()
    };
    let (result, join_elapsed, cancelled_at_us) = std::thread::scope(|scope| {
        let connector_registry = registry.clone();
        let connector_cancelled = cancelled.clone();
        let connector = scope.spawn(move || {
            connect_preselected_websocket(
                &format!("wss://rpi.test:{}/ws", address.port()),
                address,
                policy,
                connector_cancelled,
                connector_registry,
            )
        });
        let ready_deadline = Instant::now() + Duration::from_secs(1);
        while registry.active_count() == 0 && Instant::now() < ready_deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(30));
        let cancelled_at_us = origin.elapsed().as_micros();
        let started = Instant::now();
        cancelled.store(true, Ordering::Release);
        registry.abort_current();
        let result = connector.join().expect("actual TLS connector join");
        (result, started.elapsed(), cancelled_at_us)
    });
    server.finish();
    let phases = phases.report();
    let stamps = phases.labeled_us();
    println!(
        "RPI_TLS_CANCEL_US={:?};cancel_at={cancelled_at_us};join_us={}",
        stamps,
        join_elapsed.as_micros()
    );
    assert!(result.is_err());
    assert!(join_elapsed < Duration::from_millis(500));
    assert!(u128::from(stamps[4].1.expect("handshake entered")) <= cancelled_at_us);
    assert!(u128::from(stamps[7].1.expect("handshake exited")) >= cancelled_at_us);
    assert!(
        stamps[5].1.is_none(),
        "cancellation must precede the two-second watchdog"
    );
    assert!(phases.complete());
    assert_eq!(registry.active_count(), 0);
}

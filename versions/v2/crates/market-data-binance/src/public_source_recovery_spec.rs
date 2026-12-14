//! Regressions for source-local network budgets and interruptible bootstrap.
use crate::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySampler,
    FundingPolicySamplerConfig,
    rpi_depth::{
        RpiDepthErrorCode, RpiRequestTelemetry, RpiRestClient, RpiRestRequestKind,
        RpiTransportPolicy,
    },
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn funding_survives_a_valid_response_after_the_old_two_second_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let _ = stream.read(&mut [0; 2048]);
                thread::sleep(Duration::from_millis(2_250));
                let body = r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.003","adjustedFundingRateFloor":"-0.003","fundingIntervalHours":8,"disclaimer":true}]"#;
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    let mut sampler = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: format!("http://{address}/fapi/v1/fundingInfo"),
        request: FundingPolicyRequest {
            symbol: "BTCUSDT".into(),
            source_revision: 17,
            source_fingerprint: 19,
            sampler_generation: 3,
            request_sequence: 0,
        },
        poll_interval: Duration::from_secs(60),
        recovery_backoff: Duration::from_secs(60),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_millis(3_500);
    let mut received = None;
    while Instant::now() < deadline {
        received = sampler.poll().expect("bounded polling");
        if received.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let status = sampler.status();
    sampler.shutdown().expect("cancel worker before assertions");
    server.join().unwrap();
    let Some(FundingPolicyDisposition::Reported(sample)) = received else {
        panic!("valid delayed funding was lost: {status:?}");
    };
    assert_eq!(
        (
            sample.adjusted_rate_cap,
            sample.adjusted_rate_floor,
            sample.funding_interval_hours
        ),
        (0.003, -0.003, 8)
    );
    assert_eq!(
        (
            sample.source_revision,
            sample.source_fingerprint,
            sample.sampler_generation,
            sample.request_sequence
        ),
        (17, 19, 3, 1)
    );
    assert_eq!(status.requests, 1, "no retry may hide an early timeout");
}

#[test]
fn rpi_cancels_pending_headers_before_the_server_releases_them() {
    for headers_sent in [false, true] {
        assert_rpi_cancellation(headers_sent);
    }
}

fn assert_rpi_cancellation(headers_sent: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let (accepted_tx, accepted_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let server = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let _ = stream.read(&mut [0; 2048]);
                if headers_sent {
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n")
                        .unwrap();
                }
                let _ = accepted_tx.send(());
                let _ = release_rx.recv_timeout(Duration::from_secs(2));
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    });
    let policy = RpiTransportPolicy {
        request_timeout: Duration::from_secs(5),
        ..Default::default()
    };
    let client = RpiRestClient::new(
        "rpi.test",
        address,
        policy,
        Arc::new(RpiRequestTelemetry::default()),
    )
    .unwrap();
    let cancelled = Arc::new(AtomicBool::new(false));
    let request_cancelled = cancelled.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let request = thread::spawn(move || {
        let result = client.get(
            &format!("http://rpi.test:{}/rpiDepth", address.port()),
            RpiRestRequestKind::Snapshot,
            &request_cancelled,
        );
        drop(client); // Completion includes client and current-thread runtime destruction.
        let _ = done_tx.send(result);
    });
    let accepted = accepted_rx.recv_timeout(Duration::from_secs(2));
    cancelled.store(true, Ordering::Release);
    let completed_while_held = done_rx.recv_timeout(Duration::from_millis(500));
    if completed_while_held.is_ok() {
        request.join().unwrap();
        let _ = release_tx.send(());
    } else {
        let _ = release_tx.send(()); // Always release and join on a failing proof.
        request.join().unwrap();
    }
    server.join().unwrap();
    accepted.expect("request must reach the controlled source");
    let result = completed_while_held.expect("cancellation waited for a blocked network response");
    assert_eq!(result.unwrap_err().code(), RpiDepthErrorCode::Cancelled);
}

#[test]
fn rpi_cancels_pending_dns_without_waiting_for_the_new_network_budget() {
    let cancelled = Arc::new(AtomicBool::new(false));
    let request_cancelled = cancelled.clone();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let request = thread::spawn(move || {
        let result = crate::rpi_depth::resolve_future_with_deadline(
            async move {
                entered_tx.send(()).unwrap();
                std::future::pending::<Result<Vec<std::net::SocketAddr>, String>>().await
            },
            Duration::from_secs(5),
            &request_cancelled,
        );
        let _ = done_tx.send(result);
    });
    let entered = entered_rx.recv_timeout(Duration::from_secs(2));
    cancelled.store(true, Ordering::Release);
    let completed_while_pending = done_rx.recv_timeout(Duration::from_millis(500));
    request.join().unwrap();
    entered.expect("controlled DNS future must be polled");
    let result = completed_while_pending.expect("cancellation waited for pending DNS deadline");
    assert_eq!(result.unwrap_err().code(), RpiDepthErrorCode::Cancelled);
}

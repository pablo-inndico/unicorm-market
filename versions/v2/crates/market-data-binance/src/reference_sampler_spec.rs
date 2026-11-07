use crate::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySampler,
    FundingPolicySamplerConfig, ProviderBasisRequest, ProviderBasisSamplerConfig,
    SampledWorkerReason, SampledWorkerState, parse_funding_policy_response,
    parse_provider_basis_response,
    sampled_worker::{
        MAXIMUM_BACKOFF, MAXIMUM_RESPONSE_BYTES, REQUEST_DEADLINE, SAMPLE_QUEUE_CAPACITY,
        SHUTDOWN_JOIN_BUDGET, SampledFailureKind, SampledHttpRequest, SampledWorkerPolicy,
        bounded_retry_delay, execute, select_generation_address,
    },
};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tokio::sync::watch;

fn funding_request() -> FundingPolicyRequest {
    FundingPolicyRequest {
        symbol: "BTCUSDT".to_owned(),
        source_revision: 17,
        source_fingerprint: 19,
        sampler_generation: 3,
        request_sequence: 0,
    }
}

fn basis_request() -> ProviderBasisRequest {
    ProviderBasisRequest {
        pair: "BTCUSDT".to_owned(),
        source_revision: 17,
        source_fingerprint: 19,
        sampler_generation: 5,
        request_sequence: 0,
    }
}

#[test]
fn provider_basis_sampler_rejects_an_empty_or_zero_cadence_configuration() {
    let mut config = ProviderBasisSamplerConfig {
        endpoint: "https://fapi.binance.com/futures/data/basis".to_owned(),
        request: basis_request(),
        poll_interval: Duration::from_secs(60),
        recovery_backoff: Duration::from_millis(250),
    };
    assert!(config.validate().is_ok());
    config.poll_interval = Duration::ZERO;
    assert!(config.validate().is_err());
}

#[test]
fn funding_policy_parser_keeps_cap_floor_interval_and_provenance() {
    let body = r#"[
        {
            "symbol":"ETHUSDT",
            "adjustedFundingRateCap":"0.01",
            "adjustedFundingRateFloor":"-0.01",
            "fundingIntervalHours":8,
            "disclaimer":false
        },
        {
            "symbol":"BTCUSDT",
            "adjustedFundingRateCap":"0.0075",
            "adjustedFundingRateFloor":"-0.0075",
            "fundingIntervalHours":4,
            "disclaimer":false
        }
    ]"#;

    let parsed = parse_funding_policy_response(body, &funding_request(), 1_000, 1_040)
        .expect("valid adjustment response");
    let FundingPolicyDisposition::Reported(sample) = parsed else {
        panic!("matching symbol must produce one adjustment sample");
    };

    assert_eq!(sample.symbol, "BTCUSDT");
    assert_eq!(sample.adjusted_rate_cap, 0.0075);
    assert_eq!(sample.adjusted_rate_floor, -0.0075);
    assert_eq!(sample.funding_interval_hours, 4);
    assert_eq!(sample.request_started_us, 1_000);
    assert_eq!(sample.received_at_us, 1_040);
    assert_eq!(sample.source_revision, 17);
    assert_eq!(sample.source_fingerprint, 19);
    assert_eq!(sample.sampler_generation, 3);
    assert_eq!(sample.request_sequence, 0);
}

#[test]
fn missing_funding_policy_symbol_is_not_reported_without_fabricated_defaults() {
    let parsed = parse_funding_policy_response("[]", &funding_request(), 2_000, 2_010)
        .expect("empty adjustment response is valid");

    assert_eq!(
        parsed,
        FundingPolicyDisposition::NotReported {
            symbol: "BTCUSDT".to_owned(),
            request_started_us: 2_000,
            received_at_us: 2_010,
            source_revision: 17,
            source_fingerprint: 19,
            sampler_generation: 3,
            request_sequence: 0,
        }
    );
}

#[test]
fn funding_policy_rejects_zero_interval_inverted_bounds_and_shape_changes() {
    for body in [
        r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.01","adjustedFundingRateFloor":"-0.01","fundingIntervalHours":0,"disclaimer":false}]"#,
        r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"-0.02","adjustedFundingRateFloor":"0.02","fundingIntervalHours":8,"disclaimer":false}]"#,
        r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.01","adjustedFundingRateFloor":"-0.01","fundingIntervalHours":8,"disclaimer":"changed"}]"#,
    ] {
        assert!(
            parse_funding_policy_response(body, &funding_request(), 1, 2).is_err(),
            "invalid policy must fail closed: {body}"
        );
    }
}

#[test]
fn provider_basis_parser_keeps_period_prices_rates_and_blank_optional_rate() {
    let body = r#"[
        {
            "indexPrice":"60000.00",
            "contractType":"PERPETUAL",
            "basisRate":"0.0005",
            "futuresPrice":"60030.00",
            "annualizedBasisRate":"",
            "basis":"30.00",
            "pair":"BTCUSDT",
            "timestamp":1720000000000
        }
    ]"#;

    let sample = parse_provider_basis_response(
        body,
        &basis_request(),
        1_720_000_000_000_010,
        1_720_000_000_000_050,
    )
    .expect("valid provider basis response");

    assert_eq!(sample.pair, "BTCUSDT");
    assert_eq!(sample.contract_type, "PERPETUAL");
    assert_eq!(sample.period, "5m");
    assert_eq!(sample.index_price, 60_000.0);
    assert_eq!(sample.futures_price, 60_030.0);
    assert_eq!(sample.absolute_basis, 30.0);
    assert_eq!(sample.basis_rate, 0.0005);
    assert_eq!(sample.annualized_basis_rate, None);
    assert_eq!(sample.period_start_us, 1_720_000_000_000_000);
    assert_eq!(sample.received_at_us, 1_720_000_000_000_050);
    assert_eq!(sample.source_revision, 17);
    assert_eq!(sample.source_fingerprint, 19);
    assert_eq!(sample.sampler_generation, 5);
    assert_eq!(sample.request_sequence, 0);
}

#[test]
fn provider_basis_rejects_wrong_identity_non_positive_prices_and_multiple_rows() {
    for body in [
        r#"[{"indexPrice":"60000","contractType":"CURRENT_QUARTER","basisRate":"0.1","futuresPrice":"60030","annualizedBasisRate":"0.2","basis":"30","pair":"BTCUSDT","timestamp":1}]"#,
        r#"[{"indexPrice":"0","contractType":"PERPETUAL","basisRate":"0.1","futuresPrice":"60030","annualizedBasisRate":"0.2","basis":"30","pair":"BTCUSDT","timestamp":1}]"#,
        r#"[{"indexPrice":"60000","contractType":"PERPETUAL","basisRate":"0.1","futuresPrice":"60030","annualizedBasisRate":"0.2","basis":"30","pair":"ETHUSDT","timestamp":1}]"#,
        r#"[{"indexPrice":"60000","contractType":"PERPETUAL","basisRate":"0.1","futuresPrice":"60030","annualizedBasisRate":"0.2","basis":"30","pair":"BTCUSDT","timestamp":1},{"indexPrice":"60000","contractType":"PERPETUAL","basisRate":"0.1","futuresPrice":"60030","annualizedBasisRate":"0.2","basis":"30","pair":"BTCUSDT","timestamp":1}]"#,
    ] {
        assert!(
            parse_provider_basis_response(body, &basis_request(), 1, 2).is_err(),
            "invalid basis must fail closed: {body}"
        );
    }
}

#[test]
fn sampled_worker_freezes_transport_and_queue_bounds() {
    assert_eq!(SAMPLE_QUEUE_CAPACITY, 32);
    assert_eq!(MAXIMUM_RESPONSE_BYTES, 1_048_576);
    assert_eq!(REQUEST_DEADLINE, Duration::from_secs(2));
    assert_eq!(SHUTDOWN_JOIN_BUDGET, Duration::from_millis(2_500));
    assert_eq!(MAXIMUM_BACKOFF, Duration::from_secs(60));
}

#[test]
fn sampled_worker_backoff_is_exponential_bounded_and_resettable() {
    let base = Duration::from_millis(250);
    assert_eq!(bounded_retry_delay(base, 1), Duration::from_millis(250));
    assert_eq!(bounded_retry_delay(base, 2), Duration::from_millis(500));
    assert_eq!(bounded_retry_delay(base, 3), Duration::from_secs(1));
    assert_eq!(bounded_retry_delay(base, 40), MAXIMUM_BACKOFF);

    let policy = SampledWorkerPolicy::new("funding-policy", Duration::from_secs(300), base)
        .expect("valid family policy");
    assert_eq!(policy.family(), "funding-policy");
    assert_eq!(policy.poll_interval(), Duration::from_secs(300));
    assert_eq!(policy.recovery_backoff(), base);
}

#[test]
fn sampled_worker_selects_one_deterministic_address_per_generation() {
    let first = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8_080);
    let second = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8_081);
    let addresses = [second, first, second];

    assert_eq!(select_generation_address(&addresses, 0), Some(first));
    assert_eq!(select_generation_address(&addresses, 1), Some(second));
    assert_eq!(select_generation_address(&addresses, 2), Some(first));
    assert_eq!(select_generation_address(&[], 0), None);
}

#[test]
fn funding_policy_worker_preserves_provenance_and_polls_without_blocking() {
    let body = r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.01","adjustedFundingRateFloor":"-0.01","fundingIntervalHours":8,"disclaimer":false}]"#;
    let (address, server) = serve_once(move |mut stream| {
        drain_headers(&mut stream);
        write_response(&mut stream, "200 OK", &[], body.as_bytes());
    });
    let mut sampler = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: format!("http://{address}/fapi/v1/fundingInfo"),
        request: funding_request(),
        poll_interval: Duration::from_secs(30),
        recovery_backoff: Duration::from_millis(20),
    })
    .expect("worker starts");

    let starting = sampler.status();
    assert_eq!(
        (starting.source_revision, starting.source_fingerprint),
        (17, 19)
    );
    assert_eq!(starting.sampler_generation, 3);

    let started = Instant::now();
    let sample = loop {
        if let Some(sample) = sampler.poll().expect("non-blocking poll") {
            break sample;
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(10));
    };
    let FundingPolicyDisposition::Reported(sample) = sample else {
        panic!("matching adjustment must be reported");
    };
    assert_eq!(
        (sample.source_revision, sample.source_fingerprint),
        (17, 19)
    );
    assert_eq!(
        sample.sampler_generation, 3,
        "one live sampler must keep one lifecycle generation across requests"
    );
    assert_eq!(sample.request_sequence, 1);
    let status = sampler.status();
    assert_eq!(status.state, SampledWorkerState::Healthy);
    assert_eq!(status.reason, SampledWorkerReason::None);
    assert_eq!(
        (status.source_revision, status.source_fingerprint),
        (17, 19)
    );
    assert_eq!(status.queue_high_water, 1);
    sampler.shutdown().expect("bounded shutdown");
    server.join().expect("server joins");
}

#[test]
fn provenance_rotation_keeps_inflight_identity_and_updates_the_next_request() {
    let body = r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.01","adjustedFundingRateFloor":"-0.01","fundingIntervalHours":8,"disclaimer":false}]"#;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind test server");
    let address = listener.local_addr().expect("server address");
    let (accepted_sender, accepted_receiver) = mpsc::channel();
    let (release_sender, release_receiver) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut first, _) = listener.accept().expect("first request");
        drain_headers(&mut first);
        accepted_sender.send(()).expect("accepted signal");
        release_receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("release first response");
        write_response(&mut first, "200 OK", &[], body.as_bytes());
        let (mut second, _) = listener.accept().expect("second request");
        drain_headers(&mut second);
        write_response(&mut second, "200 OK", &[], body.as_bytes());
    });
    let mut sampler = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: format!("http://{address}/fapi/v1/fundingInfo"),
        request: funding_request(),
        poll_interval: Duration::from_millis(20),
        recovery_backoff: Duration::from_millis(20),
    })
    .expect("worker starts");
    accepted_receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("first request is in flight");
    sampler.update_provenance(23, 29);
    release_sender.send(()).expect("release response");

    let mut samples = Vec::new();
    let started = Instant::now();
    while samples.len() < 2 {
        if let Some(FundingPolicyDisposition::Reported(sample)) =
            sampler.poll().expect("non-blocking poll")
        {
            samples.push(sample);
        }
        assert!(started.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        (samples[0].source_revision, samples[0].source_fingerprint),
        (17, 19)
    );
    assert_eq!(
        (samples[1].source_revision, samples[1].source_fingerprint),
        (23, 29)
    );
    assert_eq!(
        [samples[0].sampler_generation, samples[1].sampler_generation],
        [3, 3],
        "provenance rotation and a second HTTP request must not fabricate source recovery"
    );
    assert_eq!(
        [samples[0].request_sequence, samples[1].request_sequence],
        [1, 2],
        "HTTP request sequence must advance independently inside one lifecycle"
    );
    sampler.shutdown().expect("bounded shutdown");
    server.join().expect("server joins");
}

#[test]
fn cancellation_drops_an_active_request_and_joins_inside_budget() {
    let (closed_sender, closed_receiver) = mpsc::channel();
    let (accepted_sender, accepted_receiver) = mpsc::channel();
    let (address, server) = serve_once(move |mut stream| {
        drain_headers(&mut stream);
        let _ = accepted_sender.send(());
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let mut byte = [0_u8; 1];
        let closed = matches!(stream.read(&mut byte), Ok(0));
        let _ = closed_sender.send(closed);
    });
    let mut sampler = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: format!("http://{address}/fapi/v1/fundingInfo"),
        request: funding_request(),
        poll_interval: Duration::from_secs(30),
        recovery_backoff: Duration::from_millis(20),
    })
    .expect("worker starts");
    accepted_receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("request reaches server");

    let started = Instant::now();
    sampler.shutdown().expect("bounded shutdown");
    assert!(started.elapsed() < SHUTDOWN_JOIN_BUDGET);
    assert!(
        closed_receiver
            .recv_timeout(Duration::from_secs(3))
            .expect("server observes request socket closure")
    );
    server.join().expect("server joins");
}

#[test]
fn protocol_nack_is_one_request_and_retry_after_is_bounded() {
    let (address, server) = serve_once(move |mut stream| {
        drain_headers(&mut stream);
        write_response(
            &mut stream,
            "429 Too Many Requests",
            &[("Retry-After", "600")],
            b"limited",
        );
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (_cancel_sender, mut cancellation) = watch::channel(false);
    let error = runtime
        .block_on(execute(http_request(address), &mut cancellation))
        .expect_err("429 must fail the request generation");

    assert_eq!(error.kind, SampledFailureKind::RateLimited);
    assert_eq!(error.retry_after, Some(MAXIMUM_BACKOFF));
    server.join().expect("exactly one request was served");
}

#[test]
fn rate_limit_status_keeps_lifecycle_generation_request_sequence_and_backoff() {
    let (address, server) = serve_once(move |mut stream| {
        drain_headers(&mut stream);
        write_response(
            &mut stream,
            "429 Too Many Requests",
            &[("Retry-After", "600")],
            b"limited",
        );
    });
    let mut sampler = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: format!("http://{address}/fapi/v1/fundingInfo"),
        request: funding_request(),
        poll_interval: Duration::from_secs(30),
        recovery_backoff: Duration::from_millis(20),
    })
    .expect("worker starts");

    let started = Instant::now();
    let status = loop {
        let status = sampler.status();
        if status.rate_limits == 1 {
            break status;
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(status.state, SampledWorkerState::RateLimited);
    assert_eq!(status.reason, SampledWorkerReason::RateLimited);
    assert_eq!(status.sampler_generation, 3);
    assert_eq!(status.request_sequence, 1);
    assert_eq!(status.requests, 1);
    assert_eq!(status.backoff_us, 60_000_000);
    sampler.shutdown().expect("bounded shutdown");
    server.join().expect("exactly one request was served");
}

#[test]
fn declared_oversized_body_fails_before_allocation() {
    let (address, server) = serve_once(move |mut stream| {
        drain_headers(&mut stream);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            MAXIMUM_RESPONSE_BYTES + 1
        );
        stream.write_all(header.as_bytes()).expect("write headers");
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (_cancel_sender, mut cancellation) = watch::channel(false);
    let error = runtime
        .block_on(execute(http_request(address), &mut cancellation))
        .expect_err("oversized body must fail closed");

    assert_eq!(error.kind, SampledFailureKind::Oversized);
    server.join().expect("server joins");
}

#[test]
fn delayed_headers_consume_one_non_resetting_absolute_deadline() {
    let (address, server) = serve_once(move |mut stream| {
        drain_headers(&mut stream);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let mut byte = [0_u8; 1];
        let _ = stream.read(&mut byte);
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (_cancel_sender, mut cancellation) = watch::channel(false);
    let started = Instant::now();
    let error = runtime
        .block_on(execute(http_request(address), &mut cancellation))
        .expect_err("headers cannot exceed the absolute deadline");

    assert_eq!(error.kind, SampledFailureKind::Timeout);
    assert!(started.elapsed() >= Duration::from_millis(1_800));
    assert!(started.elapsed() < SHUTDOWN_JOIN_BUDGET);
    server.join().expect("deadline closes request socket");
}

#[test]
fn full_family_queue_saturates_without_blocking_the_worker() {
    let body = r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.01","adjustedFundingRateFloor":"-0.01","fundingIntervalHours":8,"disclaimer":false}]"#;
    let (address, server) = serve_many(SAMPLE_QUEUE_CAPACITY + 1, move |mut stream| {
        drain_headers(&mut stream);
        write_response(&mut stream, "200 OK", &[], body.as_bytes());
    });
    let mut sampler = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: format!("http://{address}/fapi/v1/fundingInfo"),
        request: funding_request(),
        poll_interval: Duration::from_millis(5),
        recovery_backoff: Duration::from_millis(20),
    })
    .expect("worker starts");

    let started = Instant::now();
    let status = loop {
        let status = sampler.status();
        if status.state == SampledWorkerState::Saturated {
            break status;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "sampler did not saturate: {status:?}"
        );
        thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(status.queue_depth, SAMPLE_QUEUE_CAPACITY);
    assert_eq!(status.queue_high_water, SAMPLE_QUEUE_CAPACITY);
    assert_eq!(status.dropped_outputs, 1);
    assert_eq!(status.state, SampledWorkerState::Saturated);
    assert_eq!(status.reason, SampledWorkerReason::OutputSaturated);
    sampler.shutdown().expect("bounded shutdown");
    let stopped = sampler.status();
    assert_eq!(stopped.state, SampledWorkerState::Stopped);
    assert_eq!(stopped.reason, SampledWorkerReason::None);
    server.join().expect("all bounded requests served");
}

fn http_request(address: SocketAddr) -> SampledHttpRequest {
    SampledHttpRequest {
        url: format!("http://{address}/sample"),
        source_revision: 17,
        source_fingerprint: 19,
        sampler_generation: 1,
        request_sequence: 1,
        provider_weight: 0,
    }
}

fn serve_once(
    handler: impl FnOnce(TcpStream) + Send + 'static,
) -> (SocketAddr, thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind test server");
    let address = listener.local_addr().expect("server address");
    let join = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept request");
        handler(stream);
    });
    (address, join)
}

fn serve_many(
    count: usize,
    handler: impl Fn(TcpStream) + Send + 'static,
) -> (SocketAddr, thread::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind test server");
    let address = listener.local_addr().expect("server address");
    let join = thread::spawn(move || {
        for _ in 0..count {
            let (stream, _) = listener.accept().expect("accept request");
            handler(stream);
        }
    });
    (address, join)
}

fn drain_headers(stream: &mut TcpStream) {
    let mut request = Vec::new();
    let mut byte = [0_u8; 1];
    while !request.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut byte).expect("read request");
        if read == 0 {
            break;
        }
        request.push(byte[0]);
    }
}

fn write_response(stream: &mut TcpStream, status: &str, headers: &[(&str, &str)], body: &[u8]) {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    stream
        .write_all(response.as_bytes())
        .expect("write headers");
    stream.write_all(body).expect("write body");
}

use super::{
    fixture::{self, CANARY, Server},
    *,
};
use tokio::sync::watch;
#[test]
#[ignore = "owned loopback auth header RED/GREEN; explicit resource admission"]
fn exact_wire_header_and_original_provenance_survive_authenticated_execution() {
    let server = Server::new(200, "[]", "", false);
    let credential = server.credential(11);
    let (_cancel_tx, mut cancellation) = watch::channel(false);
    let result = fixture::run(execute(server.input(), credential, &mut cancellation));
    let request = server
        .finish()
        .expect("one actual HTTP header before assertions");
    let response = result.expect("actual request must complete before header assertion");
    assert!(
        fixture::header_has_key(&request),
        "one exact sensitive API-key header must reach the owned server"
    );
    assert!(!request.lines().next().unwrap().contains(CANARY));
    assert_eq!(
        (
            response.source_revision,
            response.source_fingerprint,
            response.sampler_generation,
            response.request_sequence
        ),
        (7, 19, 3, 1)
    );
    assert_eq!(response.body, b"[]");
    assert!(response.request_started_us <= response.received_at_us);
}
#[test]
#[ignore = "owned loopback echoed-body RED/GREEN; explicit resource admission"]
fn echoed_credential_is_refused_before_a_response_can_escape() {
    let server = Server::new(200, &format!("{{\"echo\":\"{CANARY}\"}}"), "", false);
    let credential = server.credential(11);
    let (_cancel_tx, mut cancellation) = watch::channel(false);
    let result = fixture::run(execute(server.input(), credential, &mut cancellation));
    server
        .finish()
        .expect("actual response fixture must join before assertions");
    assert!(
        result.is_err(),
        "echoed material must not escape the authenticated response boundary"
    );
    let error = result.unwrap_err();
    assert_eq!(error.failure.kind, SampledFailureKind::Protocol);
    assert!(!format!("{error:?}").contains(CANARY));
}

fn refused(result: Result<SampledHttpResponse, DispatchedFailure>, kind: SampledFailureKind) {
    let Err(error) = result else {
        panic!("unsafe response unexpectedly escaped");
    };
    assert_eq!(error.failure.kind, kind);
    assert!(!format!("{error:?}").contains(CANARY));
}
#[test]
#[ignore = "owned loopback rate-limit proof"]
fn rate_limit_keeps_bounded_retry_after_without_response_body() {
    let server = Server::new(429, CANARY, "Retry-After: 120\r\n", false);
    let (_tx, mut cancellation) = watch::channel(false);
    let result = fixture::run(execute(
        server.input(),
        server.credential(11),
        &mut cancellation,
    ));
    let header = server.finish().unwrap();
    let Err(error) = result else {
        panic!("rate limit is not provider data");
    };
    assert!(fixture::header_has_key(&header));
    assert_eq!(error.failure.kind, SampledFailureKind::RateLimited);
    assert_eq!(
        error.failure.retry_after,
        Some(std::time::Duration::from_secs(60))
    );
    assert!(matches!(error.notification, Notification::General));
    assert!(!format!("{error:?}").contains(CANARY));
}
#[test]
#[ignore = "two owned loopback listeners; redirected credentials must not escape"]
fn redirect_is_refused_without_contacting_the_second_destination() {
    let other = Server::new(200, "[]", "", false);
    let first = Server::new(
        302,
        CANARY,
        &format!("Location: {}\r\n", other.endpoint),
        false,
    );
    let (_tx, mut cancellation) = watch::channel(false);
    let result = fixture::run(execute(
        first.input(),
        first.credential(11),
        &mut cancellation,
    ));
    let initial = first.finish().unwrap();
    let (redirected, connections) = other.finish_with_count();
    assert!(fixture::header_has_key(&initial));
    assert!(
        redirected.is_none() && connections == 0,
        "redirect sink received an unauthorized request"
    );
    refused(result, SampledFailureKind::Transport);
}
#[test]
#[ignore = "bounded advertised and chunked oversize responses; at most4MiB fixture state"]
fn advertised_and_chunked_bodies_cannot_exceed_one_mib() {
    let body = "x".repeat(1024 * 1024 + 1);
    for chunked in [false, true] {
        let server = if chunked {
            Server::chunked(&body)
        } else {
            Server::new(200, &body, "", false)
        };
        let (_tx, mut cancellation) = watch::channel(false);
        let result = fixture::run(execute(
            server.input(),
            server.credential(11),
            &mut cancellation,
        ));
        assert!(fixture::header_has_key(&server.finish().unwrap()));
        refused(result, SampledFailureKind::Oversized);
    }
}
#[test]
#[ignore = "real2s absolute request budget across delayed headers and body"]
fn headers_do_not_renew_the_absolute_body_deadline() {
    let server = Server::delayed();
    let (_tx, mut cancellation) = watch::channel(false);
    let began = std::time::Instant::now();
    let result = fixture::run(execute(
        server.input(),
        server.credential(11),
        &mut cancellation,
    ));
    let elapsed = began.elapsed();
    let headers_sent = server.headers_sent();
    server.finish().unwrap();
    assert!(
        headers_sent,
        "the proof must reach headers before timing out on body"
    );
    refused(result, SampledFailureKind::Timeout);
    assert!(elapsed >= std::time::Duration::from_millis(1900));
    assert!(
        elapsed < std::time::Duration::from_millis(2500),
        "diagnostic deadline exceeded"
    );
}
#[test]
#[ignore = "production credential must refuse plain loopback without HTTP"]
fn unsafe_target_is_refused_before_any_http_request() {
    let server = Server::new(200, "[]", "", false);
    let credential = Credential::new(CANARY, 11).unwrap();
    let (_tx, mut cancellation) = watch::channel(false);
    let result = fixture::run(execute(server.input(), credential, &mut cancellation));
    let (received, connections) = server.finish_with_count();
    assert!(
        received.is_none() && connections == 0,
        "invalid destination consumed HTTP I/O"
    );
    refused(result, SampledFailureKind::Protocol);
}

#[test]
#[ignore = "non200 success statuses are not authenticated provider observations"]
fn non200_success_statuses_are_refused_before_a_body_is_returned() {
    for status in [201, 204, 206] {
        let server = Server::new(status, "[]", "", false);
        let (_tx, mut cancellation) = watch::channel(false);
        let result = fixture::run(execute(
            server.input(),
            server.credential(11),
            &mut cancellation,
        ));
        server.finish().unwrap();
        refused(result, SampledFailureKind::Protocol);
    }
}

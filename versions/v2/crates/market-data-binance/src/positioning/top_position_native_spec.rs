use super::*;
use super::{
    fixture::{Server, header_has_key},
    spec::{Custody, config},
};
use crate::positioning::*;
use crate::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySampler,
    FundingPolicySamplerConfig, SampledWorkerReason, SampledWorkerState,
};
use std::{
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
const BODY: &str = r#"[{"symbol":"BTCUSDT","longShortRatio":"2.5","longAccount":"0.6","shortAccount":"0.4","timestamp":1000}]"#;
const FUNDING: &str = r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.0075","adjustedFundingRateFloor":"-0.0075","fundingIntervalHours":8,"disclaimer":false}]"#;
fn wait<T>(mut read: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < deadline, "top-position fixture deadline");
        thread::sleep(Duration::from_millis(1));
    }
}
fn start(server: &Server, custody: Option<Arc<Custody>>) -> TopTraderPositionRatioSampler {
    TopTraderPositionRatioSampler::start_configured(
        config(),
        Some(server.credential()),
        &server.endpoint,
        custody.map(|v| v as Arc<dyn TopTraderPositionRequestCustody>),
    )
    .unwrap()
}
fn peer(server: &Server) -> FundingPolicySampler {
    FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: server
            .endpoint
            .replace(TOP_TRADER_POSITION_ROUTE, "/fapi/v1/fundingInfo"),
        request: FundingPolicyRequest {
            symbol: "BTCUSDT".into(),
            source_revision: 7,
            source_fingerprint: 0,
            sampler_generation: 4,
            request_sequence: 0,
        },
        poll_interval: Duration::from_secs(300),
        recovery_backoff: Duration::from_secs(60),
    })
    .unwrap()
}
#[test]
#[ignore = "owned loopback sockets; explicit admission required"]
fn actual_header_and_provider_sample_keep_inflight_provenance() {
    let server = Server::new(200, BODY, true);
    let mut source = start(&server, None);
    let header = server.request();
    assert_eq!(source.status().family, "top-trader-position-ratio");
    assert!(header_has_key(&header));
    assert!(header.starts_with(
        "GET /futures/data/topLongShortPositionRatio?symbol=BTCUSDT&period=5m&limit=1 HTTP/1.1"
    ));
    source.update_provenance(29, 0).unwrap();
    assert!(source.update_provenance(0, 3).is_err());
    server.release();
    let TopTraderPositionRatioResponse::Reported(sample) = wait(|| source.poll().unwrap()) else {
        panic!("provider sample")
    };
    assert_eq!(
        (
            sample.request.source_revision,
            sample.request.source_fingerprint,
            sample.request.request_sequence
        ),
        (7, 0, 1)
    );
    assert_eq!(
        sample.request.access,
        TopTraderPositionAccess::Ready {
            rotation_generation: 11
        }
    );
    assert_eq!(
        (
            sample.long_short_ratio,
            sample.long_position_fraction,
            sample.short_position_fraction
        ),
        (2.5, 0.6, 0.4)
    );
    assert!(sample.request_started_us <= sample.received_at_us);
    assert_eq!(source.access(), sample.request.access);
    thread::sleep(Duration::from_millis(25));
    assert_eq!(source.status().requests, 1);
    assert!(source.shutdown().is_ok());
    assert!(source.shutdown().is_ok());
    assert_eq!(source.status().state, SampledWorkerState::Stopped);
    assert_eq!(server.finish(), 1);
}
#[test]
#[ignore = "owned loopback sockets; explicit admission required"]
fn missing_material_opens_no_connection_while_a_public_peer_flows() {
    let absent = Server::new(200, BODY, false);
    let healthy = Server::new(200, FUNDING, false);
    let custody = Arc::new(Custody::default());
    let mut public = peer(&healthy);
    let error = TopTraderPositionRatioSampler::start_configured(
        config(),
        None,
        &absent.endpoint,
        Some(custody.clone()),
    )
    .err()
    .unwrap();
    assert_eq!(error, "top-position credential unavailable");
    assert!(matches!(
        wait(|| public.poll().unwrap()),
        FundingPolicyDisposition::Reported(_)
    ));
    assert_eq!(custody.attempts.load(Ordering::Acquire), 0);
    assert!(custody.binds.lock().unwrap().is_empty());
    assert!(public.shutdown().is_ok());
    assert_eq!(absent.finish(), 0);
    assert_eq!(healthy.finish(), 1);
}
#[test]
#[ignore = "owned loopback sockets; explicit admission required"]
fn rejected_access_is_local_and_notifies_original_request_once() {
    for code in [401, 403] {
        let rejected = Server::new(
            code,
            "{\"msg\":\"synthetic-top-position-source-wire-canary\"}",
            false,
        );
        let healthy = Server::new(200, FUNDING, false);
        let custody = Arc::new(Custody::default());
        let mut source = start(&rejected, Some(custody.clone()));
        let mut public = peer(&healthy);
        let status = wait(|| {
            let s = source.status();
            (s.reason == SampledWorkerReason::Protocol && s.backoff_us == 60_000_000).then_some(s)
        });
        assert_eq!(source.access(), TopTraderPositionAccess::Rejected);
        assert_eq!(status.requests, 1);
        assert!(!format!("{status:?}").contains("synthetic-top-position-source-wire-canary"));
        assert!(source.poll().unwrap().is_none());
        assert!(matches!(
            wait(|| public.poll().unwrap()),
            FundingPolicyDisposition::Reported(_)
        ));
        let failures = custody.failures.lock().unwrap();
        assert_eq!(failures.len(), 1);
        assert_eq!(
            failures[0].1,
            TopTraderPositionRequestFailure::AccessRejected {
                rotation_generation: 11
            }
        );
        assert_eq!(
            (
                failures[0].0.source_revision,
                failures[0].0.request_sequence
            ),
            (23, 1)
        );
        drop(failures);
        assert!(source.shutdown().is_ok());
        assert!(public.shutdown().is_ok());
        assert_eq!(custody.retired.load(Ordering::Acquire), 1);
        assert_eq!(rejected.finish(), 1);
        assert_eq!(healthy.finish(), 1);
    }
}
#[test]
#[ignore = "owned loopback sockets; explicit admission required"]
fn actual_rate_limit_keeps_custody_identity_and_backoff() {
    let server = Server::new(
        429,
        "{\"msg\":\"synthetic-top-position-source-wire-canary\"}",
        false,
    );
    let custody = Arc::new(Custody::default());
    let mut source = start(&server, Some(custody.clone()));
    let status = wait(|| {
        let s = source.status();
        (s.state == SampledWorkerState::RateLimited && s.backoff_us == 60_000_000).then_some(s)
    });
    assert_eq!(
        (status.requests, status.rate_limits, status.request_sequence),
        (1, 1, 1)
    );
    assert!(!format!("{status:?}").contains("synthetic-top-position-source-wire-canary"));
    assert!(source.poll().unwrap().is_none());
    assert_eq!(
        source.access(),
        TopTraderPositionAccess::Ready {
            rotation_generation: 11
        }
    );
    let failures = custody.failures.lock().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].1, TopTraderPositionRequestFailure::RateLimited);
    assert_eq!(failures[0].0.source_revision, 23);
    drop(failures);
    assert!(source.shutdown().is_ok());
    assert_eq!(custody.retired.load(Ordering::Acquire), 1);
    assert_eq!(server.finish(), 1);
}
#[test]
#[ignore = "owned loopback sockets; explicit admission required"]
fn active_cancellation_closes_socket_and_retires_once() {
    let server = Server::new(200, BODY, true);
    let custody = Arc::new(Custody::default());
    let mut source = start(&server, Some(custody.clone()));
    assert!(header_has_key(&server.request()));
    assert!(!server.closed());
    let started = Instant::now();
    assert!(source.shutdown().is_ok());
    assert!(started.elapsed() < Duration::from_millis(2500));
    wait(|| server.closed().then_some(()));
    assert!(source.shutdown().is_ok());
    drop(source);
    let failures = custody.failures.lock().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].1, TopTraderPositionRequestFailure::Cancelled);
    assert_eq!(failures[0].0.source_revision, 23);
    drop(failures);
    assert_eq!(custody.retired.load(Ordering::Acquire), 1);
    assert_eq!(server.finish(), 1);
}
#[test]
#[ignore = "owned loopback sockets; explicit admission required"]
fn deferred_admission_reuses_ordinal_and_shutdown_accounts_queued_output() {
    let server = Server::new(200, BODY, false);
    let custody = Arc::new(Custody::default());
    custody.defer.store(true, Ordering::Release);
    let mut source = start(&server, Some(custody.clone()));
    wait(|| (custody.attempts.load(Ordering::Acquire) > 0).then_some(()));
    assert!(custody.binds.lock().unwrap().is_empty());
    assert_eq!(source.status().requests, 0);
    custody.defer.store(false, Ordering::Release);
    wait(|| (source.status().queue_depth == 1).then_some(()));
    assert_eq!(source.status().request_sequence, 1);
    assert!(source.update_provenance(29, 0).is_err());
    assert!(source.shutdown().is_ok());
    assert!(source.shutdown().is_ok());
    drop(source);
    let refused = custody.refusals.lock().unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].1,
        TopTraderPositionOutputRefusal::ShutdownRetired
    );
    let r = top_position_response_request(&refused[0].0);
    assert_eq!((r.source_revision, r.request_sequence), (23, 1));
    drop(refused);
    assert_eq!(custody.retired.load(Ordering::Acquire), 1);
    assert!(custody.failures.lock().unwrap().is_empty());
    assert_eq!(server.finish(), 1);
}

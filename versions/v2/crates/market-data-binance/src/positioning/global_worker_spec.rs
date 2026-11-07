use super::*;
use crate::positioning::GLOBAL_ACCOUNT_PERIOD_US;
use crate::{
    AdapterPairIdentity, FuturesMarketFamily, SampledWorkerReason as Reason,
    SampledWorkerState as State,
};
use crate::{
    FundingPolicyDisposition, FundingPolicyRequest, FundingPolicySampler,
    FundingPolicySamplerConfig,
};
use std::{
    cell::Cell,
    thread,
    time::{Duration, Instant},
};

use super::fixture::Server;

const BODY: &str = r#"[{"symbol":"BTCUSDT","longShortRatio":"2.5","longAccount":"0.6","shortAccount":"0.4","timestamp":1000}]"#;

fn config() -> GlobalAccountRatioSamplerConfig {
    GlobalAccountRatioSamplerConfig {
        request: GlobalAccountRatioRequest {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
            period_us: GLOBAL_ACCOUNT_PERIOD_US,
            source_revision: 7,
            source_fingerprint: 19,
            sampler_generation: 3,
            request_sequence: 0,
        },
        poll_interval_us: GLOBAL_ACCOUNT_PERIOD_US,
        recovery_backoff_us: 60_000_000,
    }
}

fn wait<T>(mut read: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(Instant::now() < deadline, "source fixture deadline");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn config_uses_integer_microseconds_and_accepts_valid_five_minute_or_slower_policy() {
    let mut config = config();
    assert!(config.validate().is_ok());
    config.request.source_fingerprint = 0;
    config.poll_interval_us *= 2;
    assert!(config.validate().is_ok());
}

#[test]
fn invalid_seed_identity_cadence_and_backoff_are_refused_before_construction() {
    let base = config();
    let mut configs = vec![base.clone(); 9];
    configs[0].request.request_sequence = 1;
    configs[1].request.source_revision = 0;
    configs[2].request.sampler_generation = 0;
    configs[3].request.market_family = FuturesMarketFamily::CoinM;
    configs[4].request.period_us += 1;
    configs[5].poll_interval_us = 0;
    configs[6].poll_interval_us = GLOBAL_ACCOUNT_PERIOD_US - 1;
    configs[7].poll_interval_us = 86_400_000_001;
    configs[8].recovery_backoff_us = 0;
    for config in configs {
        assert!(config.validate().is_err());
        assert!(
            GlobalAccountRatioSampler::start_target(config, "http://127.0.0.1:1", |_| panic!(
                "invalid config reached policy construction"
            ))
            .is_err()
        );
    }
}

#[test]
fn actual_held_request_keeps_old_identity_and_constructor_receives_exact_poll_policy() {
    let server = Server::new(200, BODY, true);
    let observed = Cell::new(None);
    let cfg = config();
    let mut sampler =
        GlobalAccountRatioSampler::start_target(cfg.clone(), &server.endpoint, |policy| {
            observed.set(Some(policy.poll_interval()))
        })
        .unwrap();
    assert_eq!(observed.get(), Some(Duration::from_micros(300_000_000)));
    let request = server.request();
    assert!(request.starts_with(
        "GET /futures/data/globalLongShortAccountRatio?symbol=BTCUSDT&period=5m&limit=1 HTTP/1.1"
    ));
    assert!(!request.to_ascii_lowercase().contains("x-mbx-apikey"));
    sampler.update_provenance(23, 0).unwrap();
    assert!(sampler.update_provenance(0, 99).is_err());
    let current = sampler.provenance.load();
    assert_eq!(
        (current.source_revision, current.source_fingerprint),
        (23, 0)
    );
    server.release();
    let GlobalAccountRatioResponse::Reported(sample) = wait(|| sampler.poll().unwrap()) else {
        panic!("actual fixture row");
    };
    assert_eq!(
        (
            sample.request.source_revision,
            sample.request.source_fingerprint
        ),
        (7, 19)
    );
    assert_eq!(sample.request.request_sequence, 1);
    assert!(sample.request_started_us <= sample.received_at_us);
    assert_eq!(sample.period_end_us, 1_000_000);
    let mut endpoint = Endpoint {
        url: ENDPOINT.to_owned(),
        request: cfg.request,
        provenance: sampler.provenance.clone(),
        custody: None,
    };
    let (next, wire) = endpoint.request(2).unwrap();
    assert_eq!(
        (
            next.source_revision,
            next.source_fingerprint,
            next.request_sequence
        ),
        (23, 0, 2)
    );
    assert_eq!((wire.source_revision, wire.source_fingerprint), (23, 0));
    assert!(endpoint.request(0).is_err());
    thread::sleep(Duration::from_millis(25)); // Early-repeat check, not a five-minute observation.
    assert_eq!(sampler.status().requests, 1);
    let stopped = sampler.shutdown();
    assert!(stopped.is_ok());
    server.finish();
}

#[test]
fn actual_rate_limit_has_no_sample_and_does_not_stop_a_healthy_funding_peer() {
    let limited = Server::new(
        429,
        r#"{"code":-1003,"msg":"synthetic-body-canary"}"#,
        false,
    );
    let healthy = Server::new(
        200,
        r#"[{"symbol":"BTCUSDT","adjustedFundingRateCap":"0.0075","adjustedFundingRateFloor":"-0.0075","fundingIntervalHours":8,"disclaimer":false}]"#,
        false,
    );
    let mut source =
        GlobalAccountRatioSampler::start_target(config(), &limited.endpoint, |_| {}).unwrap();
    let mut peer = FundingPolicySampler::start(FundingPolicySamplerConfig {
        endpoint: healthy.endpoint.clone(),
        request: FundingPolicyRequest {
            symbol: "BTCUSDT".to_owned(),
            source_revision: 7,
            source_fingerprint: 19,
            sampler_generation: 4,
            request_sequence: 0,
        },
        poll_interval: Duration::from_secs(300),
        recovery_backoff: Duration::from_secs(60),
    })
    .unwrap();
    let status = wait(|| {
        let status = source.status();
        (status.state == State::RateLimited && status.backoff_us == 60_000_000).then_some(status)
    });
    assert_eq!(
        (status.requests, status.provider_weight, status.rate_limits),
        (1, 0, 1)
    );
    assert_eq!(status.reason, Reason::RateLimited);
    assert!(!format!("{status:?}").contains("synthetic-body-canary"));
    assert!(source.poll().unwrap().is_none());
    assert!(matches!(
        wait(|| peer.poll().unwrap()),
        FundingPolicyDisposition::Reported(_)
    ));
    let source_stop = source.shutdown();
    let peer_stop = peer.shutdown();
    assert!(source_stop.is_ok());
    assert!(peer_stop.is_ok());
    limited.finish();
    healthy.finish();
}

#[test]
fn malformed_provider_body_exposes_parse_failure_without_a_numeric_output() {
    let server = Server::new(200, r#"[["BTCUSDT","2.5","0.6","0.4",1000]]"#, false);
    let mut source =
        GlobalAccountRatioSampler::start_target(config(), &server.endpoint, |_| {}).unwrap();
    let status = wait(|| {
        let status = source.status();
        (status.reason == Reason::Parse).then_some(status)
    });
    assert_eq!(status.state, State::Unavailable);
    assert_eq!(status.requests, 1);
    assert!(source.poll().unwrap().is_none());
    let stopped = source.shutdown();
    assert!(stopped.is_ok());
    server.finish();
}

#[test]
fn cancellation_joins_the_worker_before_server_cleanup_releases_any_headers() {
    let server = Server::new(200, BODY, true);
    let mut source =
        GlobalAccountRatioSampler::start_target(config(), &server.endpoint, |_| {}).unwrap();
    server.request();
    assert_eq!(source.status().state, State::Starting);
    assert!(!server.closed());
    let first_stop = source.shutdown();
    assert!(first_stop.is_ok());
    assert_eq!(source.status().state, State::Stopped);
    wait(|| server.closed().then_some(()));
    server.finish();
}

#[test]
fn response_identity_must_match_its_bound_request_and_utf8_is_strict() {
    let cfg = config();
    let mut endpoint = Endpoint {
        url: ENDPOINT.to_owned(),
        request: cfg.request,
        custody: None,
        provenance: SourceProvenanceAuthority::new(7, 19),
    };
    let (request, _) = endpoint.request(1).unwrap();
    let response = SampledHttpResponse {
        body: BODY.as_bytes().to_vec(),
        request_started_us: 2_000_000,
        received_at_us: 2_000_001,
        source_revision: 7,
        source_fingerprint: 19,
        sampler_generation: 3,
        request_sequence: 1,
    };
    assert!(matches!(
        endpoint.parse(request, response.clone()).unwrap(),
        GlobalAccountRatioResponse::Reported(_)
    ));
    let mut wrong = vec![response.clone(); 5];
    wrong[0].source_revision += 1;
    wrong[1].source_fingerprint += 1;
    wrong[2].sampler_generation += 1;
    wrong[3].request_sequence += 1;
    wrong[4].body = vec![255];
    for response in wrong {
        assert!(endpoint.parse(request, response).is_err());
    }
}

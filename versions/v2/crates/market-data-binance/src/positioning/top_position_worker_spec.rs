use super::*;
use crate::positioning::*;
use crate::sampled_worker::{
    RequestAttempt, SampledEndpoint, SampledHttpResponse, SampledOutputRefusal,
};
use crate::{AdapterPairIdentity, FuturesMarketFamily, SourceProvenance};
use std::sync::{Mutex, atomic::Ordering};

const BODY: &str = r#"[{"symbol":"BTCUSDT","longShortRatio":"2.5","longAccount":"0.6","shortAccount":"0.4","timestamp":1000}]"#;
pub(super) fn config() -> TopTraderPositionRatioSamplerConfig {
    TopTraderPositionRatioSamplerConfig {
        request: TopTraderPositionRatioRequest {
            market_family: FuturesMarketFamily::UsdM,
            symbol: AdapterPairIdentity::new("BTCUSDT").unwrap(),
            period_us: TOP_TRADER_POSITION_PERIOD_US,
            source_revision: 7,
            source_fingerprint: 0,
            sampler_generation: 3,
            request_sequence: 0,
            access: TopTraderPositionAccess::Missing,
        },
        poll_interval_us: TOP_TRADER_POSITION_PERIOD_US,
        recovery_backoff_us: 60_000_000,
    }
}
#[derive(Default)]
pub(super) struct Custody {
    pub(super) attempts: std::sync::atomic::AtomicUsize,
    pub(super) binds: Mutex<Vec<TopTraderPositionRatioRequest>>,
    pub(super) failures: Mutex<
        Vec<(
            TopTraderPositionRatioRequest,
            TopTraderPositionRequestFailure,
        )>,
    >,
    pub(super) refusals: Mutex<
        Vec<(
            TopTraderPositionRatioResponse,
            TopTraderPositionOutputRefusal,
        )>,
    >,
    pub(super) retired: std::sync::atomic::AtomicUsize,
    pub(super) defer: AtomicBool,
}
impl TopTraderPositionRequestCustody for Custody {
    fn try_bind(
        &self,
        request: TopTraderPositionRatioRequest,
    ) -> Result<TopTraderPositionRequestAdmission, TopTraderPositionCustodyError> {
        self.attempts.fetch_add(1, Ordering::AcqRel);
        if self.defer.load(Ordering::Acquire) {
            return Ok(TopTraderPositionRequestAdmission::Deferred);
        }
        self.binds.lock().unwrap().push(request);
        Ok(TopTraderPositionRequestAdmission::Bound(
            SourceProvenance::new(23, 0),
        ))
    }
    fn output_refused(
        &self,
        output: TopTraderPositionRatioResponse,
        reason: TopTraderPositionOutputRefusal,
    ) {
        self.refusals.lock().unwrap().push((output, reason));
    }
    fn request_failed(
        &self,
        request: TopTraderPositionRatioRequest,
        reason: TopTraderPositionRequestFailure,
    ) {
        self.failures.lock().unwrap().push((request, reason));
    }
    fn retire(&self) {
        self.retired.fetch_add(1, Ordering::AcqRel);
    }
}
fn endpoint(custody: Arc<Custody>) -> Endpoint {
    Endpoint {
        url: ENDPOINT.into(),
        request: config().request,
        provenance: SourceProvenanceAuthority::new(7, 0),
        custody: Some(custody),
        credential: MarketDataCredential::new("synthetic-top-position-source-canary", 11).unwrap(),
        rejected: Arc::new(AtomicBool::new(false)),
    }
}
fn bound_request() -> TopTraderPositionRatioRequest {
    TopTraderPositionRatioRequest {
        source_revision: 23,
        request_sequence: 1,
        access: TopTraderPositionAccess::Ready {
            rotation_generation: 11,
        },
        ..config().request
    }
}
fn response() -> SampledHttpResponse {
    SampledHttpResponse {
        body: BODY.as_bytes().to_vec(),
        request_started_us: 2_000_000,
        received_at_us: 2_000_001,
        source_revision: 23,
        source_fingerprint: 0,
        sampler_generation: 3,
        request_sequence: 1,
    }
}
#[test]
fn valid_source_config_uses_canonical_units_and_allows_zero_fingerprint() {
    let mut c = config();
    assert!(c.validate().is_ok());
    c.poll_interval_us = 86_400_000_000;
    assert!(c.validate().is_ok());
}
#[test]
fn invalid_source_config_is_refused_without_constructing_a_worker() {
    let mut cases = vec![config(); 10];
    cases[0].request.source_revision = 0;
    cases[1].request.sampler_generation = 0;
    cases[2].request.request_sequence = 1;
    cases[3].request.market_family = FuturesMarketFamily::CoinM;
    cases[4].request.period_us += 1;
    cases[5].poll_interval_us = TOP_TRADER_POSITION_PERIOD_US - 1;
    cases[6].poll_interval_us = 86_400_000_001;
    cases[7].recovery_backoff_us = 0;
    cases[8].request.access = TopTraderPositionAccess::Ready {
        rotation_generation: 11,
    };
    cases[9].request.access = TopTraderPositionAccess::Rejected;
    for c in cases {
        assert!(c.validate().is_err());
    }
}
#[test]
fn missing_material_refuses_before_binding_or_retirement() {
    let c = Arc::new(Custody::default());
    let error = TopTraderPositionRatioSampler::start_with_custody(config(), None, c.clone())
        .err()
        .unwrap();
    assert_eq!(error, "top-position credential unavailable");
    assert!(c.binds.lock().unwrap().is_empty());
    assert_eq!(c.retired.load(Ordering::Acquire), 0);
}
#[test]
fn actual_binding_uses_the_handle_generation_and_custody_provenance() {
    let c = Arc::new(Custody::default());
    let mut e = endpoint(c.clone());
    let (request, wire) = e.request(1).unwrap();
    assert_eq!(request, bound_request());
    assert_eq!(
        (
            wire.source_revision,
            wire.source_fingerprint,
            wire.request_sequence
        ),
        (23, 0, 1)
    );
    assert_eq!(wire.url, ENDPOINT);
    assert_eq!(wire.provider_weight, 0);
    let authorization = e.authorization().unwrap();
    assert_eq!(authorization.rotation_generation(), 11);
    assert!(!format!("{authorization:?}").contains("synthetic-top-position-source-canary"));
    assert_eq!(c.binds.lock().unwrap().len(), 1);
    assert!(e.request(0).is_err());
}
#[test]
fn deferred_binding_owns_no_ordinal_and_reuses_the_same_candidate() {
    let c = Arc::new(Custody::default());
    c.defer.store(true, Ordering::Release);
    let mut e = endpoint(c.clone());
    assert!(matches!(
        e.request_attempt(1).unwrap(),
        RequestAttempt::Deferred
    ));
    assert!(c.binds.lock().unwrap().is_empty());
    assert!(c.failures.lock().unwrap().is_empty());
    c.defer.store(false, Ordering::Release);
    assert!(
        matches!(e.request_attempt(1).unwrap(),RequestAttempt::Ready(r,_) if r==bound_request())
    );
}
#[test]
fn access_rejection_notifies_once_and_prevents_any_later_binding() {
    let c = Arc::new(Custody::default());
    let mut e = endpoint(c.clone());
    let r = bound_request();
    e.credential_rejected(&r, 12);
    assert!(!e.rejected.load(Ordering::Acquire));
    e.credential_rejected(&r, 11);
    e.credential_rejected(&r, 11);
    assert!(e.rejected.load(Ordering::Acquire));
    assert!(e.request(2).is_err());
    assert!(c.binds.lock().unwrap().is_empty());
    assert_eq!(
        *c.failures.lock().unwrap(),
        vec![(
            r,
            TopTraderPositionRequestFailure::AccessRejected {
                rotation_generation: 11
            }
        )]
    );
}
#[test]
fn typed_parse_preserves_provider_values_and_reports_each_failed_identity_once() {
    let c = Arc::new(Custody::default());
    let mut e = endpoint(c.clone());
    let r = bound_request();
    let TopTraderPositionRatioResponse::Reported(sample) = e.parse(r, response()).unwrap() else {
        panic!("provider row")
    };
    assert_eq!(
        (
            sample.long_short_ratio,
            sample.long_position_fraction,
            sample.short_position_fraction
        ),
        (2.5, 0.6, 0.4)
    );
    assert_eq!(sample.request, r);
    assert_eq!(sample.period_end_us, 1_000_000);
    let mut cases = vec![response(); 6];
    cases[0].source_revision += 1;
    cases[1].source_fingerprint += 1;
    cases[2].sampler_generation += 1;
    cases[3].request_sequence += 1;
    cases[4].body = vec![255];
    cases[5].body = b"{\"secret\":\"synthetic-top-position-source-canary\"}".to_vec();
    for response in cases {
        let error = e.parse(r, response).unwrap_err();
        assert!(!error.contains("synthetic-top-position-source-canary"));
    }
    let failures = c.failures.lock().unwrap();
    assert_eq!(failures.len(), 6);
    assert!(
        failures
            .iter()
            .all(|v| *v == (r, TopTraderPositionRequestFailure::Parse))
    );
}
#[test]
fn refused_output_keeps_original_population_and_request_identity() {
    let c = Arc::new(Custody::default());
    let mut e = endpoint(c.clone());
    let output = TopTraderPositionRatioResponse::NotReported {
        request: bound_request(),
        request_started_us: 2_000_000,
        received_at_us: 2_000_001,
    };
    assert_eq!(top_position_response_request(&output), bound_request());
    e.output_refused(&output, SampledOutputRefusal::Full);
    assert_eq!(
        *c.refusals.lock().unwrap(),
        vec![(output, TopTraderPositionOutputRefusal::Full)]
    );
}

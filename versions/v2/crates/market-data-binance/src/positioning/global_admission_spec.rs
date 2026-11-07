//! Actual sampler admission regression, with bounded loopback and owned cleanup.
use super::{fixture::Server, *};
use crate::positioning::{GlobalAccountCustodyError as E, GlobalAccountRequestAdmission as A};
use crate::{AdapterPairIdentity, FuturesMarketFamily, SourceProvenance};
use std::{
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::Instant,
};
#[derive(Default)]
struct Custody {
    attempts: AtomicUsize,
    legacy_calls: AtomicUsize,
    last_sequence: AtomicU64,
    failures: AtomicUsize,
    retired: AtomicUsize,
}
impl GlobalAccountRequestCustody for Custody {
    fn bind(&self, _: GlobalAccountRatioRequest) -> Result<SourceProvenance, E> {
        self.legacy_calls.fetch_add(1, Ordering::Relaxed);
        Err(E::Unavailable)
    }
    fn try_bind(&self, request: GlobalAccountRatioRequest) -> Result<A, E> {
        self.last_sequence
            .store(request.request_sequence, Ordering::Relaxed);
        Ok(if self.attempts.fetch_add(1, Ordering::Relaxed) == 0 {
            A::Deferred
        } else {
            A::Bound(SourceProvenance::new(31, 0))
        })
    }
    fn output_refused(&self, _: GlobalAccountRatioResponse, _: GlobalAccountOutputRefusal) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }
    fn request_failed(&self, _: GlobalAccountRatioRequest, _: GlobalAccountRequestFailure) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }
    fn retire(&self) {
        self.retired.fetch_add(1, Ordering::Relaxed);
    }
}
struct Legacy;
impl GlobalAccountRequestCustody for Legacy {
    fn bind(&self, _: GlobalAccountRatioRequest) -> Result<SourceProvenance, E> {
        Err(E::Unavailable)
    }
    fn output_refused(&self, _: GlobalAccountRatioResponse, _: GlobalAccountOutputRefusal) {}
    fn request_failed(&self, _: GlobalAccountRatioRequest, _: GlobalAccountRequestFailure) {}
    fn retire(&self) {}
}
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
#[test]
fn default_admission_preserves_legacy_unavailable_as_a_fatal_error() {
    assert_eq!(Legacy.try_bind(config().request), Err(E::Unavailable));
}
#[test]
#[ignore = "owned loopback sampler admission regression; exact resource review required"]
fn deferred_once_makes_one_http_request_at_the_same_ordinal_and_closes_cleanly() {
    let server = Server::new(200, "[]", false);
    let custody = Arc::new(Custody::default());
    let mut sampler = GlobalAccountRatioSampler::start_custodied_target(
        config(),
        &server.endpoint,
        custody.clone(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut deadline_expired = false;
    let mut stopped_without_output = false;
    let result = loop {
        match sampler.poll() {
            Ok(Some(output)) => break Ok(output),
            Ok(None) if sampler.status().state == crate::SampledWorkerState::Stopped => {
                stopped_without_output = true;
                break Err("sampler stopped before any bound output".to_owned());
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
            Ok(None) => {
                deadline_expired = true;
                break Err("unexpected fixture deadline".to_owned());
            }
            Err(error) => break Err(error),
        }
    };
    let requests = sampler.status().requests;
    let shutdown = sampler.shutdown();
    if result.is_ok() {
        assert!(server.request().contains("period=5m&limit=1"));
    }
    server.finish();
    assert!(shutdown.is_ok(), "actual sampler join failed: {shutdown:?}");
    assert_eq!(custody.retired.load(Ordering::Relaxed), 1);
    assert_eq!(
        custody.failures.load(Ordering::Relaxed),
        0,
        "unbound deferral created a failure callback"
    );
    assert!(
        !deadline_expired,
        "unexpected fixture diagnostic-deadline expiry"
    );
    if result.is_err() {
        assert!(
            stopped_without_output,
            "unexpected sampler error: {result:?}"
        );
        assert_eq!(custody.legacy_calls.load(Ordering::Relaxed), 1);
        assert_eq!(custody.attempts.load(Ordering::Relaxed), 0);
        assert_eq!(requests, 0, "old refusal must precede all HTTP I/O");
    }
    let output = result.expect("temporary pre-binding contention must not terminate the sampler");
    let request = super::super::global_response_request(&output);
    assert_eq!(
        (
            request.request_sequence,
            request.source_revision,
            request.source_fingerprint
        ),
        (1, 31, 0)
    );
    assert_eq!(requests, 1, "Deferred must not count as an HTTP request");
    assert_eq!(custody.last_sequence.load(Ordering::Relaxed), 1);
    assert_eq!(custody.attempts.load(Ordering::Relaxed), 2);
    assert_eq!(custody.legacy_calls.load(Ordering::Relaxed), 0);
}

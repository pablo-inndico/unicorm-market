//! Fixture-only single bound request, preserving the real custody contract.
use super::*;
struct OneRequest {
    inner: Arc<dyn GlobalAccountRequestCustody>,
    reserved: AtomicBool,
    bound: Arc<AtomicU64>,
}
impl GlobalAccountRequestCustody for OneRequest {
    fn bind(&self, request: Request) -> Result<SourceProvenance, Error> {
        match self.try_bind(request)? {
            Admission::Bound(p) => Ok(p),
            Admission::Deferred => Err(Error::Unavailable),
        }
    }
    fn try_bind(&self, request: Request) -> Result<Admission, Error> {
        if self
            .reserved
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(Admission::Deferred);
        }
        let result = self.inner.try_bind(request);
        if matches!(result, Ok(Admission::Bound(_))) {
            self.bound.fetch_add(1, Ordering::AcqRel);
        } else {
            self.reserved.store(false, Ordering::Release);
        }
        result
    }
    fn output_refused(&self, response: Response, cause: GlobalAccountOutputRefusal) {
        self.inner.output_refused(response, cause);
    }
    fn request_failed(&self, request: Request, cause: GlobalAccountRequestFailure) {
        self.inner.request_failed(request, cause);
    }
    fn retire(&self) {
        self.inner.retire();
    }
}
#[derive(Default)]
pub(super) struct OneFactory {
    started: AtomicBool,
    pub(super) bound: Arc<AtomicU64>,
}
impl GlobalSamplerFactory for OneFactory {
    fn start(
        &self,
        settings: &SharedSettingsSnapshot,
        generation: u64,
        custody: Arc<dyn GlobalAccountRequestCustody>,
    ) -> Result<Box<dyn GlobalSampler>, StartFailure> {
        if self.started.swap(true, Ordering::AcqRel) {
            return Err(StartFailure);
        }
        BinanceGlobalFactory.start(
            settings,
            generation,
            Arc::new(OneRequest {
                inner: custody,
                reserved: AtomicBool::new(false),
                bound: self.bound.clone(),
            }),
        )
    }
}
pub(super) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.dataset_policy.enabled = false;
    c.observation_policy.companion_recording_enabled = false;
    c.observation_policy.global_account_ratio_sampler = true;
    c.observation_policy.global_account_ratio_poll_us = GLOBAL_ACCOUNT_PERIOD_US;
    SettingsPort::new().apply(c).unwrap()
}
#[test]
fn one_request_quota_preserves_deferral_and_delegates_failure_refusal_and_retirement() {
    let s = settings();
    let inner = Arc::new(PositioningCustody::new(s.clone(), 3).unwrap());
    let bound = Arc::new(AtomicU64::new(0));
    let guard = OneRequest {
        inner: inner.clone(),
        reserved: AtomicBool::new(false),
        bound: bound.clone(),
    };
    let held = inner.state.lock().unwrap();
    assert_eq!(guard.try_bind(fixture::request(1)), Ok(Admission::Deferred));
    assert_eq!(bound.load(Ordering::Acquire), 0);
    drop(held);
    let Admission::Bound(p) = guard.try_bind(fixture::request(1)).unwrap() else {
        panic!("first unlocked bind required")
    };
    let mut request = fixture::request(1);
    request.source_revision = p.source_revision;
    request.source_fingerprint = p.source_fingerprint;
    assert_eq!(guard.try_bind(fixture::request(2)), Ok(Admission::Deferred));
    assert_eq!(bound.load(Ordering::Acquire), 1);
    assert_eq!(inner.health().unwrap().bindings, 1);
    guard.request_failed(request, GlobalAccountRequestFailure::Dns);
    assert_eq!(
        inner.peek_notice().unwrap().unwrap().outcome,
        CustodyOutcome::Failed(request, GlobalAccountRequestFailure::Dns)
    );
    guard.retire();
    assert!(inner.health().unwrap().retired);
    let other = Arc::new(PositioningCustody::new(s, 3).unwrap());
    let guard = OneRequest {
        inner: other.clone(),
        reserved: AtomicBool::new(false),
        bound: Arc::new(AtomicU64::new(0)),
    };
    guard.bind(fixture::request(1)).unwrap();
    let response = fixture::response(request);
    guard.output_refused(response, GlobalAccountOutputRefusal::Full);
    assert_eq!(
        other.peek_notice().unwrap().unwrap().outcome,
        CustodyOutcome::Refused(response, GlobalAccountOutputRefusal::Full)
    );
    guard.retire();
    assert!(other.health().unwrap().retired);
}

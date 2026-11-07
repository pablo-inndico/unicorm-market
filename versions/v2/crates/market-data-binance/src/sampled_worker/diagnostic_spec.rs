//! TEST-ONLY phase evidence; never a transport fix or functional acceptance gate.
#[path = "diagnostic_spec/error.rs"]
mod error;
#[path = "diagnostic_spec/recorder.rs"]
mod recorder;
#[path = "diagnostic_spec/server.rs"]
mod server;
use super::transport::SampledFailureKind;
use super::transport::SampledHttpRequest;
pub(super) use recorder::Phase;
use recorder::Recorder;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicU8, AtomicU16, Ordering},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ResolverRoute {
    Numeric = 1,
    Configured = 2,
}
struct Context {
    recorder: Arc<Recorder>,
    active: AtomicBool,
    status: AtomicU16,
    outcome: AtomicU8,
    route: AtomicU8,
}
static CONFIG: OnceLock<Arc<Context>> = OnceLock::new();
fn active() -> Option<&'static Context> {
    CONFIG
        .get()
        .filter(|c| c.active.load(Ordering::Acquire))
        .map(Arc::as_ref)
}
pub(super) fn begin(request: &SampledHttpRequest) {
    if let Some(c) = CONFIG.get() {
        c.begin(request);
    }
}
pub(super) fn note(phase: Phase) {
    if let Some(c) = active() {
        c.recorder.note_at(phase, Instant::now());
    }
}
pub(super) fn deadline(at: tokio::time::Instant) {
    if let Some(c) = active() {
        c.recorder.note_at(Phase::Deadline, at.into_std());
    }
}
pub(super) fn headers(status: u16) {
    if let Some(c) = active() {
        c.headers(status);
    }
}
pub(super) fn finish(kind: Option<SampledFailureKind>) {
    if let Some(c) = active() {
        c.finish(kind);
    }
}
pub(super) fn note_error(error: &(dyn std::error::Error + 'static)) {
    if let Some(c) = active() {
        c.recorder.note_error(error);
    }
}
pub(super) fn returned_error(end: Phase, error: &(dyn std::error::Error + 'static)) {
    if let Some(c) = active() {
        c.returned_error(end, error);
    }
}
pub(super) fn resolver_route(route: ResolverRoute) {
    if let Some(c) = active() {
        c.observe_route(route);
    }
}
impl Context {
    fn observe_route(&self, route: ResolverRoute) {
        if self
            .route
            .compare_exchange(0, route as u8, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            self.recorder.invalidate(1);
        }
    }
    fn route(&self) -> Option<ResolverRoute> {
        match self.route.load(Ordering::Acquire) {
            1 => Some(ResolverRoute::Numeric),
            2 => Some(ResolverRoute::Configured),
            _ => None,
        }
    }
    fn returned_error(&self, end: Phase, error: &(dyn std::error::Error + 'static)) {
        self.recorder.note_at(end, Instant::now());
        self.recorder.note_error(error);
    }
    fn new(recorder: Arc<Recorder>) -> Self {
        Self {
            recorder,
            active: AtomicBool::new(false),
            status: AtomicU16::new(0),
            outcome: AtomicU8::new(0),
            route: AtomicU8::new(0),
        }
    }
    fn begin(&self, request: &SampledHttpRequest) {
        if !self.recorder.claim(request) {
            return;
        }
        if self.active.swap(true, Ordering::AcqRel) {
            self.recorder.invalidate(1);
            return;
        }
        self.recorder.note_at(Phase::RequestBegin, Instant::now());
    }
    fn headers(&self, status: u16) {
        if self
            .status
            .compare_exchange(0, status, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            self.recorder.invalidate(1);
        }
        self.recorder.note_at(Phase::Headers, Instant::now());
    }
    fn finish(&self, kind: Option<SampledFailureKind>) {
        let code = match kind {
            None => 1,
            Some(SampledFailureKind::RateLimited) => 2,
            Some(SampledFailureKind::Timeout) => 3,
            Some(SampledFailureKind::Cancelled) => 4,
            Some(SampledFailureKind::Dns) => 5,
            Some(SampledFailureKind::Transport) => 6,
            Some(SampledFailureKind::Protocol) => 7,
            Some(SampledFailureKind::Oversized) => 8,
        };
        if self
            .outcome
            .compare_exchange(0, code, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            self.recorder.invalidate(1);
        }
        self.recorder.note_at(Phase::Outcome, Instant::now());
        self.active.store(false, Ordering::Release);
    }
    fn valid(&self, snapshot: &recorder::Snapshot) -> bool {
        use Phase::*;
        let Some(route) = self.route() else {
            return false;
        };
        let numeric = route == ResolverRoute::Numeric;
        self.status.load(Ordering::Acquire) == 429
            && self.outcome.load(Ordering::Acquire) == 2
            && !self.active.load(Ordering::Acquire)
            && self.recorder.owns(snapshot)
            && snapshot.complete_for_route(numeric)
            && snapshot.error_state == 0
            && snapshot.ordered(&[
                RequestBegin,
                ClientBegin,
                ClientEnd,
                SendBegin,
                Headers,
                Outcome,
                Cleanup,
            ])
            && (numeric
                || snapshot.ordered(&[
                    RequestBegin,
                    ResolverBuilderBegin,
                    ResolverBuilderEnd,
                    ResolverBuildBegin,
                    ResolverBuildEnd,
                    LookupBegin,
                    LookupEnd,
                    ClientBegin,
                ]))
            && snapshot.ordered(&[SendBegin, ServerAccept, ServerHeaders, Headers])
            && snapshot.ordered(&[
                ServerAccept,
                ServerHeaders,
                ServerReply,
                ServerExit,
                Cleanup,
            ])
            && snapshot.times[Outcome as usize]
                .zip(snapshot.times[Deadline as usize])
                .is_some_and(|(ended, deadline)| ended <= deadline)
    }
}

fn request() -> SampledHttpRequest {
    SampledHttpRequest {
        url: "http://127.0.0.1:1/sample".to_owned(),
        source_revision: 17,
        source_fingerprint: 19,
        sampler_generation: 1,
        request_sequence: 1,
        provider_weight: 0,
    }
}

#[path = "diagnostic_spec/recorder_spec.rs"]
mod recorder_spec;

#[test]
#[ignore = "separately reviewed ONE actual phase diagnostic; not functional acceptance"]
fn actual_immediate_429_phase_evidence() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let bound = server::Bound::bind().expect("bind one loopback fixture");
    let mut request = request();
    request.url = format!("http://{}/sample", bound.address);
    let r = Arc::new(Recorder::new(Instant::now(), &request).unwrap());
    let context = Arc::new(Context::new(r.clone()));
    let mut server = bound.start(r.clone(), |_| {}).expect("start owned server");
    let work = catch_unwind(AssertUnwindSafe(|| {
        assert!(
            CONFIG.set(context.clone()).is_ok(),
            "cold single-install context"
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (_sender, mut cancel) = tokio::sync::watch::channel(false);
        runtime.block_on(super::transport::execute(request.clone(), &mut cancel))
    }));
    let cleanup = server.finish();
    r.note_at(Phase::Cleanup, Instant::now());
    let snapshot = r.snapshot();
    println!(
        "HTTP_PHASE request={request:?} cleanup={cleanup:?} joined={} flags={} status={} outcome={} error_state={} route={:?} fixed_types_bytes={} fixture_header_bytes=8192 server_budget_s=5 io_wait_ms=20 measurement=wall_us_not_CPU exclusions=Arc_controls,allocator_metadata,HTTP_state,fixture_buffers,native_stacks,format_buffers not_RSS=true",
        server.joined.load(Ordering::Acquire),
        snapshot.flags,
        context.status.load(Ordering::Acquire),
        context.outcome.load(Ordering::Acquire),
        snapshot.error_state,
        context.route(),
        std::mem::size_of::<Recorder>()
            + std::mem::size_of::<recorder::Snapshot>()
            + std::mem::size_of::<Context>()
            + std::mem::size_of_val(&CONFIG)
    );
    for phase in Phase::ALL {
        println!(
            "PHASE {phase:?} state={} at_us={:?}",
            snapshot.states[phase as usize], snapshot.times[phase as usize]
        );
    }
    for (begin, end, next) in [
        (
            Phase::ResolverBuilderBegin,
            Phase::ResolverBuilderEnd,
            Phase::ResolverBuildBegin,
        ),
        (
            Phase::ResolverBuildBegin,
            Phase::ResolverBuildEnd,
            Phase::LookupBegin,
        ),
        (Phase::LookupBegin, Phase::LookupEnd, Phase::ClientBegin),
        (Phase::ClientBegin, Phase::ClientEnd, Phase::SendBegin),
    ] {
        println!(
            "PAIR begin={begin:?} end={end:?} state={:?}",
            snapshot.pair_for_route(
                begin,
                end,
                next,
                context.route() == Some(ResolverRoute::Numeric)
            )
        );
    }
    if let Some(detail) = &snapshot.detail {
        println!(
            "ERROR levels={} truncated={} format_error={} text={:?}",
            detail.levels,
            detail.truncated,
            detail.format_error,
            detail.text()
        );
    }
    assert!(
        cleanup.is_ok() && server.joined.load(Ordering::Acquire),
        "actual cleanup before assertions"
    );
    let result = work.unwrap_or_else(|_| panic!("request work unwound; evidence retained"));
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("expected 429; successful body omitted"),
    };
    assert_eq!(error.kind, SampledFailureKind::RateLimited);
    assert_eq!(error.retry_after, Some(Duration::from_secs(60)));
    assert!(
        snapshot.cohort.matches(&request) && context.valid(&snapshot),
        "incomplete/invalid phase evidence"
    );
}

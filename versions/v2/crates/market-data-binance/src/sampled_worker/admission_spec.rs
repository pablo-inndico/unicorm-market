//! Admission-only contracts: no transport, socket, files or native worker.
use super::*;
use crate::sampled_worker::{SampledFailureKind, SampledHttpResponse};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
#[derive(Default)]
struct Counts {
    attempts: AtomicUsize,
    failures: AtomicUsize,
}
struct Deferred {
    counts: Arc<Counts>,
    defer: usize,
    cancel: Option<watch::Sender<bool>>,
    fatal: bool,
    awaiting: Option<tokio::sync::oneshot::Sender<()>>,
}
fn http(sequence: u64) -> SampledHttpRequest {
    SampledHttpRequest {
        url: "http://unused.invalid".into(),
        source_revision: 1,
        source_fingerprint: 0,
        sampler_generation: 3,
        request_sequence: sequence,
        provider_weight: 0,
    }
}
impl SampledEndpoint for Deferred {
    type Request = u64;
    type Output = ();
    fn request(&mut self, _: u64) -> Result<(u64, SampledHttpRequest), String> {
        panic!("typed admission override must be used");
    }
    fn request_attempt(&mut self, sequence: u64) -> Result<RequestAttempt<u64>, String> {
        assert_eq!(sequence, 7, "Deferred consumed the candidate ordinal");
        let n = self.counts.attempts.fetch_add(1, Ordering::Relaxed);
        if n == 1
            && let Some(signal) = self.awaiting.take()
        {
            signal.send(()).unwrap();
        }
        if let Some(c) = &self.cancel {
            c.send(true).unwrap();
        }
        if self.fatal {
            return Err("fatal admission".into());
        }
        Ok(if n < self.defer {
            RequestAttempt::Deferred
        } else {
            RequestAttempt::Ready(sequence, http(sequence))
        })
    }
    fn request_failed(&mut self, _: &u64, _: SampledFailureKind) {
        self.counts.failures.fetch_add(1, Ordering::Relaxed);
    }
    fn parse(&mut self, _: u64, _: SampledHttpResponse) -> Result<(), String> {
        Ok(())
    }
}
struct Legacy {
    calls: usize,
    fatal: bool,
}
impl SampledEndpoint for Legacy {
    type Request = u64;
    type Output = ();
    fn request(&mut self, sequence: u64) -> Result<(u64, SampledHttpRequest), String> {
        self.calls += 1;
        if self.fatal {
            return Err("legacy fatal".into());
        }
        Ok((sequence, http(sequence)))
    }
    fn parse(&mut self, _: u64, _: SampledHttpResponse) -> Result<(), String> {
        Ok(())
    }
}
fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}
fn endpoint(defer: usize) -> Deferred {
    Deferred {
        counts: Arc::default(),
        defer,
        cancel: None,
        fatal: false,
        awaiting: None,
    }
}
#[test]
fn default_endpoint_is_called_once_and_preserves_request_identity() {
    let (_sender, mut cancellation) = watch::channel(false);
    let mut e = Legacy {
        calls: 0,
        fatal: false,
    };
    let (typed, request) = run(prepare(&mut e, 7, &mut cancellation)).unwrap().unwrap();
    assert_eq!((typed, request.request_sequence, e.calls), (7, 7, 1));
}
#[test]
fn deferral_then_ready_reuses_one_candidate_without_failure_callbacks() {
    let (_sender, mut cancellation) = watch::channel(false);
    let mut e = endpoint(2);
    let (typed, request) = run(prepare(&mut e, 7, &mut cancellation)).unwrap().unwrap();
    assert_eq!((typed, request.request_sequence), (7, 7));
    assert_eq!(e.counts.attempts.load(Ordering::Relaxed), 3);
    assert_eq!(e.counts.failures.load(Ordering::Relaxed), 0);
}
#[test]
fn cancellation_after_unbound_deferral_has_no_request_failure_callback() {
    let (sender, mut cancellation) = watch::channel(false);
    let mut e = endpoint(usize::MAX);
    e.cancel = Some(sender);
    assert!(
        run(prepare(&mut e, 7, &mut cancellation))
            .unwrap()
            .is_none()
    );
    assert_eq!(e.counts.attempts.load(Ordering::Relaxed), 1);
    assert_eq!(e.counts.failures.load(Ordering::Relaxed), 0);
}
#[test]
fn fatal_refusal_is_not_retried_or_reclassified_as_deferred() {
    let (_sender, mut cancellation) = watch::channel(false);
    let mut e = endpoint(usize::MAX);
    e.fatal = true;
    assert_eq!(
        run(prepare(&mut e, 7, &mut cancellation)).unwrap_err(),
        "fatal admission"
    );
    assert_eq!(e.counts.attempts.load(Ordering::Relaxed), 1);
    assert_eq!(e.counts.failures.load(Ordering::Relaxed), 0);
}
#[test]
fn persistent_deferral_exhausts_only_its_separate_admission_budget() {
    let (_sender, mut cancellation) = watch::channel(false);
    let mut e = endpoint(usize::MAX);
    let started = std::time::Instant::now();
    assert_eq!(
        run(prepare(&mut e, 7, &mut cancellation)).unwrap_err(),
        "sampled-request admission budget exhausted"
    );
    assert!(started.elapsed() >= ADMISSION_BUDGET);
    assert!(e.counts.attempts.load(Ordering::Relaxed) >= 1);
    assert_eq!(e.counts.failures.load(Ordering::Relaxed), 0);
}
#[test]
fn default_endpoint_fatal_error_is_preserved_without_retry() {
    let (_sender, mut cancellation) = watch::channel(false);
    let mut e = Legacy {
        calls: 0,
        fatal: true,
    };
    assert_eq!(
        run(prepare(&mut e, 7, &mut cancellation)).unwrap_err(),
        "legacy fatal"
    );
    assert_eq!(e.calls, 1);
}
#[test]
fn cancellation_wakes_the_actually_awaiting_helper_without_an_unbound_callback() {
    run(async {
        let (sender, mut cancellation) = watch::channel(false);
        let (entered, waiting) = tokio::sync::oneshot::channel();
        let mut e = endpoint(usize::MAX);
        e.awaiting = Some(entered);
        let canceller = tokio::spawn(async move {
            waiting.await.unwrap();
            sender.send(true).unwrap();
        });
        assert!(
            prepare(&mut e, 7, &mut cancellation)
                .await
                .unwrap()
                .is_none()
        );
        canceller.await.unwrap();
        assert_eq!(e.counts.attempts.load(Ordering::Relaxed), 2);
        assert_eq!(e.counts.failures.load(Ordering::Relaxed), 0);
    });
}

use super::fixture::Server;
use super::*;
use crate::positioning::*;
use crate::{AdapterPairIdentity, FuturesMarketFamily, SourceProvenance};
use std::{sync::Mutex, thread, time::Instant};

#[derive(Default)]
struct Custody {
    panic_on_bind: bool,
    binds: Mutex<Vec<GlobalAccountRatioRequest>>,
    refused: Mutex<Vec<(GlobalAccountRatioResponse, GlobalAccountOutputRefusal)>>,
    failures: Mutex<Vec<(GlobalAccountRatioRequest, GlobalAccountRequestFailure)>>,
    retired: Mutex<usize>,
}
impl GlobalAccountRequestCustody for Custody {
    fn bind(
        &self,
        r: GlobalAccountRatioRequest,
    ) -> Result<SourceProvenance, GlobalAccountCustodyError> {
        self.binds.lock().unwrap().push(r);
        assert!(!self.panic_on_bind, "fixture request panic");
        Ok(SourceProvenance::new(31, 0))
    }
    fn output_refused(&self, r: GlobalAccountRatioResponse, cause: GlobalAccountOutputRefusal) {
        self.refused.lock().unwrap().push((r, cause));
    }
    fn request_failed(&self, r: GlobalAccountRatioRequest, cause: GlobalAccountRequestFailure) {
        self.failures.lock().unwrap().push((r, cause));
    }
    fn retire(&self) {
        *self.retired.lock().unwrap() += 1;
    }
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
fn wait(mut condition: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < until, "custody fixture deadline");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn actual_held_response_uses_bound_identity_and_custody_owns_future_updates() {
    let server = Server::new(200, "[]", true);
    let custody = Arc::new(Custody::default());
    let mut sampler = GlobalAccountRatioSampler::start_custodied_target(
        config(),
        &server.endpoint,
        custody.clone(),
    )
    .unwrap();
    assert!(server.request().contains("period=5m&limit=1"));
    assert!(sampler.update_provenance(99, 100).is_err());
    server.release();
    let mut output = None;
    wait(|| {
        output = sampler.poll().unwrap();
        output.is_some()
    });
    let response = output.unwrap();
    let request = global_response_request(&response);
    assert_eq!(
        (
            request.source_revision,
            request.source_fingerprint,
            request.request_sequence
        ),
        (31, 0, 1)
    );
    let GlobalAccountRatioResponse::NotReported {
        request_started_us,
        received_at_us,
        ..
    } = response
    else {
        panic!("empty response must stay NotReported")
    };
    assert!(request_started_us > 0 && received_at_us >= request_started_us);
    assert_eq!(custody.binds.lock().unwrap().len(), 1);
    sampler.shutdown().unwrap();
    sampler.shutdown().unwrap();
    assert_eq!(*custody.retired.lock().unwrap(), 1);
    server.finish();
}

#[test]
fn queued_result_is_retired_with_original_clocks_after_actual_join() {
    let server = Server::new(200, "[]", false);
    let custody = Arc::new(Custody::default());
    let mut sampler = GlobalAccountRatioSampler::start_custodied_target(
        config(),
        &server.endpoint,
        custody.clone(),
    )
    .unwrap();
    server.request();
    wait(|| sampler.status().queue_depth == 1);
    sampler.shutdown().unwrap();
    let refused = custody.refused.lock().unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].1, GlobalAccountOutputRefusal::ShutdownRetired);
    let GlobalAccountRatioResponse::NotReported {
        request_started_us,
        received_at_us,
        ..
    } = refused[0].0
    else {
        panic!("receipt lost")
    };
    assert!(request_started_us > 0 && received_at_us >= request_started_us);
    assert_eq!(global_response_request(&refused[0].0).source_revision, 31);
    assert_eq!(sampler.status().queue_depth, 0);
    drop(refused);
    server.finish();
}

#[test]
fn actual_parse_and_rate_limit_failures_complete_the_bound_request() {
    for (status, body, expected) in [
        (200, "invalid", GlobalAccountRequestFailure::Parse),
        (
            429,
            "secret must not escape",
            GlobalAccountRequestFailure::RateLimited,
        ),
    ] {
        let server = Server::new(status, body, false);
        let custody = Arc::new(Custody::default());
        let mut sampler = GlobalAccountRatioSampler::start_custodied_target(
            config(),
            &server.endpoint,
            custody.clone(),
        )
        .unwrap();
        server.request();
        wait(|| !custody.failures.lock().unwrap().is_empty());
        let failures = custody.failures.lock().unwrap();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].1, expected);
        assert_eq!(
            (
                failures[0].0.source_revision,
                failures[0].0.source_fingerprint,
                failures[0].0.request_sequence
            ),
            (31, 0, 1)
        );
        drop(failures);
        sampler.shutdown().unwrap();
        server.finish();
    }
}

#[test]
fn actual_inflight_cancellation_notifies_before_terminal_retirement() {
    let server = Server::new(200, "[]", true);
    let custody = Arc::new(Custody::default());
    let mut sampler = GlobalAccountRatioSampler::start_custodied_target(
        config(),
        &server.endpoint,
        custody.clone(),
    )
    .unwrap();
    server.request();
    sampler.shutdown().unwrap();
    wait(|| server.closed());
    let failures = custody.failures.lock().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].1, GlobalAccountRequestFailure::Cancelled);
    assert_eq!(failures[0].0.source_revision, 31);
    assert_eq!(*custody.retired.lock().unwrap(), 1);
    drop(failures);
    server.finish();
}

#[test]
fn custodied_shutdown_preserves_first_join_failure_across_repeated_calls() {
    let custody = Arc::new(Custody {
        panic_on_bind: true,
        ..Custody::default()
    });
    let mut sampler = GlobalAccountRatioSampler::start_custodied_target(
        config(),
        "http://127.0.0.1:1",
        custody.clone(),
    )
    .unwrap();
    wait(|| !custody.binds.lock().unwrap().is_empty());
    let first = sampler.shutdown();
    assert_eq!(
        first,
        Err("sampled worker panicked during shutdown".to_owned())
    );
    assert_eq!(sampler.shutdown(), first);
    assert_eq!(*custody.retired.lock().unwrap(), 1);
}

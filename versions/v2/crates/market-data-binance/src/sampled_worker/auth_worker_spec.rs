//! Real shared-worker notifications and peer isolation; not a production F2 source.
use super::{
    fixture::{self, Server},
    *,
};
use crate::sampled_worker::{
    SampledWorkerHandle, SampledWorkerPolicy, SampledWorkerState, SampledWorkerStatusSeed,
    start_sampled_worker,
};
use std::{
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Default)]
struct Signals {
    attempts: AtomicUsize,
    missing: AtomicBool,
    general: AtomicUsize,
    rejected: AtomicUsize,
    generation: AtomicU64,
    ordinal: AtomicU64,
    kind: Mutex<Option<SampledFailureKind>>,
}
struct Endpoint {
    request: SampledHttpRequest,
    key: Arc<RwLock<Option<Credential>>>,
    required: bool,
    clear_after_binding: bool,
    attempt_credential: Option<Credential>,
    signals: Arc<Signals>,
}
impl SampledEndpoint for Endpoint {
    type Request = u64;
    type Output = SampledHttpResponse;
    fn request(&mut self, ordinal: u64) -> Result<(u64, SampledHttpRequest), String> {
        let selected = self.key.read().unwrap().clone();
        if self.required && selected.is_none() {
            self.signals.missing.store(true, Ordering::Release);
            return Err("fixture credential unavailable before admission".into());
        }
        self.attempt_credential = selected;
        if self.clear_after_binding {
            *self.key.write().unwrap() = None;
        }
        self.signals.attempts.fetch_add(1, Ordering::AcqRel);
        let mut request = self.request.clone();
        request.request_sequence = ordinal;
        Ok((ordinal, request))
    }
    fn authorization(&self) -> Option<Credential> {
        self.attempt_credential.clone()
    }
    fn credential_rejected(&mut self, ordinal: &u64, generation: u64) {
        self.signals.rejected.fetch_add(1, Ordering::AcqRel);
        self.signals.generation.store(generation, Ordering::Release);
        self.signals.ordinal.store(*ordinal, Ordering::Release);
    }
    fn request_failed(&mut self, _: &u64, kind: SampledFailureKind) {
        self.signals.general.fetch_add(1, Ordering::AcqRel);
        *self.signals.kind.lock().unwrap() = Some(kind);
    }
    fn parse(
        &mut self,
        _: u64,
        response: SampledHttpResponse,
    ) -> Result<SampledHttpResponse, String> {
        Ok(response)
    }
}
type Handle = SampledWorkerHandle<SampledHttpResponse>;
fn start(
    server: &Server,
    key: Arc<RwLock<Option<Credential>>>,
    required: bool,
) -> (Handle, Arc<Signals>) {
    start_inner(server, key, required, false)
}
fn start_inner(
    server: &Server,
    key: Arc<RwLock<Option<Credential>>>,
    required: bool,
    clear_after_binding: bool,
) -> (Handle, Arc<Signals>) {
    let signals = Arc::new(Signals::default());
    let endpoint = Endpoint {
        request: server.input(),
        key,
        required,
        clear_after_binding,
        attempt_credential: None,
        signals: signals.clone(),
    };
    let handle = start_sampled_worker(
        endpoint,
        SampledWorkerPolicy::new(
            "credential-fixture",
            Duration::from_secs(300),
            Duration::from_secs(60),
        )
        .unwrap(),
        SampledWorkerStatusSeed::new(7, 19, 3),
    )
    .unwrap();
    (handle, signals)
}
fn until(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !condition() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}
fn no_key(header: &str) -> bool {
    !header
        .lines()
        .filter_map(|l| l.split_once(':'))
        .any(|(k, _)| k.eq_ignore_ascii_case("x-mbx-apikey"))
}
#[test]
#[ignore = "two real workers/listeners; original-generation single rejection and healthy public peer"]
fn rejection_notifies_once_for_original_key_while_a_public_worker_progresses() {
    for status in [401, 403] {
        let auth_server = Server::new(status, fixture::CANARY, "", true);
        let public_server = Server::new(200, "[]", "", false);
        let keys = Arc::new(RwLock::new(Some(auth_server.credential(11))));
        let (mut auth, signals) = start(&auth_server, keys.clone(), true);
        let (mut public, _) = start(&public_server, Arc::new(RwLock::new(None)), false);
        let seen = until(|| auth_server.seen());
        *keys.write().unwrap() = Some(auth_server.credential(12));
        auth_server.release();
        let mut delivered = false;
        let ready = until(|| {
            if let Ok(Some(v)) = public.try_recv() {
                delivered = v.body == b"[]";
            }
            signals.rejected.load(Ordering::Acquire) == 1
                && delivered
                && auth.status().backoff_us == 60_000_000
        });
        let before = auth.status();
        let (a, p) = (auth.shutdown(), public.shutdown());
        let (header, peer_header) = (
            auth_server.finish().unwrap(),
            public_server.finish().unwrap(),
        );
        assert!(a.is_ok() && p.is_ok(), "both actual workers must join");
        assert!(
            seen && ready,
            "actual rejection and public output must arrive before deadline"
        );
        assert!(fixture::header_has_key(&header) && no_key(&peer_header));
        assert_eq!(signals.rejected.load(Ordering::Acquire), 1);
        assert_eq!(
            signals.general.load(Ordering::Acquire),
            0,
            "rejection must not also deliver request_failed"
        );
        assert_eq!(signals.generation.load(Ordering::Acquire), 11);
        assert_eq!(signals.ordinal.load(Ordering::Acquire), 1);
        assert_eq!((before.requests, before.backoff_us), (1, 60_000_000));
        assert!(!format!("{before:?}").contains(fixture::CANARY));
    }
}
#[test]
#[ignore = "real in-flight worker cancellation with observed socket closure and actual joins"]
fn active_cancellation_delivers_one_general_failure_and_closes_the_connection() {
    let server = Server::new(200, "[]", "", true);
    let key = Arc::new(RwLock::new(Some(server.credential(11))));
    let (mut worker, signals) = start(&server, key, true);
    let seen = until(|| server.seen());
    let stopped = worker.shutdown();
    let closed = until(|| server.closed());
    let header = server.finish().unwrap();
    assert!(
        seen && closed && stopped.is_ok(),
        "in-flight cancellation requires actual socket closure/join"
    );
    assert!(fixture::header_has_key(&header));
    assert_eq!(signals.general.load(Ordering::Acquire), 1);
    assert_eq!(
        *signals.kind.lock().unwrap(),
        Some(SampledFailureKind::Cancelled)
    );
    assert_eq!(signals.rejected.load(Ordering::Acquire), 0);
}
#[test]
#[ignore = "missing-key fixture guard before admission; public peer remains independent"]
fn missing_required_key_consumes_no_attempt_or_connection_while_public_data_flows() {
    let missing_server = Server::new(200, "[]", "", false);
    let public_server = Server::new(200, "[]", "", false);
    let (mut missing, signals) = start(&missing_server, Arc::new(RwLock::new(None)), true);
    let (mut public, _) = start(&public_server, Arc::new(RwLock::new(None)), false);
    let mut delivered = false;
    let ready = until(|| {
        if let Ok(Some(v)) = public.try_recv() {
            delivered = v.body == b"[]";
        }
        missing.status().state == SampledWorkerState::Stopped && delivered
    });
    let requests = missing.status().requests;
    let (m, p) = (missing.shutdown(), public.shutdown());
    let (header, connections) = missing_server.finish_with_count();
    let peer = public_server.finish().unwrap();
    assert!(
        m.is_ok() && p.is_ok() && ready,
        "fixture guard/public completion or join failed"
    );
    assert!(header.is_none() && connections == 0 && requests == 0);
    assert_eq!(signals.attempts.load(Ordering::Acquire), 0);
    assert!(signals.missing.load(Ordering::Acquire));
    assert_eq!(
        (
            signals.general.load(Ordering::Acquire),
            signals.rejected.load(Ordering::Acquire)
        ),
        (0, 0)
    );
    assert!(no_key(&peer));
}

#[test]
#[ignore = "controlled revocation between fixture admission and authorization cannot select public fallback"]
fn required_key_snapshot_survives_revocation_after_admission() {
    let server = Server::new(200, "[]", "", false);
    let keys = Arc::new(RwLock::new(Some(server.credential(11))));
    let (mut worker, signals) = start_inner(&server, keys.clone(), true, true);
    let mut delivered = false;
    let ready = until(|| {
        if let Ok(Some(v)) = worker.try_recv() {
            delivered = v.body == b"[]";
        }
        delivered
    });
    let stopped = worker.shutdown();
    let header = server.finish().unwrap();
    assert!(ready && stopped.is_ok());
    assert!(
        keys.read().unwrap().is_none(),
        "controlled provider revocation must occur"
    );
    assert!(
        fixture::header_has_key(&header),
        "admitted required key must never become public None fallback"
    );
    assert_eq!(signals.attempts.load(Ordering::Acquire), 1);
    assert_eq!(
        (
            signals.general.load(Ordering::Acquire),
            signals.rejected.load(Ordering::Acquire)
        ),
        (0, 0)
    );
}

#[path = "../../market-analysis/tests/estimator_common/mod.rs"]
mod common;
use common::*;
use std::{
    io::{self, Cursor, Read},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, mpsc},
    time::{Duration, Instant},
};
use v2_analysis_contracts::*;
use v2_model_artifacts::*;
use v2_runtime_core::*;
struct Blocked {
    bytes: Cursor<Vec<u8>>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    entered: Option<mpsc::SyncSender<()>>,
}
impl Read for Blocked {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if let Some(tx) = self.entered.take() {
            tx.try_send(()).unwrap();
            let (m, cv) = &*self.gate;
            let mut open = m.lock().unwrap();
            while !*open {
                open = cv.wait(open).unwrap();
            }
        }
        self.bytes.read(b)
    }
}
impl ArtifactByteReader for Blocked {
    fn requested_owned_bytes(&self) -> Option<usize> {
        Some(self.bytes.get_ref().capacity() + 1024)
    }
}
struct Release(Arc<(Mutex<bool>, Condvar)>);
impl Drop for Release {
    fn drop(&mut self) {
        let (m, cv) = &*self.0;
        *m.lock().unwrap() = true;
        cv.notify_all();
    }
}
fn idle() {
    let deadline = Instant::now() + Duration::from_secs(1);
    while artifact_loader_busy() {
        assert!(
            Instant::now() < deadline,
            "loader must retire after fixture release"
        );
        std::thread::yield_now();
    }
}
fn complete(
    h: &mut ArtifactLoadHandle,
    r: &ArtifactLoadRequest,
) -> Result<Arc<v2_market_analysis::PreparedBaseline>, ArtifactError> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        assert!(Instant::now() < deadline);
        match h.poll(&r.settings, SessionState::Closed, NOW, Instant::now()) {
            ArtifactLoadPoll::Pending => std::thread::yield_now(),
            ArtifactLoadPoll::Complete(v) => return v,
        }
    }
}
#[test]
fn one_loader_is_nonwaiting_bounded_cancellable_and_does_not_stall_canonical_work() {
    let (a, r, _) = fixture(BaselineModel::B1);
    let bytes = encode_artifact(&a).unwrap();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let release = Release(gate.clone());
    let (tx, rx) = mpsc::sync_channel(1);
    let source = Blocked {
        bytes: Cursor::new(bytes.clone()),
        gate,
        entered: Some(tx),
    };
    let started = Instant::now();
    let idle_before = artifact_loader_reserved_bytes();
    assert!(idle_before <= ARTIFACT_LOAD_RESERVE);
    let mut h = start_artifact_reader(source, r.clone()).unwrap();
    rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(artifact_loader_reserved_bytes() >= ARTIFACT_LOAD_RESERVE);
    let mut canonical = SessionRuntime::new(SettingsPort::new(), 32);
    for n in 1..=500 {
        canonical.accept_market_event(n, n, n).unwrap();
        canonical.supervise_open_positions_at(n);
        assert!(matches!(
            h.poll(&r.settings, SessionState::Closed, NOW, Instant::now()),
            ArtifactLoadPoll::Pending
        ));
    }
    assert_eq!(canonical.canonical_revision(), 500);
    assert_eq!(canonical.supervision().ticks, 500);
    assert!(matches!(
        start_artifact_reader(Cursor::new(bytes.clone()), r.clone()),
        Err(ArtifactError::Busy)
    ));
    assert!(matches!(
        h.poll(
            &r.settings,
            SessionState::Closed,
            NOW,
            started + Duration::from_secs(1)
        ),
        ArtifactLoadPoll::Complete(Err(ArtifactError::TimedOut))
    ));
    assert!(matches!(
        start_artifact_reader(Cursor::new(bytes.clone()), r.clone()),
        Err(ArtifactError::Busy)
    ));
    drop(release);
    idle();
    assert!(matches!(
        h.poll(&r.settings, SessionState::Closed, NOW, Instant::now()),
        ArtifactLoadPoll::Complete(Err(ArtifactError::Consumed))
    ));
    let mut h = start_artifact_reader(Cursor::new(bytes.clone()), r.clone()).unwrap();
    let wait = Instant::now() + Duration::from_secs(1);
    while !h.is_ready() {
        assert!(Instant::now() < wait);
        std::thread::yield_now();
    }
    assert!(
        matches!(
            start_artifact_reader(Cursor::new(bytes.clone()), r.clone()),
            Err(ArtifactError::Busy)
        ),
        "completed unconsumed result still owns the single slot"
    );
    let loaded = complete(&mut h, &r).unwrap();
    assert!(Arc::ptr_eq(loaded.settings(), &r.settings));
    idle();
    let mut h = start_artifact_reader(Cursor::new(bytes.clone()), r.clone()).unwrap();
    h.cancel();
    assert!(matches!(
        h.poll(&r.settings, SessionState::Closed, NOW, Instant::now()),
        ArtifactLoadPoll::Complete(Err(ArtifactError::Cancelled))
    ));
    idle();
    let mut h = start_artifact_reader(Cursor::new(bytes.clone()), r.clone()).unwrap();
    assert!(matches!(
        h.poll(
            &Arc::new((*r.settings).clone()),
            SessionState::Closed,
            NOW,
            Instant::now()
        ),
        ArtifactLoadPoll::Complete(Err(ArtifactError::Contract(InputReason::ForeignSettings)))
    ));
    idle();
    let mut open = r.clone();
    open.session_state = SessionState::Open;
    assert!(matches!(
        start_artifact_reader(Cursor::new(bytes.clone()), open),
        Err(ArtifactError::SessionOpen)
    ));
    let mut h =
        start_artifact_reader(Cursor::new(vec![b' '; MAX_ARTIFACT_BYTES + 1]), r.clone()).unwrap();
    assert!(matches!(
        complete(&mut h, &r),
        Err(ArtifactError::Contract(InputReason::Capacity))
    ));
    idle();
    let mut h = start_artifact_reader(Cursor::new(bytes.clone()), r.clone()).unwrap();
    assert!(matches!(
        h.poll(&r.settings, SessionState::Open, NOW, Instant::now()),
        ArtifactLoadPoll::Complete(Err(ArtifactError::SessionOpen))
    ));
    idle();
    struct Panics;
    impl Read for Panics {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("injected reader failure")
        }
    }
    impl ArtifactByteReader for Panics {
        fn requested_owned_bytes(&self) -> Option<usize> {
            Some(64)
        }
    }
    let mut h = start_artifact_reader(Panics, r.clone()).unwrap();
    assert!(matches!(
        complete(&mut h, &r),
        Err(ArtifactError::WorkerFailed)
    ));
    idle();
    assert!(artifact_loader_reserved_bytes() <= ARTIFACT_LOAD_RESERVE);
    let path: PathBuf = std::env::temp_dir().join(format!(
        "unicorm-estimator-model-{}.json",
        std::process::id()
    ));
    std::fs::write(&path, &bytes).unwrap();
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let cleanup = Cleanup(path.clone());
    let mut h = start_file_artifact(&path, r.clone()).unwrap();
    assert!(complete(&mut h, &r).is_ok());
    idle();
    drop(cleanup);
    let mut h = start_file_artifact(&path, r.clone()).unwrap();
    assert!(matches!(
        complete(&mut h, &r),
        Err(ArtifactError::Contract(InputReason::MissingArtifact))
    ));
    idle();
    eprintln!(
        "LOAD_ISOLATION canonical=500 supervision=500 wall_us={}",
        started.elapsed().as_micros()
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

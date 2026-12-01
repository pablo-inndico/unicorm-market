//! Observe actual parent/child joins separately from payload release.
use crate::observation_pipeline::{
    ObservationPipeline,
    completion::{JoinDisposition, JoinReceipt, OwnerCompletion},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
pub(super) struct Receipt {
    pub epoch: u64,
    pub completion: Arc<OwnerCompletion>,
    parent: Arc<JoinReceipt>,
    child: Arc<JoinReceipt>,
}
impl Receipt {
    pub fn retain(p: &ObservationPipeline) -> Self {
        let lock = p.active.read().unwrap();
        let active = lock.as_ref().unwrap().active.as_ref().unwrap();
        Self {
            epoch: active.epoch,
            completion: active.completion.clone(),
            parent: active.actor.receipt().clone(),
            child: active.child.receipt().clone(),
        }
    }
    pub fn complete(&self) -> bool {
        self.completion.finished() && self.parent.read().is_some() && self.child.read().is_some()
    }
    pub fn verify(&self) {
        assert!(self.complete());
        for result in [
            self.parent.read().unwrap(),
            self.child.read().unwrap(),
            self.completion.read().unwrap(),
        ] {
            assert!(
                result.result().is_ok(),
                "ordinary lifecycle cleanup failed: {result:?}"
            );
            if let JoinDisposition::Joined(exit) = result {
                assert!(exit.cleanup_complete());
            }
        }
        assert!(matches!(
            self.parent.read(),
            Some(JoinDisposition::Joined(_))
        ));
        assert!(
            matches!(self.child.read(), Some(JoinDisposition::NotSpawned(Ok(())))),
            "memory-only owner must not create a recorder child"
        );
    }
}
#[track_caller]
pub(super) fn until(label: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(4);
    while !ready() {
        assert!(
            Instant::now() < end,
            "lifecycle composition deadline: {label}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

static NEXT_ROOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub(super) fn root(label: &str) -> std::path::PathBuf {
    let serial = NEXT_ROOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "v2-lifecycle-{label}-{}-{serial}",
        std::process::id()
    ));
    std::fs::create_dir(&root).expect("fixture root must be exclusively created");
    root
}

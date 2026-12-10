//! Test-only resource capability; unknown closure is quarantined for the parent.
use crate::observation_pipeline::{
    ObservationPipeline,
    completion::{JoinDisposition, JoinReceipt},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
pub(super) struct Owned {
    pub root: PathBuf,
    removable: bool,
}
impl Owned {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = PathBuf::from(
            std::env::var_os("V2_F3_PROOF_ROOT")
                .expect("native fixture requires its admitted parent root"),
        );
        assert!(
            parent.is_dir(),
            "parent must create the resource capability"
        );
        let root = parent.join(format!(
            "child-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        Self {
            root,
            removable: false,
        }
    }
    pub fn confirm_closed(&mut self) {
        self.removable = true;
    }
    pub fn remove(&mut self) {
        assert!(
            self.removable,
            "cannot remove resources with unknown closure"
        );
        std::fs::remove_dir_all(&self.root).unwrap();
        assert!(!self.root.try_exists().unwrap());
        self.removable = false;
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        if self.removable {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
#[track_caller]
pub(super) fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < deadline, "owned F3 fixture deadline");
        std::thread::yield_now();
    }
}
pub(super) fn footprint(root: &Path) -> (u64, usize) {
    let mut result = (0, 0);
    for entry in std::fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.metadata().unwrap();
        if meta.is_dir() {
            let child = footprint(&entry.path());
            result.0 += child.0;
            result.1 += child.1;
        } else {
            result.0 += meta.len();
            result.1 += 1;
        }
    }
    result
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Coverage {
    Observed,
    Absent,
    Busy,
    Failed,
}
pub(super) fn remember(p: &ObservationPipeline, receipts: &mut Vec<Arc<JoinReceipt>>) -> Coverage {
    let current = match p.active.try_read() {
        Ok(v) => v,
        Err(std::sync::TryLockError::WouldBlock) => return Coverage::Busy,
        Err(_) => return Coverage::Failed,
    };
    let Some(plan) = current.as_ref() else {
        return Coverage::Absent;
    };
    let Some(active) = plan.active.as_ref() else {
        return if plan
            .pending_reason
            .as_ref()
            .is_none_or(|r| r.as_str() == "prior payload recovery or source destruction pending")
        {
            Coverage::Absent
        } else {
            Coverage::Failed
        };
    };
    for receipt in [active.actor.receipt(), active.child.receipt()] {
        if !receipts.iter().any(|r| Arc::ptr_eq(r, receipt)) {
            receipts.push(receipt.clone());
        }
    }
    Coverage::Observed
}
pub(super) fn verify_closed(receipts: &[Arc<JoinReceipt>]) {
    assert!(!receipts.is_empty(), "absence is not a completion receipt");
    for receipt in receipts {
        until(|| receipt.read().is_some());
        let outcome = receipt.read().unwrap();
        if let JoinDisposition::Joined(exit) = outcome {
            assert!(exit.cleanup_complete());
        }
        assert!(outcome.result().is_ok(), "failed completion outcome");
    }
}
pub(super) fn step<T>(
    errors: &mut Vec<&'static str>,
    label: &'static str,
    action: impl FnOnce() -> T,
) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(action)) {
        Ok(value) => Some(value),
        Err(_) => {
            errors.push(label);
            None
        }
    }
}

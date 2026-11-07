#[cfg(test)]
#[path = "diagnostics_spec.rs"]
mod spec;
use std::sync::atomic::Ordering;

use super::RecorderStatus;

const UNAVAILABLE: &str = "observation recorder error diagnostic unavailable";
const EXHAUSTED: &str = "observation recorder error revision exhausted";

impl RecorderStatus {
    pub(in crate::observation) fn error(&self, reason: String) {
        if let Some(revision) = self.reserve_error_revision() {
            self.publish_error_revision(revision, reason);
        }
    }

    // Authority precedes the single text try_lock. CAS is lock-free, not wait-free.
    fn reserve_error_revision(&self) -> Option<u64> {
        match self
            .fault_revision
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_add(1))
        {
            Ok(previous) => Some(previous + 1),
            Err(_) => {
                self.revision_exhausted.store(true, Ordering::Release);
                None
            }
        }
    }

    fn publish_error_revision(&self, revision: u64, reason: String) {
        if let Ok(mut text) = self.last_error.try_lock()
            && revision > self.text_revision.load(Ordering::Relaxed)
        {
            *text = Some(reason);
            self.text_revision.store(revision, Ordering::Release);
        }
    }

    pub(in crate::observation) fn error_snapshot(&self) -> Option<String> {
        let candidate = match self.last_error.try_lock() {
            Ok(text) => (text.clone(), self.text_revision.load(Ordering::Relaxed)),
            Err(_) => return Some("observation recorder status contended".to_owned()),
        };
        self.check_error_snapshot(candidate)
    }

    fn check_error_snapshot(&self, (text, text_revision): (Option<String>, u64)) -> Option<String> {
        let exhausted = self.revision_exhausted.load(Ordering::Acquire);
        // This final authority read is the snapshot boundary, not a future-fault promise.
        let current = self.fault_revision.load(Ordering::Acquire);
        if exhausted || current == u64::MAX {
            Some(EXHAUSTED.to_owned())
        } else if current != text_revision {
            Some(UNAVAILABLE.to_owned())
        } else {
            text
        }
    }

    pub(in crate::observation) fn clear_error(&self) -> bool {
        self.clear_error_through(self.fault_revision.load(Ordering::Acquire))
    }

    fn clear_error_through(&self, baseline: u64) -> bool {
        if baseline == u64::MAX || self.revision_exhausted.load(Ordering::Acquire) {
            return false;
        }
        let Ok(mut text) = self.last_error.try_lock() else {
            return false;
        };
        self.acknowledge_error(&mut text, baseline)
    }

    fn acknowledge_error(&self, text: &mut Option<String>, baseline: u64) -> bool {
        if self.text_revision.load(Ordering::Relaxed) > baseline {
            return false;
        }
        *text = None;
        self.text_revision.store(baseline, Ordering::Release);
        !self.revision_exhausted.load(Ordering::Acquire)
            && self.fault_revision.load(Ordering::Acquire) == baseline
    }
}

//! Test-only bounded receipt coverage; interrupted attempts never certify closure.
use crate::observation_pipeline::{
    ObservationPipeline,
    completion::{JoinDisposition, JoinReceipt},
};
use std::sync::Arc;
pub(super) struct Coverage {
    receipts: Vec<Arc<JoinReceipt>>,
    pending: bool,
    complete: bool,
}

#[test]
fn unwinding_an_attempt_keeps_receipt_coverage_unknown() {
    let mut coverage = Coverage::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        coverage.begin();
        panic!("controlled interruption before receipt capture");
    }));
    let error = result.expect_err("the controlled attempt must unwind");
    assert_eq!(
        error.downcast_ref::<&str>(),
        Some(&"controlled interruption before receipt capture")
    );
    assert!(!coverage.known(), "unwind must not certify older receipts");
}
impl Coverage {
    pub(super) fn new() -> Self {
        Self {
            receipts: Vec::with_capacity(8),
            pending: false,
            complete: true,
        }
    }
    pub(super) fn begin(&mut self) {
        self.pending = true;
    }
    pub(super) fn known(&self) -> bool {
        !self.pending && self.complete
    }
    pub(super) fn finish_attempt(&mut self, p: &ObservationPipeline) {
        let captured = self.capture_final(p);
        self.complete &= captured;
        self.pending = false;
    }
    pub(super) fn capture_final(&mut self, p: &ObservationPipeline) -> bool {
        let Ok(active) = p.active.try_read() else {
            return false;
        };
        let Some(actual) = active.as_ref().and_then(|a| a.active.as_ref()) else {
            return false;
        };
        for receipt in [actual.actor.receipt(), actual.child.receipt()] {
            if !self.receipts.iter().any(|old| Arc::ptr_eq(old, receipt)) {
                if self.receipts.len() == 8 {
                    return false;
                }
                self.receipts.push(receipt.clone());
            }
        }
        true
    }
    pub(super) fn verify_closed(&self) {
        assert!(!self.receipts.is_empty(), "absence is not native cleanup");
        for receipt in &self.receipts {
            super::until(|| receipt.read().is_some());
            let disposition = receipt.read().unwrap();
            if let JoinDisposition::Joined(exit) = disposition {
                assert!(exit.cleanup_complete());
            }
            assert!(disposition.result().is_ok());
        }
    }
}

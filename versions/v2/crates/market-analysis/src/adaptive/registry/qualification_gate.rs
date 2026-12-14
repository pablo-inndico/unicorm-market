//! One preparation credit, with no waiting and release on every return/unwind.
use std::sync::atomic::{AtomicBool, Ordering};
pub(crate) struct PreparationGate<'a>(&'a AtomicBool);
impl<'a> PreparationGate<'a> {
    pub(crate) fn enter(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;
        Some(Self(flag))
    }
}
impl Drop for PreparationGate<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_qualification_preparation_has_one_nonwaiting_allocation_credit() {
        let flag = AtomicBool::new(false);
        let first = PreparationGate::enter(&flag).unwrap();
        assert!(PreparationGate::enter(&flag).is_none());
        drop(first);
        assert!(PreparationGate::enter(&flag).is_some());
    }
    #[test]
    fn live_qualification_preparation_credit_is_released_on_panic() {
        let flag = AtomicBool::new(false);
        let _ = std::panic::catch_unwind(|| {
            let _gate = PreparationGate::enter(&flag).unwrap();
            panic!("injected preparation fault")
        });
        assert!(PreparationGate::enter(&flag).is_some());
    }
}

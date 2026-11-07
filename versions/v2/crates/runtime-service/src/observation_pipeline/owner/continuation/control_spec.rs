//! Real manually owned parent state; not actual export-actor admission proof.
use super::*;
use crate::observation_pipeline::{
    owner::shutdown_spec::{fixture, shutdown},
    rpi_trade::{RpiTradeState, continuation::control_spec::item},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

pub(in crate::observation_pipeline) struct Fixture {
    owner: OwnerState,
    root: PathBuf,
}
impl Fixture {
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.owner.settings
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn running(&self) -> Arc<AtomicBool> {
        self.owner.running.clone()
    }
    pub fn capture_id(&self) -> v2_market_dataset::BaseCaptureRunId {
        self.owner
            .recorder
            .recorder
            .as_ref()
            .unwrap()
            .base_capture_run_id()
            .clone()
    }
    pub fn capture(&self) -> ParentCapture {
        ParentCapture::try_from(&self.owner).unwrap()
    }
    pub fn apply(&mut self, generation: u64, sequence: u64) {
        // Manual component unit; this is not the production ordinary-owner loop.
        let ticket = begin(&mut self.owner.processing);
        let result = self
            .owner
            .rpi_trade
            .apply(&item(&self.owner.settings, generation, sequence));
        finish(&mut self.owner.processing, ticket);
        assert_eq!(
            result,
            Some(v2_market_observation::RpiReducerOutcome::Applied)
        );
    }
    pub fn replace_rpi(&mut self) {
        self.owner.rpi_trade = RpiTradeState::new(&self.owner.settings);
    }
}
pub(in crate::observation_pipeline) fn with_owner(label: &str, proof: impl FnOnce(&mut Fixture)) {
    let (owner, audit, root) = fixture(label, false);
    let mut fixture = Fixture { owner, root };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| proof(&mut fixture)));
    // Reuse actual ordinary-child shutdown before rethrowing any assertion.
    shutdown(&mut fixture.owner);
    drop(audit);
    // Retain this exact owned artifact root; no recursive unknown cleanup.
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

#[test]
fn original_parent_control_remains_effective_after_terminal_none() {
    for count in [0, 1, 2048] {
        for action in 0..3 {
            with_owner("parent-after-none-control", |fixture| {
                for sequence in 1..=count {
                    fixture.apply(0, sequence);
                }
                let mut capture = fixture.capture();
                let mut seen = 0;
                for row in capture.by_ref() {
                    row.unwrap();
                    seen += 1;
                }
                assert_eq!(seen, count);
                assert_eq!(capture.next(), None);
                let expected = match action {
                    0 => {
                        capture.cancel();
                        RpiContinuationError::Cancelled
                    }
                    1 => {
                        fixture.apply(1, count + 1);
                        RpiContinuationError::Reset
                    }
                    _ => {
                        fixture.replace_rpi();
                        RpiContinuationError::OwnerGone
                    }
                };
                assert_eq!(
                    capture.validate(),
                    Err(expected),
                    "count={count} action={action}"
                );
                assert_eq!(capture.next(), None);
            });
        }
    }
}

#[test]
fn copied_parent_prefix_survives_live_slot_reuse_but_unread_suffix_rejects() {
    with_owner("parent-suffix-overwrite", |fixture| {
        for sequence in 1..=2049 {
            fixture.apply(0, sequence);
        }
        let mut capture = fixture.capture();
        let capacity = capture.as_ref().rpi.domain.unwrap().capacity as u64;
        for sequence in 2050..=capacity + 2049 {
            fixture.apply(0, sequence);
        }
        for _ in 0..2048 {
            let row = capture.next().unwrap().unwrap();
            assert_eq!(row.total_quantity.to_bits(), 4.0f64.to_bits());
        }
        assert_eq!(capture.next(), Some(Err(RpiContinuationError::Overwritten)));
        assert_eq!(capture.next(), None);
    });
}

#[test]
fn parent_none_does_not_refresh_original_idle_deadline() {
    with_owner("parent-idle-expiry", |fixture| {
        let mut capture = fixture.capture();
        let original_fence = capture.as_ref().fence;
        std::thread::sleep(std::time::Duration::from_millis(1000));
        assert_eq!(capture.next(), None);
        std::thread::sleep(std::time::Duration::from_millis(1050));
        assert_eq!(capture.validate(), Err(RpiContinuationError::Expired));
        assert_eq!(capture.as_ref().fence, original_fence);
        assert_eq!(capture.next(), None);
    });
}

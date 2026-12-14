//! Capture-command epochs and per-plan admission. No I/O or reduced Settings.
use super::super::ingress::{
    ObservationIngress,
    gate::{PublicationGate, PublicationLease},
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use v2_runtime_core::SharedSettingsSnapshot;
const FAILED: u64 = 1 << 63;
#[derive(Default)]
pub(super) struct CaptureAuthority {
    state: AtomicU64,
}
impl CaptureAuthority {
    /// Called at the successful command boundary while RuntimeState is locked.
    pub(super) fn observe(&self, enabled: bool) -> u64 {
        let mut current = self.token();
        loop {
            if current & FAILED != 0 || (current & 1 != 0) == enabled {
                return current;
            }
            let next = (current & !1)
                .checked_add(2)
                .filter(|n| *n < FAILED)
                .map_or(current | FAILED, |n| n | u64::from(enabled));
            match self
                .state
                .compare_exchange(current, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return next,
                Err(observed) => current = observed,
            }
        }
    }
    pub(super) fn failed(&self) -> bool {
        self.token() & FAILED != 0
    }
    pub(super) fn token(&self) -> u64 {
        self.state.load(Ordering::Acquire)
    }
    /// The RMW orders this admission against a simultaneous capture command.
    pub(super) fn matches(&self, token: u64) -> bool {
        token & FAILED == 0
            && self
                .state
                .compare_exchange(token, token, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
    }
    pub(super) fn allows_io(&self, token: u64) -> bool {
        token & FAILED == 0 && token & 1 == 1 && self.matches(token)
    }
}
#[derive(Clone)]
pub(super) struct TopPositionPlan {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) capture_epoch: u64,
    pub(super) ingress: Option<ObservationIngress>,
    pub(super) data_gate: PublicationGate,
    pub(super) io_gate: PublicationGate,
}
impl TopPositionPlan {
    pub(super) fn new(
        settings: SharedSettingsSnapshot,
        capture_epoch: u64,
        ingress: Option<ObservationIngress>,
    ) -> Self {
        let data_gate = PublicationGate::default();
        let io_gate = PublicationGate::default();
        let plan = Self {
            settings,
            capture_epoch,
            ingress,
            data_gate,
            io_gate,
        };
        if !plan.eligible() {
            plan.io_gate.close();
        }
        plan
    }
    pub(super) fn eligible(&self) -> bool {
        self.capture_epoch & FAILED == 0
            && self.capture_epoch & 1 == 1
            && self.settings.schema_version() >= 9
            && self
                .settings
                .candidate()
                .observation_policy
                .top_trader_position_ratio_sampler
    }
    pub(super) fn same_target(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.settings, &other.settings)
            && self.capture_epoch == other.capture_epoch
            && match (&self.ingress, &other.ingress) {
                (None, None) => true,
                (Some(a), Some(b)) => a.same_top_position_target(b),
                _ => false,
            }
    }
    pub(super) fn same_io(&self, other: &Self) -> bool {
        self.capture_epoch == other.capture_epoch
            && super::same_io(&self.settings, &other.settings)
            && self.eligible() == other.eligible()
    }
    pub(super) fn enter<'a>(
        &'a self,
        authority: &CaptureAuthority,
    ) -> Option<PublicationLease<'a>> {
        let lease = self.data_gate.try_enter()?;
        authority.matches(self.capture_epoch).then_some(lease)
    }
}

/// Single source lane owns allocation; fallback takes over only after lane exit.
#[derive(Default)]
pub(super) struct AssessmentClock {
    generation: AtomicU64,
    assessment: AtomicU64,
}
impl AssessmentClock {
    pub(super) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub(super) fn advance(&self) -> Option<u64> {
        let next = self.generation().checked_add(1)?;
        self.assessment.store(0, Ordering::Release);
        self.generation.store(next, Ordering::Release);
        Some(next)
    }
    pub(super) fn next(&self) -> Option<u64> {
        self.assessment
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .ok()
            .map(|n| n + 1)
    }
}

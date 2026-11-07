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
pub(super) struct PositioningPlan {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) capture_epoch: u64,
    pub(super) ingress: Option<ObservationIngress>,
    pub(super) data_gate: PublicationGate,
    pub(super) io_gate: PublicationGate,
}
impl PositioningPlan {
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
                .global_account_ratio_sampler
    }
    pub(super) fn same_target(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.settings, &other.settings)
            && self.capture_epoch == other.capture_epoch
            && match (&self.ingress, &other.ingress) {
                (None, None) => true,
                (Some(a), Some(b)) => a.same_positioning_target(b),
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
#[cfg(test)]
#[path = "controller_spec.rs"]
mod spec;

#[cfg(test)]
#[path = "control_failure_spec.rs"]
mod failure_spec;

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
#[cfg(test)]
mod clock_spec {
    use super::*;
    #[test]
    fn fallback_continues_the_last_generation_assessment_order() {
        let clock = AssessmentClock::default();
        assert_eq!(clock.advance(), Some(1));
        for ordinal in 1..=100 {
            assert_eq!(clock.next(), Some(ordinal));
        }
        assert_eq!(clock.generation(), 1);
        assert_eq!(clock.next(), Some(101));
        assert_eq!(clock.advance(), Some(2));
        assert_eq!(clock.next(), Some(1));
    }
    #[test]
    fn exhausted_assessment_and_generation_never_wrap() {
        let clock = AssessmentClock {
            generation: AtomicU64::new(u64::MAX),
            assessment: AtomicU64::new(u64::MAX),
        };
        assert_eq!(clock.next(), None);
        assert_eq!(clock.advance(), None);
        assert_eq!(clock.generation(), u64::MAX);
    }
    #[test]
    fn exhausted_active_source_retires_and_invalidates_only_f1() {
        use super::super::{controller::Controller, controller_fixture};
        use crate::observation_pipeline::ingress::ObservationIngress;
        use v2_market_observation::ObservationFamily as F;
        let (_, settings) = controller_fixture::settings(4);
        let authority = Arc::new(CaptureAuthority::default());
        let clock = Arc::new(AssessmentClock::default());
        let factory = controller_fixture::FakeFactory::default();
        let (ingress, mut rx) = ObservationIngress::bounded(settings.clone());
        let mut controller =
            Controller::with_clock(Arc::new(factory.clone()), authority.clone(), clock.clone());
        controller.update_target(PositioningPlan::new(
            settings,
            authority.observe(true),
            Some(ingress.clone()),
        ));
        controller.tick(1000);
        while rx.try_next().is_some() {}
        clock.assessment.store(u64::MAX, Ordering::Release);
        factory.emit(1100, 2.5).unwrap();
        controller.tick(1101);
        assert_eq!(factory.counters().1, 1);
        assert!(
            controller.summary().complete,
            "held response needs its exact terminal disposition"
        );
        assert_eq!(controller.summary().known, 1);
        let snapshot = ingress.snapshot();
        assert!(
            !snapshot
                .family(F::GlobalAccountRatio)
                .unwrap()
                .authoritative
        );
        assert!(snapshot.family(F::ExecutedTrade).unwrap().authoritative);
    }
    #[test]
    fn capture_epoch_exhaustion_revokes_a_healthy_published_value_only_in_f1() {
        use super::super::{controller::Controller, controller_fixture};
        use crate::observation_pipeline::{
            family_state::initial_families,
            ingress::ObservationIngress,
            positioning_owner::{PositioningOwner, apply_publication},
        };
        use v2_market_observation::{ObservationAvailability as A, ObservationFamily as F};
        let (_, settings) = controller_fixture::settings(4);
        let authority = Arc::new(CaptureAuthority {
            state: AtomicU64::new(FAILED - 1),
        });
        let factory = controller_fixture::FakeFactory::default();
        let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
        let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
        controller.update_target(PositioningPlan::new(
            settings.clone(),
            authority.token(),
            Some(ingress.clone()),
        ));
        controller.tick(1000);
        factory.emit(1100, 2.5).unwrap();
        controller.tick(1101);
        controller.tick(1102);
        let mut owner = PositioningOwner::new(&settings);
        let mut families = initial_families(&settings);
        while let Some(item) = receiver.try_next() {
            owner.apply(&item, 1110, &mut families).unwrap();
        }
        let mut snapshot = owner.snapshot(1110);
        assert_eq!(snapshot.unwrap().availability, A::Authoritative);
        authority.observe(false);
        controller.tick(1111);
        let telemetry = ingress.snapshot();
        apply_publication(
            &mut snapshot,
            &mut families[usize::from(F::GlobalAccountRatio.code() - 1)],
            telemetry.family(F::GlobalAccountRatio).unwrap(),
        );
        assert_eq!(snapshot.unwrap().availability, A::Unavailable);
        assert!(snapshot.unwrap().latest.is_some());
        assert!(telemetry.family(F::ExecutedTrade).unwrap().authoritative);
        assert_eq!(factory.counters().1, 1);
    }
}

//! Existing-cache read port. No guard survives a call into learner/training code.
use super::{CurrentAuthority, LaneCache};
use crate::analysis_provider::NativeReader;
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::*;
use v2_market_analysis::*;
mod native_capture;
pub(crate) use native_capture::capture_native;
pub struct ModelLearningDriver {
    registry: Arc<ModelRegistry>,
    learner: Option<AdaptiveLearner>,
    reference: crate::book_analysis::reference::ReferenceCursor,
    loss: Option<u64>,
}
impl ModelLearningDriver {
    pub fn new(registry: Arc<ModelRegistry>) -> Self {
        Self {
            registry,
            learner: None,
            reference: Default::default(),
            loss: None,
        }
    }
    pub fn poll(
        &mut self,
        cache: &Mutex<LaneCache>,
        a: &CurrentAuthority,
        reader: &NativeReader,
        mut clock: impl FnMut() -> u64,
    ) -> Result<(), InputReason> {
        let clock = std::cell::RefCell::new(&mut clock);
        self.poll_with(
            cache,
            a,
            reader,
            || clock.borrow_mut()(),
            |l, i, c| l.step(i, c, || clock.borrow_mut()()),
        )
    }
    /// Fault proof uses the same capture/recheck path with injected owned work.
    pub fn poll_with(
        &mut self,
        cache: &Mutex<LaneCache>,
        a: &CurrentAuthority,
        reader: &NativeReader,
        mut observed_clock: impl FnMut() -> u64,
        work: impl FnOnce(
            &mut AdaptiveLearner,
            Arc<AnalysisInputView>,
            &AnalysisReadContext,
        ) -> Result<(), InputReason>,
    ) -> Result<(), InputReason> {
        if self
            .learner
            .as_ref()
            .is_none_or(|l| !Arc::ptr_eq(l.settings(), &a.settings))
        {
            self.learner = None;
            self.reference = Default::default();
            self.loss = None;
            self.registry.reset(a.settings.clone())?;
            if a.settings.candidate().adaptive_model.enabled {
                self.learner = Some(AdaptiveLearner::new(
                    a.settings.clone(),
                    self.registry.clone(),
                    a.assessed_at_us,
                )?);
            }
        }
        let Some(learner) = self.learner.as_mut() else {
            let mut status = ModelLifecycle::new(a.settings.clone(), a.assessed_at_us);
            status.state = LearningState::Disabled;
            status.reason = "DISABLED_BY_APPLIED_SETTINGS";
            let _ = self.registry.publish_status(status);
            return Ok(());
        };
        if !a.enabled || !a.settings.candidate().book_analysis.enabled {
            invalidate_now(learner, a, &mut observed_clock, InputReason::MissingInput)?;
            return Ok(());
        }
        let at = observed_clock();
        if at < a.assessed_at_us {
            return Err(InputReason::FutureInput);
        }
        let epoch = reader.loss_epoch();
        let lost = epoch.is_none() || self.loss.is_some_and(|old| Some(old) != epoch);
        if let Some(e) = epoch {
            self.loss = Some(e);
        }
        let fresh = at
            .checked_sub(a.source.received_at_us)
            .is_some_and(|age| age <= a.settings.candidate().stale_after_us);
        if lost || !fresh || a.source.validity != v2_runtime_core::BookValidity::Valid {
            learner.suspend_reference(at)?;
            self.reference.suspend(at);
            if epoch.is_none()
                || !fresh
                || a.source.validity != v2_runtime_core::BookValidity::Valid
            {
                return Ok(());
            }
        }
        let (input, c) = match capture_native(cache, a, reader, &mut observed_clock) {
            Ok(value) => value,
            Err(e) => {
                if matches!(e, InputReason::OutOfOrder | InputReason::Capacity) {
                    if reader.loss_epoch() != epoch {
                        learner.suspend_reference(at)?;
                        self.reference.suspend(at);
                    } else {
                        learner.advance(at)?;
                    }
                } else if e != InputReason::FutureInput {
                    invalidate_now(learner, a, &mut observed_clock, e)?;
                }
                return Err(if e == InputReason::GenerationChanged {
                    InputReason::OutOfOrder
                } else {
                    e
                });
            }
        };
        if reader.loss_epoch() != epoch {
            learner.suspend_reference(c.as_of_us)?;
            self.reference.suspend(c.as_of_us);
            return Err(InputReason::OutOfOrder);
        }
        if !self.reference.is_new(&input, &c)? {
            return learner.advance(c.as_of_us);
        }
        work(learner, input, &c)
    }
}
fn invalidate_now(
    learner: &mut AdaptiveLearner,
    a: &CurrentAuthority,
    clock: &mut impl FnMut() -> u64,
    reason: InputReason,
) -> Result<(), InputReason> {
    let at = clock();
    if at < a.assessed_at_us {
        return Err(InputReason::FutureInput);
    }
    learner.invalidate(at, reason)
}

#[cfg(test)]
#[path = "capture_spec.rs"]
mod capture_spec;

#[cfg(test)]
#[path = "repair_spec.rs"]
mod repair_spec;

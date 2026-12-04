//! Existing-cache read port. No guard survives a call into learner/training code.
use super::{CurrentAuthority, LaneCache};
use crate::analysis_provider::NativeReader;
use std::sync::{Arc, Mutex};
use v2_analysis_contracts::*;
use v2_market_analysis::*;
pub struct ModelLearningDriver {
    registry: Arc<ModelRegistry>,
    learner: Option<AdaptiveLearner>,
    generation: Option<u64>,
    loss: Option<u64>,
}
impl ModelLearningDriver {
    pub fn new(registry: Arc<ModelRegistry>) -> Self {
        Self {
            registry,
            learner: None,
            generation: None,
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
            self.generation = None;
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
        let fence = reader.stable_fence();
        let revoked = self
            .generation
            .is_some_and(|g| g != a.source.source_generation)
            || fence.is_some_and(|f| {
                self.loss.is_some_and(|n| n != f.loss)
                    || a.fence.is_some_and(|old| old.loss != f.loss)
            });
        self.generation = Some(a.source.source_generation);
        if let Some(f) = fence {
            self.loss = Some(f.loss);
        }
        if revoked {
            invalidate_now(
                learner,
                a,
                &mut observed_clock,
                InputReason::GenerationChanged,
            )?;
            return Err(InputReason::GenerationChanged);
        }
        if !a.enabled
            || !a.settings.candidate().book_analysis.enabled
            || a.source.validity != v2_runtime_core::BookValidity::Valid
        {
            invalidate_now(learner, a, &mut observed_clock, InputReason::MissingInput)?;
            return Ok(());
        }
        let captured = {
            let cache = cache.try_lock().map_err(|_| InputReason::Capacity)?;
            cache
                .analytical(a, a.assessed_at_us)
                .map(|root| (root.input.clone(), cache.current_sources.clone()))
        };
        let (input, sources) = match captured {
            Ok(v) => v,
            Err(e) => {
                if !matches!(e, InputReason::OutOfOrder | InputReason::Capacity) {
                    invalidate_now(learner, a, &mut observed_clock, e)?;
                }
                return Err(e);
            }
        };
        if reader.stable_fence() != a.fence {
            if reader
                .stable_fence()
                .zip(a.fence)
                .is_some_and(|(new, old)| new.loss != old.loss)
            {
                invalidate_now(
                    learner,
                    a,
                    &mut observed_clock,
                    InputReason::GenerationChanged,
                )?;
            }
            return Err(InputReason::OutOfOrder);
        }
        let at = observed_clock();
        if at < a.assessed_at_us {
            return Err(InputReason::FutureInput);
        }
        let c = AnalysisReadContext {
            settings: a.settings.clone(),
            as_of_us: at,
            sources,
            available_bytes: ANALYSIS_TOTAL_BYTES,
        };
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

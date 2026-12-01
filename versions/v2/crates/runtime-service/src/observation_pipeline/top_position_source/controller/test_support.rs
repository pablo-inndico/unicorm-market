//! Exact source-driver wrappers used only by the pure F3 tests.
use super::*;
impl Controller {
    #[cfg(test)]
    pub(in crate::observation_pipeline::top_position_source) fn new(
        factory: Arc<dyn TopSamplerFactory>,
        authority: Arc<CaptureAuthority>,
    ) -> Self {
        Self::with_clock(
            factory,
            authority,
            Arc::new(AssessmentClock::default()),
            Default::default(),
        )
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline::top_position_source) fn tick(&mut self, now: u64) {
        self.tick_observed(now, &mut || {});
    }
    #[cfg(test)]
    pub(in crate::observation_pipeline::top_position_source) fn tick_observed(
        &mut self,
        now: u64,
        observe: &mut impl FnMut(),
    ) {
        self.tick_current(now, observe, &mut || now);
    }
}

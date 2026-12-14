use super::*;
impl CompositionLane {
    pub fn attach_models(&mut self, models: Arc<v2_market_analysis::ModelRegistry>) {
        if let Ok(mut c) = self.cache.try_lock() {
            c.models = Some(models.clone());
        }
        self.models = Some(models);
    }
    pub(super) fn model_epoch_current(&self) -> bool {
        self.models.as_ref().map_or(self.model_epoch == 0, |r| {
            r.epoch() == Some(self.model_epoch)
        })
    }
    pub(super) fn tick_selected(
        &mut self,
        capture: Capture,
        now: u64,
        current: impl FnOnce() -> Option<CurrentAuthority>,
    ) {
        let start = Instant::now();
        let epoch = match &self.models {
            Some(r) => match r.epoch() {
                Some(e) => e,
                None => return,
            },
            None => 0,
        };
        let selected = match (&capture, &self.models) {
            (Capture::Input(i), Some(r)) if i.settings.candidate().adaptive_model.enabled => r
                .qualified_lease(&i.settings, now)
                .or_else(|| r.lease(&i.settings, now)),
            _ => None,
        };
        self.model_epoch = selected.as_ref().map_or(epoch, |m| m.epoch);
        let model = selected.map(|m| m.model as Arc<dyn PinnedModel>);
        self.tick_with(
            capture,
            now,
            |i, c| v2_market_analysis::compose_with_model(i, c, model),
            || start.elapsed().as_micros().try_into().unwrap_or(u64::MAX),
            current,
        );
    }
    pub(super) fn model_reserve(
        &self,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> usize {
        self.models.as_ref().map_or(0, |r| r.reserve_for(settings))
    }
}

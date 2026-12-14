use super::*;

impl ObservationPipeline {
    /// Reserved sibling-adapter seam; the first direct source lands in slice B.
    #[allow(dead_code)]
    pub(crate) fn try_publish_direct(
        &self,
        observation: TypedObservation,
        settings: &SharedSettingsSnapshot,
    ) -> IngressOutcome {
        let Ok(active) = self.active.try_read() else {
            return IngressOutcome::Unavailable;
        };
        let Some(plan) = active.as_ref() else {
            return IngressOutcome::Unavailable;
        };
        let Some(active) = plan.active.as_ref().filter(|active| !active.unavailable()) else {
            return IngressOutcome::Unavailable;
        };
        if !Arc::ptr_eq(settings, &plan.settings) {
            refusals::direct(&active.ingress, observation, settings);
            return IngressOutcome::Unavailable;
        }
        let item = mapper::direct_work_item(observation, settings);
        item.map_or(IngressOutcome::Unavailable, |item| {
            active.ingress.try_publish(item)
        })
    }
}

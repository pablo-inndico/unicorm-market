use super::*;

impl ObservationPipeline {
    #[cfg(test)]
    pub(crate) fn active_ingress_for_test(
        &self,
    ) -> crate::observation_pipeline::ingress::ObservationIngress {
        self.active
            .read()
            .expect("observation active ingress lock")
            .as_ref()
            .and_then(|plan| plan.active.as_ref())
            .expect("ordinary payload must be active")
            .ingress
            .clone()
    }

    #[cfg(test)]
    pub(crate) fn native_custody_memory_charge_for_test() -> (usize, usize) {
        (
            crate::observation_pipeline::cleanup::CleanupRoot::fixed_metadata_and_stack_charge(),
            2 * crate::observation_pipeline::cleanup::ACTOR_STACK_BYTES,
        )
    }

    #[cfg(test)]
    pub(crate) fn active_owner_joined_for_test(&self) -> impl Fn() -> bool + Send + 'static {
        let current = self.active.read().unwrap();
        let receipt = current
            .as_ref()
            .unwrap()
            .active
            .as_ref()
            .unwrap()
            .actor
            .receipt()
            .clone();
        move || receipt.read().is_some()
    }

    #[cfg(test)]
    pub(crate) fn ordinary_ready_for_test(
        &self,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
    ) -> bool {
        self.active.try_read().is_ok_and(|current| {
            current.as_ref().is_some_and(|plan| {
                Arc::ptr_eq(&plan.settings, settings)
                    && (plan
                        .settings
                        .candidate()
                        .observation_policy
                        .is_disabled_default()
                        || plan
                            .active
                            .as_ref()
                            .is_some_and(|active| !active.unavailable()))
            })
        })
    }
}

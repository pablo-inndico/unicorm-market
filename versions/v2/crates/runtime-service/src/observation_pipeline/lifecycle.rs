use super::{
    InstalledPlan, ObservationPipeline,
    completion::BoundedFailure,
    open_interest_source::supervisor::{HistoryPlanPublishOutcome, OpenInterestHistoryPlan},
    plan::InstallOutcome,
    reference_source::{plan::ReferencePlan, supervisor::ReferencePlanPublishOutcome},
    rpi_depth_supervisor::RpiDepthPlanPublishOutcome,
};
use std::sync::Arc;
use v2_market_observation::ObservationSnapshot;
use v2_runtime_core::SharedSettingsSnapshot;

mod activation;
#[cfg(test)]
mod activation_spec;
#[cfg(test)]
mod retirement_spec;
mod setup;

impl ObservationPipeline {
    /// Installation success is not activation/readiness. A rejected exclusive
    /// acquisition leaves the entire prior plan and source-polling rule intact.
    pub(crate) fn apply_settings(&self, settings: SharedSettingsSnapshot) -> bool {
        !matches!(self.install_settings(settings), InstallOutcome::Rejected)
    }

    pub(crate) fn install_settings(&self, settings: SharedSettingsSnapshot) -> InstallOutcome {
        let Ok(mut current) = self.active.try_write() else {
            return InstallOutcome::Rejected;
        };
        if !current
            .as_ref()
            .is_some_and(|plan| Arc::ptr_eq(&plan.settings, &settings))
        {
            if let Some(previous) = current.as_mut().and_then(|plan| plan.active.take()) {
                drop(previous);
            }
            *current = Some(InstalledPlan {
                settings,
                active: None,
                acknowledgements: 0,
                gap_mask: 0,
                pending_reason: None,
            });
        }
        let plan = current.as_mut().unwrap();
        if plan
            .settings
            .candidate()
            .observation_policy
            .is_disabled_default()
        {
            drop(plan.active.take());
            self.cache
                .begin_activation(0)
                .publish(Arc::new(ObservationSnapshot::empty(
                    plan.settings.revision(),
                    plan.settings.fingerprint(),
                    0,
                )));
            self.acknowledge_sources(plan);
            return InstallOutcome::Disabled;
        }
        if plan
            .active
            .as_ref()
            .is_some_and(|active| active.unavailable())
        {
            drop(plan.active.take());
            plan.acknowledgements = 0;
            plan.gap_mask |= enabled_mask(&plan.settings);
        }
        if plan.active.is_none() {
            self.activate(plan);
        }
        self.acknowledge_sources(plan);
        if plan.active.is_some() {
            InstallOutcome::Active
        } else {
            InstallOutcome::Pending
        }
    }

    fn acknowledge_sources(&self, plan: &mut InstalledPlan) {
        // Only a latest complete plan is retained. A refused mailbox is
        // post-commit maintenance, never a rejected Settings installation.
        if plan.acknowledgements & 1 == 0
            && matches!(
                self.rpi_supervisor.try_publish(plan.settings.clone()),
                RpiDepthPlanPublishOutcome::Published | RpiDepthPlanPublishOutcome::Replaced
            )
        {
            plan.acknowledgements |= 1;
        }
        if plan.acknowledgements & 2 == 0 {
            let target = ReferencePlan::new(
                plan.settings.clone(),
                plan.active.as_ref().map(|active| active.ingress.clone()),
            );
            if matches!(
                self.reference_supervisor.try_publish(target),
                ReferencePlanPublishOutcome::Published | ReferencePlanPublishOutcome::Replaced
            ) {
                plan.acknowledgements |= 2;
            }
        }
        if plan.acknowledgements & 4 == 0 {
            let target = OpenInterestHistoryPlan::new(
                plan.settings.clone(),
                plan.active.as_ref().map(|active| active.ingress.clone()),
            )
            .with_audit(plan.active.as_ref().map(|active| active.audit.clone()));
            if matches!(
                self.open_interest_history_supervisor.try_publish(target),
                HistoryPlanPublishOutcome::Published | HistoryPlanPublishOutcome::Replaced
            ) {
                plan.acknowledgements |= 4;
            }
        }
    }
}

pub(super) fn enabled_mask(settings: &SharedSettingsSnapshot) -> u16 {
    v2_market_observation::ObservationFamily::ALL
        .into_iter()
        .filter(|family| super::family_enabled(*family, settings))
        .fold(0, |mask, family| mask | (1 << (family.code() - 1)))
}

fn pending(plan: &mut InstalledPlan, reason: &'static str) {
    plan.pending_reason = Some(BoundedFailure::new(reason));
    plan.gap_mask |= enabled_mask(&plan.settings);
}

#[cfg(test)]
mod combined_spec;

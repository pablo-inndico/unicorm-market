use v2_market_observation::{SampledSourceReason, SampledSourceState};

use super::{
    LaneMailbox, ReferenceSampler, ReferenceSamplerFactory, ReferenceSamplerStatus, publish_status,
};
use crate::observation_pipeline::reference_source::plan::{
    ReferenceFamily, ReferencePlan, ReferenceTransportKey,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_latest_plan(
    family: ReferenceFamily,
    mailbox: &LaneMailbox,
    factory: &dyn ReferenceSamplerFactory,
    mut plan: ReferencePlan,
    active: &mut Option<Box<dyn ReferenceSampler>>,
    active_key: &mut Option<ReferenceTransportKey>,
    target: &mut Option<ReferencePlan>,
    source_generation: &mut u64,
    last_status: &mut Option<ReferenceSamplerStatus>,
) {
    let mut desired_key = plan.transport_key(family);
    if active_key.as_ref() != Some(&desired_key) {
        if let Some(mut sampler) = active.take() {
            let _ = sampler.shutdown();
        }
        *last_status = None;
        while let Some(latest) = mailbox.take_latest() {
            plan = latest;
        }
        desired_key = plan.transport_key(family);
        *active_key = None;
        if desired_key.enabled {
            start_enabled(
                family,
                factory,
                &plan,
                desired_key,
                active,
                active_key,
                target,
                source_generation,
            );
        } else {
            *active_key = Some(desired_key);
        }
    } else if let Some(sampler) = active.as_mut() {
        sampler.update_provenance(plan.revision(), plan.fingerprint());
    }
    *target = Some(plan);
}

#[allow(clippy::too_many_arguments)]
fn start_enabled(
    family: ReferenceFamily,
    factory: &dyn ReferenceSamplerFactory,
    plan: &ReferencePlan,
    desired_key: ReferenceTransportKey,
    active: &mut Option<Box<dyn ReferenceSampler>>,
    active_key: &mut Option<ReferenceTransportKey>,
    target: &mut Option<ReferencePlan>,
    source_generation: &mut u64,
) {
    let Some(next_generation) = source_generation.checked_add(1) else {
        *target = Some(plan.clone());
        return;
    };
    *source_generation = next_generation;
    match factory.start(family, plan, next_generation) {
        Ok(sampler) => {
            *active = Some(sampler);
            *active_key = Some(desired_key);
        }
        Err(_) => publish_status(
            family,
            plan,
            ReferenceSamplerStatus {
                state: SampledSourceState::Unavailable,
                reason: SampledSourceReason::StartFailed,
                source_revision: plan.revision(),
                source_fingerprint: plan.fingerprint(),
                sampler_generation: next_generation,
                request_sequence: 0,
                requests: 0,
                provider_weight: 0,
                rate_limits: 0,
                queue_depth: 0,
                queue_high_water: 0,
                dropped_outputs: 0,
                backoff_us: 0,
            },
        ),
    }
}

use super::{
    rpi_depth_owner::RpiDepthRuntimeOwner,
    rpi_depth_recorder::RpiDepthRecorderContext,
    rpi_depth_supervisor::{
        RpiDepthPlan, RpiDepthPlanChange, RpiDepthTransport, RpiDepthTransportFactory,
        classify_rpi_depth_plan,
    },
};

pub(super) fn apply_plan(
    active: &mut Option<RpiDepthPlan>,
    transport: &mut Option<Box<dyn RpiDepthTransport>>,
    owner: &mut Option<RpiDepthRuntimeOwner>,
    desired: RpiDepthPlan,
    factory: &dyn RpiDepthTransportFactory,
    recorder_context: &RpiDepthRecorderContext,
) {
    let change = classify_rpi_depth_plan(active.as_ref(), &desired);
    match change {
        RpiDepthPlanChange::NoChange => {}
        RpiDepthPlanChange::ProvenanceOnly | RpiDepthPlanChange::OwnerPolicy => {
            if let Some(owner) = owner.as_mut() {
                owner.rotate_settings(
                    desired.settings.clone(),
                    change == RpiDepthPlanChange::OwnerPolicy,
                );
            }
            if let Some(transport) = transport.as_mut() {
                transport
                    .update_provenance(desired.settings.revision(), desired.settings.fingerprint());
            }
        }
        RpiDepthPlanChange::TransportProjection => {
            stop_transport(transport);
            let pair_changed = active.as_ref().is_some_and(|value| {
                value.settings.pair().as_str() != desired.settings.pair().as_str()
            });
            if owner.is_none() || pair_changed {
                *owner = Some(RpiDepthRuntimeOwner::with_recorder(
                    desired.settings.clone(),
                    recorder_context.clone(),
                ));
            } else if let Some(owner) = owner.as_mut() {
                owner.rotate_settings(desired.settings.clone(), true);
            }
            *transport = start_transport(&desired, owner.as_mut(), factory);
        }
        RpiDepthPlanChange::Disable => {
            stop_transport(transport);
            *owner = None;
        }
    }
    *active = Some(desired);
}

pub(super) fn restart_if_requested(
    active: Option<&RpiDepthPlan>,
    transport: &mut Option<Box<dyn RpiDepthTransport>>,
    owner: Option<&mut RpiDepthRuntimeOwner>,
    factory: &dyn RpiDepthTransportFactory,
) {
    let Some(owner) = owner else { return };
    if !owner.take_restart_request() {
        return;
    }
    stop_transport(transport);
    if let Some(active) = active {
        *transport = start_transport(active, Some(owner), factory);
    }
}

fn start_transport(
    plan: &RpiDepthPlan,
    owner: Option<&mut RpiDepthRuntimeOwner>,
    factory: &dyn RpiDepthTransportFactory,
) -> Option<Box<dyn RpiDepthTransport>> {
    let mut config = plan.config.clone()?;
    config.generation_floor = owner
        .as_deref()
        .map_or(0, |value| value.generation_high_water);
    match factory.start(config) {
        Ok(transport) => {
            if let Some(owner) = owner {
                owner.clear_transport_failure();
            }
            Some(transport)
        }
        Err(error) => {
            if let Some(owner) = owner {
                owner.set_transport_failure(error);
            }
            None
        }
    }
}

fn stop_transport(transport: &mut Option<Box<dyn RpiDepthTransport>>) {
    if let Some(mut active) = transport.take() {
        active.stop();
    }
}

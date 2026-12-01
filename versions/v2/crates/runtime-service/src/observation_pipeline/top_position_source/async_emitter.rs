//! Synthetic transport only: one typed admission, one successful output binding.
use super::{FakeFactory, *};
use v2_market_data_binance::positioning::{
    TopTraderPositionRatioSample, TopTraderPositionRequestAdmission as A,
};
pub(super) fn attempt(
    factory: &FakeFactory,
    end: u64,
    ratio: f64,
) -> Result<Option<(Request, u64)>, Error> {
    let (started, sequence) = {
        let s = factory.state.lock().unwrap();
        (
            s.latest.clone().expect("started source"),
            s.status.as_ref().unwrap().request_sequence + 1,
        )
    };
    let mut request = Request {
        market_family: FuturesMarketFamily::UsdM,
        symbol: AdapterPairIdentity::new(started.settings.pair().as_str()).unwrap(),
        period_us: TOP_TRADER_POSITION_PERIOD_US,
        source_revision: 999,
        source_fingerprint: 0,
        sampler_generation: started.generation,
        request_sequence: sequence,
        access: v2_market_data_binance::positioning::TopTraderPositionAccess::Ready {
            rotation_generation: 7,
        },
    };
    let p = match started.custody.try_bind(request)? {
        A::Deferred => return Ok(None),
        A::Bound(p) => p,
    };
    request.source_revision = p.source_revision;
    request.source_fingerprint = p.source_fingerprint;
    let now = crate::now_us();
    let value = Response::Reported(TopTraderPositionRatioSample {
        request,
        long_short_ratio: ratio,
        long_position_fraction: 0.6,
        short_position_fraction: 0.3,
        period_end_us: end,
        request_started_us: now - 1,
        received_at_us: now,
    });
    let mut s = factory.state.lock().unwrap();
    s.outputs.push_back(value);
    let depth = s.outputs.len();
    let status = s.status.as_mut().unwrap();
    status.state = v2_market_data_binance::SampledWorkerState::Healthy;
    status.reason = v2_market_data_binance::SampledWorkerReason::None;
    status.source_revision = p.source_revision;
    status.source_fingerprint = p.source_fingerprint;
    status.request_sequence = sequence;
    status.requests += 1;
    status.queue_depth = depth;
    status.queue_high_water = status.queue_high_water.max(depth);
    Ok(Some((request, now)))
}
pub(super) fn verify_status(factory: &FakeFactory, settings: &SharedSettingsSnapshot) {
    let state = factory.state.lock().unwrap();
    assert!(Arc::ptr_eq(
        &state.latest.as_ref().unwrap().settings,
        settings
    ));
    assert!(
        state.outputs.len() <= 32,
        "fake transport exceeded real output quota"
    );
    assert!(state.status.as_ref().unwrap().queue_high_water <= 32);
}
#[test]
fn deferred_emission_creates_no_output_and_success_binds_once_with_original_provenance() {
    use super::super::{
        control::{CaptureAuthority, TopPositionPlan},
        controller::Controller,
        fixture::settings,
    };
    use crate::observation_pipeline::ingress::ObservationIngress;
    let (_, settings) = settings(32);
    let authority = Arc::new(CaptureAuthority::default());
    let factory = FakeFactory::default();
    let mut controller = Controller::new(Arc::new(factory.clone()), authority.clone());
    let (ingress, _receiver) = ObservationIngress::bounded(settings.clone());
    controller.update_target(TopPositionPlan::new(
        settings.clone(),
        authority.observe(true),
        Some(ingress),
    ));
    controller.tick(crate::now_us());
    let custody = controller.custody();
    let guard = custody.state.lock().unwrap();
    assert!(
        attempt(&factory, crate::now_us() - 1_000, 4.0)
            .unwrap()
            .is_none()
    );
    assert!(factory.state.lock().unwrap().outputs.is_empty());
    assert_eq!(
        factory
            .state
            .lock()
            .unwrap()
            .status
            .as_ref()
            .unwrap()
            .request_sequence,
        0
    );
    drop(guard);
    assert_eq!(custody.health().unwrap().bindings, 0);
    let (request, _) = attempt(&factory, crate::now_us() - 1_000, 4.0)
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            request.request_sequence,
            request.source_revision,
            request.source_fingerprint
        ),
        (1, settings.revision(), settings.fingerprint())
    );
    assert_eq!(custody.health().unwrap().bindings, 1);
    assert_eq!(factory.state.lock().unwrap().outputs.len(), 1);
    assert!(controller.stop().complete);
}

#![allow(dead_code)]
#![allow(
    clippy::duplicate_mod,
    reason = "reuse accepted private fixtures read-only without changing their visibility"
)]
#[path = "../estimator_common/mod.rs"]
mod estimator_common;
#[path = "../../../../fixtures/baseline-input.rs"]
pub mod inputs;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::{BaselineEstimator, prepare_baseline};
pub fn request(input: Arc<AnalysisInputView>) -> Arc<BarrierRequest> {
    let horizon = input.settings.candidate().operation_horizon_us;
    Arc::new(BarrierRequest {
        schema_version: 1,
        policy_version: PAYOFF_POLICY_VERSION.into(),
        input,
        side: BarrierSide::Long,
        reference: BarrierReference::Midpoint,
        target_distance_bps: 20.,
        stop_distance_bps: 10.,
        horizon: ForecastHorizon::ElapsedTime {
            duration_us: horizon,
        },
        expires_at_us: inputs::NOW + 1000,
    })
}
pub fn terminal() -> (
    Arc<OpportunitySnapshot>,
    ModelManifest,
    Arc<NativeFeatureVector>,
    AnalysisReadContext,
) {
    let (artifact, load, v) = estimator_common::fixture(BaselineModel::B1);
    let e = BaselineEstimator::new(prepare_baseline(artifact, &load).unwrap());
    let raw = Arc::new(e.estimate(&v, load.as_of_us).unwrap());
    let input = &v.selection.input;
    let c = AnalysisReadContext {
        settings: load.settings,
        as_of_us: load.as_of_us,
        sources: vec![
            input
                .context
                .as_ref()
                .unwrap()
                .source
                .as_ref()
                .unwrap()
                .current
                .clone(),
            input
                .evidence
                .as_ref()
                .unwrap()
                .executed
                .as_ref()
                .unwrap()
                .current
                .current
                .clone(),
            input
                .evidence
                .as_ref()
                .unwrap()
                .liquidity
                .as_ref()
                .unwrap()
                .current
                .current
                .clone(),
        ],
        available_bytes: ANALYSIS_TOTAL_BYTES,
    };
    let o = OpportunitySnapshot::from_analysis(
        Some(&raw),
        ForecastHorizon::ElapsedTime {
            duration_us: c.settings.candidate().operation_horizon_us,
        },
        Some(e.manifest()),
        Some(&v),
        &c,
    )
    .unwrap();
    (Arc::new(o), e.manifest().clone(), v, c)
}

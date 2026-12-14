#![allow(dead_code)]
#[path = "../../../../fixtures/baseline-input.rs"]
mod inputs;
pub use inputs::NOW;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
pub fn fixture(
    kind: BaselineModel,
) -> (
    BaselineArtifact,
    ArtifactLoadRequest,
    Arc<NativeFeatureVector>,
) {
    let (mut native, context) = inputs::fixture();
    Arc::make_mut(
        &mut Arc::make_mut(&mut native)
            .context
            .as_mut()
            .unwrap()
            .snapshot,
    )
    .fast
    .depth_imbalance = Some(0.5);
    let selected = admit_analysis_inputs(native, &context).unwrap();
    let schema = FeatureSchema::for_model(kind);
    let vector = Arc::new(select_baseline_features(selected, &schema, &context).unwrap());
    let artifact = BaselineArtifact {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        target_unit: MeasurementUnit::BasisPoints,
        manifest: ModelManifest {
            schema_version: 1,
            identity: ModelIdentity {
                kind,
                version: "synthetic-v1".into(),
                features: schema,
                instrument: "BTCUSDT".into(),
                venue: Venue::BinanceFutures,
                market_type: MarketType::UsdtMarginedPerpetual,
                horizon_us: context.settings.candidate().operation_horizon_us,
            },
            fit_through_us: 100,
            calibration_through_us: 200,
            admission: None,
        },
        fit_started_us: 1,
        calibration_started_us: 101,
        dataset_id: "synthetic-only".into(),
        fit_run_id: "fit-fixture".into(),
        calibration_run_id: "cal-fixture".into(),
        valid_from_us: 201,
        valid_until_us: NOW + 10000000,
        intercept_bps: 0.,
        coefficients: match kind {
            BaselineModel::B0 => vec![],
            BaselineModel::B1 => vec![2., 3., 0., 0.],
            BaselineModel::C1 => vec![2., 3., 0., 0., -2., 0.1],
        },
        ordered_residuals_bps: (1..=10).map(f64::from).collect(),
        minimum_calibration_samples: 10,
        calibrated_fit: ArtifactDigest([0; 32]),
    };
    request(artifact, context.settings, vector)
}
pub fn request(
    mut a: BaselineArtifact,
    settings: SharedSettingsSnapshot,
    vector: Arc<NativeFeatureVector>,
) -> (
    BaselineArtifact,
    ArtifactLoadRequest,
    Arc<NativeFeatureVector>,
) {
    a.calibrated_fit = baseline_fit_digest(&a).unwrap();
    let (digest, expected) = baseline_artifact_identity(&a).unwrap();
    let admission = Some(AdmissionIdentity {
        report_id: "SYNTHETIC TEST ONLY / no study approval".into(),
        model: expected.clone(),
        evaluated_through_us: 300,
        disposition: StudyDisposition::Accepted,
    });
    let request = ArtifactLoadRequest {
        settings,
        expected,
        content_digest: digest,
        admission,
        as_of_us: NOW,
        session_state: SessionState::Closed,
        available_bytes: 8 * 1024 * 1024,
    };
    (a, request, vector)
}

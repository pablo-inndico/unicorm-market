#![allow(dead_code)]
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
pub fn artifact(
    s: &SharedSettingsSnapshot,
    kind: BaselineModel,
    center: BasisPoints,
) -> BaselineArtifact {
    let mut a = BaselineArtifact {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        target_unit: MeasurementUnit::BasisPoints,
        manifest: ModelManifest {
            schema_version: 1,
            identity: ModelIdentity {
                kind,
                version: format!("adaptive-fixture-{center}"),
                features: FeatureSchema::for_model(kind),
                instrument: s.pair().as_str().into(),
                venue: s.candidate().venue,
                market_type: s.candidate().market_type,
                horizon_us: s.candidate().operation_horizon_us,
            },
            fit_through_us: 2,
            calibration_through_us: 4,
            admission: None,
        },
        fit_started_us: 1,
        calibration_started_us: 3,
        dataset_id: "synthetic-fixture-fit".into(),
        fit_run_id: "new-adaptive-proof".into(),
        calibration_run_id: "synthetic-fixture-cal".into(),
        valid_from_us: 5,
        valid_until_us: u64::MAX - 1,
        intercept_bps: center,
        coefficients: vec![0.; kind.scalar_count()],
        ordered_residuals_bps: vec![0.; 128],
        minimum_calibration_samples: 128,
        calibrated_fit: ArtifactDigest([0; 32]),
    };
    a.calibrated_fit = baseline_fit_digest(&a).unwrap();
    a
}
pub fn model(
    s: &SharedSettingsSnapshot,
    kind: BaselineModel,
    center: BasisPoints,
) -> Arc<BaselineEstimator> {
    Arc::new(BaselineEstimator::new(
        prepare_shadow_baseline(
            artifact(s, kind, center),
            s.clone(),
            6,
            ANALYSIS_TOTAL_BYTES,
        )
        .unwrap(),
    ))
}
pub fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    c.adaptive_model.enabled = true;
    SettingsPort::new().apply(c).unwrap()
}
pub fn world() -> adaptive_model_proof::World {
    let mut h = analysis_tui_proof::fixture::Harness::new();
    let mut c = h.settings.candidate().clone();
    c.adaptive_model.enabled = true;
    h.settings = SettingsPort::new().apply(c).unwrap();
    h.stage = MarketEvidenceStage::from_settings(Some(h.settings.clone()));
    h.context = ContextAggregator::from_settings(Some(h.settings.clone()));
    let input = h.warm();
    adaptive_model_proof::World::from_seed(h, input)
}
#[path = "../../../baseline-input.rs"]
mod native;
pub fn frame(
    s: &SharedSettingsSnapshot,
    at: u64,
    seq: u64,
    price: PriceQuotePerBase,
    generation: u64,
) -> (Arc<AnalysisInputView>, AnalysisReadContext) {
    fn stamp(p: &mut Arc<SourceStamp>, at: u64, seq: u64, g: u64) {
        let p = Arc::make_mut(p);
        p.current.generation = g;
        p.current.sequence = seq;
        p.event_at_us = at;
        p.received_at_us = at;
        p.calculated_at_us = at;
        p.published_at_us = at;
        p.publication_revision = seq;
        p.window_generation = Some(g);
    }
    let (mut input, mut c) = native::fixture();
    let i = Arc::make_mut(&mut input);
    i.settings = s.clone();
    i.assessed_at_us = at;
    let p = i.context.as_mut().unwrap();
    p.settings = s.clone();
    stamp(p.source.as_mut().unwrap(), at, seq, generation);
    let ctx = Arc::make_mut(&mut p.snapshot);
    ctx.last_tick_us = at;
    ctx.source_revision = s.revision();
    ctx.source_fingerprint = s.fingerprint();
    ctx.last_sample_index = Some(at / s.operation_profile().policy.decision_cadence_us);
    ctx.fast.mid_price = Some(price);
    ctx.slow.mid_price = Some(price);
    let e = i.evidence.as_mut().unwrap();
    e.settings = s.clone();
    let n = Arc::make_mut(&mut e.snapshot);
    n.revision = seq;
    n.generated_at_us = at;
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    for f in [&mut n.executed_flow, &mut n.liquidity] {
        f.event_time_us = at;
        f.receive_time_us = at;
    }
    for p in [&mut e.executed, &mut e.liquidity].into_iter().flatten() {
        stamp(&mut p.current, at, seq, generation);
        if let Some(prev) = &mut p.previous {
            stamp(prev, at - 1, seq - 1, generation);
        }
    }
    c.settings = s.clone();
    c.as_of_us = at;
    c.available_bytes = ANALYSIS_TOTAL_BYTES;
    c.sources = vec![
        p.source.as_ref().unwrap().current.clone(),
        e.executed.as_ref().unwrap().current.current.clone(),
        e.liquidity.as_ref().unwrap().current.current.clone(),
    ];
    (input, c)
}

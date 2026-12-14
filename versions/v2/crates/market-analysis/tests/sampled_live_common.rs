#![allow(dead_code)]
//! Artificial-clock branch proof only. These outcomes are never real study evidence.
#[path = "study_common/mod.rs"]
mod study_common;
use std::sync::Arc;
pub use study_common::NOW;
use study_common::*;
use v2_analysis_contracts::*;
use v2_market_analysis::*;
use v2_runtime_core::*;
pub fn live_fixture() -> Fixture {
    let mut f = fixture();
    let s = SettingsPort::new()
        .restore(&FileSettingsRepository::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../audits/evidence/live-validation-pilot-2026-12-04/settings.snapshot"
        )))
        .unwrap()
        .unwrap();
    let input = Arc::make_mut(&mut f.0);
    input.settings = s.clone();
    let c = input.context.as_mut().unwrap();
    c.settings = s.clone();
    let n = Arc::make_mut(&mut c.snapshot);
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    let e = input.evidence.as_mut().unwrap();
    e.settings = s.clone();
    let n = Arc::make_mut(&mut e.snapshot);
    n.source_revision = s.revision();
    n.source_fingerprint = s.fingerprint();
    f.1.settings = s;
    f
}
pub fn price(at: u64) -> f64 {
    10000. * (1. + 0.005 * ((at - NOW) as f64 / 100_000_000.).sin())
}
pub fn model(s: SharedSettingsSnapshot, until: u64, kind: BaselineModel) -> Arc<BaselineEstimator> {
    let mut a = BaselineArtifact {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        target_unit: MeasurementUnit::BasisPoints,
        manifest: ModelManifest {
            schema_version: 1,
            identity: ModelIdentity {
                kind,
                version: format!("adaptive-ridge-v1-1-{kind:?}"),
                features: FeatureSchema::for_model(kind),
                instrument: "BTCUSDT".into(),
                venue: s.candidate().venue,
                market_type: s.candidate().market_type,
                horizon_us: 600_000_000,
            },
            fit_through_us: 2,
            calibration_through_us: 4,
            admission: None,
        },
        fit_started_us: 1,
        calibration_started_us: 3,
        dataset_id: "synthetic-algorithm-only".into(),
        fit_run_id: "adaptive-fixed-ridge1-1".into(),
        calibration_run_id: "synthetic-cal".into(),
        valid_from_us: NOW,
        valid_until_us: until,
        intercept_bps: 0.,
        coefficients: if kind == BaselineModel::B0 {
            vec![]
        } else {
            vec![0., 0., 0., 0., 200., 0.]
        },
        ordered_residuals_bps: (0..128)
            .map(|i| {
                if i < 16 {
                    -1.
                } else if i < 112 {
                    0.
                } else {
                    1.
                }
            })
            .collect(),
        minimum_calibration_samples: 128,
        calibrated_fit: ArtifactDigest([0; 32]),
    };
    a.calibrated_fit = baseline_fit_digest(&a).unwrap();
    Arc::new(BaselineEstimator::new(
        prepare_shadow_baseline(a, s, NOW, ANALYSIS_TOTAL_BYTES).unwrap(),
    ))
}

pub fn sampled(f: &Fixture, at: u64, mid: f64, seq: u64, flow: f64) -> Fixture {
    let (mut input, mut c) = sample(f, at, mid, seq, flow);
    let s = input.settings.clone();
    let p = Arc::make_mut(&mut input).context.as_mut().unwrap();
    let n = Arc::make_mut(&mut p.snapshot);
    for w in [&mut n.fast, &mut n.slow] {
        w.expected_samples = w.window_us / n.cadence_us + 1;
        w.observations = w.expected_samples;
    }
    let window = |f: &ContextFeatures| {
        let last = n.last_sample_index.unwrap();
        let first = last - (f.expected_samples - 1);
        SampledWindowProof {
            window_us: f.window_us,
            first_index: Some(first),
            last_index: Some(last),
            observations: f.observations,
            predecessor_index: first.checked_sub(1),
            predecessor_known: true,
            contributions_observed: true,
        }
    };
    let fast = window(&n.fast);
    let slow = window(&n.slow);
    let stamp = Arc::make_mut(p.source.as_mut().unwrap());
    stamp.current.route = SAMPLED_CONTEXT_ROUTE_V2.into();
    c.sources[0] = stamp.current.clone();
    p.sampled = Some(Arc::new(SampledContextProof {
        settings: s,
        context: p.snapshot.clone(),
        series_epoch: 1,
        fast,
        slow,
        raw_transitions: 0,
        raw_gaps: 0,
        unknown_transitions: 0,
        missing_publications: 0,
    }));
    (input, c)
}

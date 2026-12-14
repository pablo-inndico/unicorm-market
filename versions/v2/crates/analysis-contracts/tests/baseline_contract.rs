#[path = "../../../fixtures/baseline-input.rs"]
mod baseline_common;
use baseline_common::NOW;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::*;
fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}
fn manifest() -> ModelManifest {
    ModelManifest {
        schema_version: 1,
        identity: ModelIdentity {
            kind: BaselineModel::B1,
            version: "b1-fixture-v1".into(),
            features: FeatureSchema::b1(),
            instrument: "BTCUSDT".into(),
            venue: Venue::BinanceFutures,
            market_type: MarketType::UsdtMarginedPerpetual,
            horizon_us: 600000000,
        },
        fit_through_us: 100,
        calibration_through_us: 200,
        admission: None,
    }
}
#[test]
fn frozen_schema_rejects_unit_namespace_scope_and_order_substitution() {
    let s = settings();
    let mut schema = FeatureSchema::b1();
    assert!(schema.validate(&s).is_ok());
    schema.fields[0].unit = MeasurementUnit::Ratio;
    assert_eq!(schema.validate(&s), Err(InputReason::WrongUnit));
    let mut schema = FeatureSchema::c1();
    schema.fields[5].meaning = NativeMeaning::RetainedEventWindow;
    assert_eq!(schema.validate(&s), Err(InputReason::WrongScope));
    let mut schema = FeatureSchema::b1();
    schema.fields.swap(0, 1);
    assert_eq!(schema.validate(&s), Err(InputReason::WrongDefinition));
}
#[test]
fn active_result_needs_matching_admission_and_finite_ordered_terminal_ranges() {
    let s = settings();
    let mut m = manifest();
    let mut out = AnalysisSnapshot {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        settings: s.clone(),
        model: Some(m.identity.clone()),
        state: AnalysisState::Available,
        reason: InputReason::None,
        assessed_at_us: NOW,
        expires_at_us: NOW + 1000,
        inputs: None,
        estimate: Some(TerminalEstimate {
            center_bps: 1.,
            q10_bps: -2.,
            q50_bps: 0.,
            q90_bps: 4.,
        }),
    };
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &s, NOW),
        Err(InputReason::NotAdmitted)
    );
    m.admission = Some(AdmissionIdentity {
        report_id: "approved-fixture".into(),
        model: m.identity.clone(),
        evaluated_through_us: 900,
        disposition: StudyDisposition::Accepted,
    });
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &s, NOW),
        Err(InputReason::MissingInput)
    );
    out.inputs = Some(vector(&s));
    assert!(out.validate(Some(&m), out.inputs.as_ref(), &s, NOW).is_ok());
    out.estimate.as_mut().unwrap().q10_bps = 9.;
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &s, NOW),
        Err(InputReason::InvalidRange)
    );
    out.estimate.as_mut().unwrap().q10_bps = f64::NAN;
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &s, NOW),
        Err(InputReason::NonFinite)
    );
    out.estimate = None;
    out.state = AnalysisState::Unavailable;
    out.reason = InputReason::MissingArtifact;
    assert!(out.validate(Some(&m), out.inputs.as_ref(), &s, NOW).is_ok());
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &Arc::new((*s).clone()), NOW),
        Err(InputReason::ForeignSettings)
    );
}
#[test]
fn model_market_horizon_and_calibration_chronology_are_pinned() {
    let s = settings();
    let mut m = manifest();
    assert!(m.validate(&s, 1000).is_ok());
    m.identity.horizon_us = 1;
    assert_eq!(m.validate(&s, 1000), Err(InputReason::WrongHorizon));
    m = manifest();
    m.fit_through_us = 201;
    assert_eq!(m.validate(&s, 1000), Err(InputReason::FutureInput));
    m = manifest();
    m.identity.instrument = "ETHUSDT".into();
    assert_eq!(m.validate(&s, 1000), Err(InputReason::WrongSource));
}
#[test]
fn advisory_terminal_ranges_cannot_bypass_predictive_admission() {
    let s = settings();
    let m = manifest();
    let out = AnalysisSnapshot {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        settings: s.clone(),
        model: Some(m.identity.clone()),
        state: AnalysisState::Advisory,
        reason: InputReason::None,
        assessed_at_us: NOW,
        expires_at_us: NOW + 1000,
        inputs: None,
        estimate: Some(TerminalEstimate {
            center_bps: 1.,
            q10_bps: -2.,
            q50_bps: 0.,
            q90_bps: 4.,
        }),
    };
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &s, NOW),
        Err(InputReason::NotAdmitted)
    );
}

fn vector(s: &SharedSettingsSnapshot) -> Arc<NativeFeatureVector> {
    let (mut i, _) = baseline_common::fixture();
    let input = Arc::make_mut(&mut i);
    input.settings = s.clone();
    input.context.as_mut().unwrap().settings = s.clone();
    input.evidence.as_mut().unwrap().settings = s.clone();
    let raw = [2., 0.25, 3., 3., -0.5, 42.];
    let metrics = std::array::from_fn(|k| SelectedNativeMetric {
        contract: BASELINE_METRICS[k].contract(),
        value: Some(raw[k]),
        reason: InputReason::None,
        source: Some(if k < 4 {
            i.context.as_ref().unwrap().source.as_ref().unwrap().clone()
        } else if k == 4 {
            i.evidence
                .as_ref()
                .unwrap()
                .executed
                .as_ref()
                .unwrap()
                .current
                .clone()
        } else {
            i.evidence
                .as_ref()
                .unwrap()
                .liquidity
                .as_ref()
                .unwrap()
                .current
                .clone()
        }),
        scope: None,
    });
    Arc::new(NativeFeatureVector {
        selection: Arc::new(SelectedAnalysisFeatures {
            input: i,
            metrics,
            midpoint: Some(10000.),
            reference_reason: InputReason::None,
            assessed_at_us: NOW,
            requested_bytes: 40000,
        }),
        schema: FeatureSchema::b1(),
        values: raw[..4].to_vec(),
        as_of_us: NOW,
    })
}
#[test]
fn input_identity_and_descriptive_unavailability_are_part_of_the_result_contract() {
    let s = settings();
    let m = manifest();
    let out = AnalysisSnapshot {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        settings: s.clone(),
        model: Some(m.identity.clone()),
        state: AnalysisState::Advisory,
        reason: InputReason::NotAdmitted,
        assessed_at_us: NOW,
        expires_at_us: NOW + 1000,
        estimate: None,
        inputs: Some(vector(&s)),
    };
    assert!(out.validate(Some(&m), out.inputs.as_ref(), &s, NOW).is_ok());
    let mut m = m;
    m.admission = Some(AdmissionIdentity {
        report_id: "fixture-only".into(),
        model: m.identity.clone(),
        evaluated_through_us: 900,
        disposition: StudyDisposition::Accepted,
    });
    let mut out = out;
    out.state = AnalysisState::Available;
    out.reason = InputReason::None;
    out.estimate = Some(TerminalEstimate {
        center_bps: 0.,
        q10_bps: -1.,
        q50_bps: 0.,
        q90_bps: 1.,
    });
    assert!(out.validate(Some(&m), out.inputs.as_ref(), &s, NOW).is_ok());
    let vector = Arc::make_mut(out.inputs.as_mut().unwrap());
    vector.values[0] = 99.;
    assert_eq!(
        out.validate(Some(&m), out.inputs.as_ref(), &s, NOW),
        Err(InputReason::WrongDefinition)
    );
}
#[test]
fn estimator_port_keeps_same_settings_and_same_consumed_input_arc() {
    struct Absent {
        settings: SharedSettingsSnapshot,
        model: ModelManifest,
    }
    impl EstimatorPort for Absent {
        fn settings(&self) -> &SharedSettingsSnapshot {
            &self.settings
        }
        fn manifest(&self) -> &ModelManifest {
            &self.model
        }
        fn estimate(
            &self,
            input: &Arc<NativeFeatureVector>,
            as_of_us: u64,
        ) -> Result<AnalysisSnapshot, InputReason> {
            Ok(AnalysisSnapshot {
                schema_version: 1,
                measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
                settings: self.settings.clone(),
                model: Some(self.model.identity.clone()),
                state: AnalysisState::Unavailable,
                reason: InputReason::NotAdmitted,
                assessed_at_us: as_of_us,
                expires_at_us: as_of_us,
                estimate: None,
                inputs: Some(input.clone()),
            })
        }
    }
    let s = settings();
    let estimator = Absent {
        settings: s.clone(),
        model: manifest(),
    };
    let port: &dyn EstimatorPort = &estimator;
    let input = vector(&s);
    let out = port.estimate(&input, NOW).unwrap();
    assert!(Arc::ptr_eq(port.settings(), &s));
    assert!(Arc::ptr_eq(out.inputs.as_ref().unwrap(), &input));
    assert!(
        out.validate(Some(port.manifest()), Some(&input), &s, NOW)
            .is_ok()
    );
}
#[test]
fn a_valid_but_different_vector_cannot_replace_the_consumed_request() {
    let s = settings();
    let mut m = manifest();
    m.admission = Some(AdmissionIdentity {
        report_id: "fixture-only".into(),
        model: m.identity.clone(),
        evaluated_through_us: 900,
        disposition: StudyDisposition::Accepted,
    });
    let request = vector(&s);
    let other = vector(&s);
    let out = AnalysisSnapshot {
        schema_version: 1,
        measurement_schema_version: INTERNAL_MEASUREMENT_SCHEMA_VERSION,
        settings: s.clone(),
        model: Some(m.identity.clone()),
        state: AnalysisState::Available,
        reason: InputReason::None,
        assessed_at_us: NOW,
        expires_at_us: NOW + 1000,
        estimate: Some(TerminalEstimate {
            center_bps: 0.,
            q10_bps: -1.,
            q50_bps: 0.,
            q90_bps: 1.,
        }),
        inputs: Some(other),
    };
    assert_eq!(
        out.validate(Some(&m), Some(&request), &s, NOW),
        Err(InputReason::MissingProvenance)
    );
}

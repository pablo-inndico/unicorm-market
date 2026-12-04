use super::rows::*;
use super::*;
use sha2::{Digest, Sha256};
pub struct TrainedCandidate {
    pub reference: Option<Arc<BaselineEstimator>>,
    pub candidate: Arc<BaselineEstimator>,
    pub sealed_at_us: UnixMicros,
}
fn digest(rows: &[&AdaptiveRow]) -> String {
    let mut h = Sha256::new();
    h.update(ADAPTIVE_POLICY_VERSION);
    for r in rows {
        for v in [r.temporal.origin_us, r.temporal.deadline_us] {
            h.update(v.to_le_bytes());
        }
        for x in r.features {
            h.update(x.to_bits().to_le_bytes());
        }
        for reference in [Some(r.temporal.origin), r.temporal.endpoint] {
            h.update([u8::from(reference.is_some())]);
            if let Some(p) = reference {
                h.update(p.midpoint.to_bits().to_le_bytes());
                for x in [
                    p.generation,
                    p.sequence,
                    p.publication_revision,
                    p.event_at_us,
                    p.received_at_us,
                    p.calculated_at_us,
                    p.published_at_us,
                    p.observed_at_us,
                ] {
                    h.update(x.to_le_bytes());
                }
            }
        }
        for text in [
            format!("{:?}", r.provenance),
            format!("{:?}", r.scopes),
            format!("{:?}", r.temporal.state),
        ] {
            h.update((text.len() as u64).to_le_bytes());
            h.update(text);
        }
    }
    ArtifactDigest(h.finalize().into()).hex()
}
fn label(r: &AdaptiveRow) -> Result<BasisPoints, InputReason> {
    if let EvaluationLabelState::Matured(y) = r.temporal.state {
        Ok(y.return_bps)
    } else {
        Err(InputReason::Warming)
    }
}
impl AdaptiveRows {
    pub fn train(
        &self,
        sequence: u64,
        clock: impl FnOnce() -> UnixMicros,
    ) -> Result<TrainedCandidate, InputReason> {
        self.train_for(sequence, true, clock)
    }
    pub(super) fn train_for(
        &self,
        sequence: u64,
        bootstrap: bool,
        clock: impl FnOnce() -> UnixMicros,
    ) -> Result<TrainedCandidate, InputReason> {
        let mut cal = self
            .rows
            .iter()
            .rev()
            .filter(|r| matches!(r.temporal.state, EvaluationLabelState::Matured(_)))
            .take(128)
            .collect::<Vec<_>>();
        cal.reverse();
        if cal.len() != 128 {
            return Err(InputReason::Warming);
        }
        let first = cal[0].temporal.origin_us;
        let mut fit = self
            .rows
            .iter()
            .rev()
            .filter(|r| {
                r.temporal.deadline_us < first
                    && matches!(r.temporal.state, EvaluationLabelState::Matured(_))
            })
            .take(128)
            .collect::<Vec<_>>();
        fit.reverse();
        if fit.len() != 128 {
            return Err(InputReason::Warming);
        }
        let samples = fit
            .iter()
            .map(|r| {
                Ok(LinearSample {
                    features: r.features,
                    outcome_bps: label(r)?,
                })
            })
            .collect::<Result<Vec<_>, InputReason>>()?;
        let native = fit_native_linear(&samples, [true; 6])?;
        let mut c1 = Vec::with_capacity(128);
        let mut b0 = Vec::with_capacity(128);
        for r in &cal {
            let y = label(r)?;
            let residual = y - native.center(r.features)?;
            if !residual.is_finite() {
                return Err(InputReason::NonFinite);
            }
            c1.push(residual);
            b0.push(y);
        }
        c1.sort_by(f64::total_cmp);
        b0.sort_by(f64::total_cmp);
        let fit_id = digest(&fit);
        let cal_id = digest(&cal);
        let sealed = clock();
        if self.clock.is_some_and(|at| sealed < at)
            || sealed <= cal.last().unwrap().temporal.deadline_us
        {
            return Err(InputReason::FutureInput);
        }
        if self.clock.is_some_and(|at| {
            sealed - at > self.settings.operation_profile().policy.decision_cadence_us
        }) {
            return Err(InputReason::Stale);
        }
        let s = self.settings();
        let build = |kind: BaselineModel,
                     residuals: Vec<BasisPoints>|
         -> Result<Arc<BaselineEstimator>, InputReason> {
            let mut a = BaselineArtifact {
                schema_version: 1,
                measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
                target_unit: v2_runtime_core::MeasurementUnit::BasisPoints,
                manifest: ModelManifest {
                    schema_version: 1,
                    identity: ModelIdentity {
                        kind,
                        version: format!("adaptive-ridge-v1-{sequence}-{kind:?}"),
                        features: FeatureSchema::for_model(kind),
                        instrument: s.pair().as_str().into(),
                        venue: s.candidate().venue,
                        market_type: s.candidate().market_type,
                        horizon_us: s.candidate().operation_horizon_us,
                    },
                    fit_through_us: fit.last().unwrap().temporal.deadline_us,
                    calibration_through_us: cal.last().unwrap().temporal.deadline_us,
                    admission: None,
                },
                fit_started_us: fit[0].temporal.origin_us,
                calibration_started_us: cal[0].temporal.origin_us,
                dataset_id: fit_id.clone(),
                fit_run_id: format!("adaptive-fixed-ridge1-{sequence}"),
                calibration_run_id: cal_id.clone(),
                valid_from_us: sealed,
                valid_until_us: sealed
                    .checked_add(
                        s.candidate()
                            .adaptive_model
                            .retention_us
                            .checked_mul(2)
                            .ok_or(InputReason::OutOfRange)?,
                    )
                    .ok_or(InputReason::OutOfRange)?,
                intercept_bps: if kind == BaselineModel::B0 {
                    0.
                } else {
                    native.intercept_bps
                },
                coefficients: if kind == BaselineModel::B0 {
                    Vec::new()
                } else {
                    native.coefficients.to_vec()
                },
                ordered_residuals_bps: residuals,
                minimum_calibration_samples: 128,
                calibrated_fit: ArtifactDigest([0; 32]),
            };
            a.calibrated_fit = baseline_fit_digest(&a).map_err(|_| InputReason::WrongModel)?;
            let prepared = prepare_shadow_baseline(a, s.clone(), sealed, ANALYSIS_TOTAL_BYTES)
                .map_err(|_| InputReason::WrongModel)?;
            Ok(Arc::new(BaselineEstimator::new(prepared)))
        };
        let reference = if bootstrap {
            Some(build(BaselineModel::B0, b0)?)
        } else {
            None
        };
        let candidate = build(BaselineModel::C1, c1)?;
        Ok(TrainedCandidate {
            reference,
            candidate,
            sealed_at_us: sealed,
        })
    }
}

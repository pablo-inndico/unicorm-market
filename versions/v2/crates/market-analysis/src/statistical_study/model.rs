use super::*;
use sha2::{Digest, Sha256};
pub struct ResearchStudyModel {
    protocol: Arc<FrozenStudyProtocol>,
    variant: StudyVariant,
    artifact: BaselineArtifact,
    identity: ModelIdentity,
    digest: ArtifactDigest,
    offsets: [f64; 3],
}
impl ResearchStudyModel {
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        self.protocol.settings()
    }
    pub fn artifact(&self) -> &BaselineArtifact {
        &self.artifact
    }
    pub fn identity(&self) -> &ModelIdentity {
        &self.identity
    }
    pub fn digest(&self) -> ArtifactDigest {
        self.digest
    }
    pub fn variant(&self) -> StudyVariant {
        self.variant
    }
    pub(super) fn predict(&self, x: [Option<f64>; 6]) -> Result<TerminalEstimate, InputReason> {
        let mut center = self.artifact.intercept_bps;
        for (b, v) in self.artifact.coefficients.iter().zip(x) {
            center += b * v.ok_or(InputReason::MissingInput)?;
        }
        let q = self.offsets.map(|e| center + e);
        if q.into_iter().chain([center]).any(|v| !v.is_finite()) {
            return Err(InputReason::NonFinite);
        }
        Ok(TerminalEstimate {
            center_bps: center,
            q10_bps: q[0],
            q50_bps: q[1],
            q90_bps: q[2],
        })
    }
}
pub(super) fn row_digest(s: &StatisticalStudy, rows: &[usize]) -> ArtifactDigest {
    let mut h = Sha256::new();
    h.update(b"study-compact-origin-v2");
    h.update(s.protocol.policy_version().as_bytes());
    h.update(s.settings().revision().to_le_bytes());
    h.update(s.settings().fingerprint().to_le_bytes());
    for &i in rows {
        let r = &s.records[i];
        let t = &s.timeline.rows()[r.timeline_index];
        for v in [
            t.origin_us,
            t.deadline_us,
            t.origin.generation,
            t.origin.sequence,
        ] {
            h.update(v.to_le_bytes());
        }
        for v in r.features {
            h.update([u8::from(v.is_some())]);
            if let Some(v) = v {
                h.update(v.to_bits().to_le_bytes());
            }
        }
        for reference in [Some(t.origin), t.endpoint] {
            h.update([u8::from(reference.is_some())]);
            if let Some(p) = reference {
                h.update(p.midpoint.to_bits().to_le_bytes());
                for v in [
                    p.generation,
                    p.sequence,
                    p.publication_revision,
                    p.event_at_us,
                    p.received_at_us,
                    p.calculated_at_us,
                    p.published_at_us,
                    p.observed_at_us,
                ] {
                    h.update(v.to_le_bytes());
                }
            }
        }
        for text in [
            format!("{:?}", t.phase),
            format!("{:?}", t.state),
            format!("{:?}", r.scopes),
            format!("{:?}", r.input_reasons),
            format!("{:?}", r.model_reasons),
        ] {
            h.update((text.len() as u64).to_le_bytes());
            h.update(text.as_bytes());
        }
        h.update(r.eligible.map(u8::from));
        for p in &r.provenance {
            h.update([u8::from(p.is_some())]);
            let Some(p) = p else {
                continue;
            };
            h.update(p.route_sha256);
            for v in [
                p.generation,
                p.sequence,
                p.publication_revision,
                p.event_at_us,
                p.received_at_us,
                p.calculated_at_us,
                p.published_at_us,
            ] {
                h.update(v.to_le_bytes());
            }
        }
    }
    ArtifactDigest(h.finalize().into())
}
pub(super) fn build_models(
    s: &StatisticalStudy,
    fit: &[usize],
    cal: &[usize],
) -> Result<Vec<ResearchStudyModel>, InputReason> {
    let fit_digest = row_digest(s, fit).hex();
    let cal_digest = row_digest(s, cal).hex();
    let mut models = Vec::with_capacity(7);
    for variant in STUDY_VARIANTS {
        let native = super::fitting::fit(s, fit, variant)?;
        let mut residuals = Vec::with_capacity(cal.len());
        for &i in cal {
            let residual = s.label(i).ok_or(InputReason::MissingInput)?
                - native.center(s.records[i].features)?;
            if !residual.is_finite() {
                return Err(InputReason::NonFinite);
            }
            residuals.push(residual);
        }
        residuals.sort_by(f64::total_cmp);
        let offsets = [1usize, 5, 9].map(|n| residuals[(residuals.len() * n).div_ceil(10) - 1]);
        let kind = variant.primary_model();
        let settings = s.settings();
        let last_fit = fit.last().ok_or(InputReason::MissingInput)?;
        let last_cal = cal.last().ok_or(InputReason::MissingInput)?;
        let first_fit = fit.first().ok_or(InputReason::MissingInput)?;
        let first_cal = cal.first().ok_or(InputReason::MissingInput)?;
        let mut artifact = BaselineArtifact {
            schema_version: 1,
            measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            target_unit: v2_runtime_core::MeasurementUnit::BasisPoints,
            manifest: ModelManifest {
                schema_version: 1,
                identity: ModelIdentity {
                    kind,
                    version: format!("study-ridge-v1-{}", variant as usize),
                    features: FeatureSchema::for_model(kind),
                    instrument: settings.pair().as_str().into(),
                    venue: settings.candidate().venue,
                    market_type: settings.candidate().market_type,
                    horizon_us: settings.candidate().operation_horizon_us,
                },
                fit_through_us: s.timeline.rows()[s.records[*last_fit].timeline_index].deadline_us,
                calibration_through_us: s.timeline.rows()[s.records[*last_cal].timeline_index]
                    .deadline_us,
                admission: None,
            },
            fit_started_us: s.timeline.rows()[s.records[*first_fit].timeline_index].origin_us,
            calibration_started_us: s.timeline.rows()[s.records[*first_cal].timeline_index]
                .origin_us,
            dataset_id: fit_digest.clone(),
            fit_run_id: format!("ridge-mean-loss-lambda1-{}", variant as usize),
            calibration_run_id: cal_digest.clone(),
            valid_from_us: s.protocol.timeline().test.start_us,
            valid_until_us: s.protocol.timeline().test.end_us,
            intercept_bps: native.intercept,
            coefficients: native.coefficients[..kind.scalar_count()].to_vec(),
            ordered_residuals_bps: residuals,
            minimum_calibration_samples: STUDY_CALIBRATION_ROWS,
            calibrated_fit: ArtifactDigest([0; 32]),
        };
        artifact.calibrated_fit =
            crate::baseline_fit_digest(&artifact).map_err(|_| InputReason::WrongModel)?;
        let (digest, identity) =
            crate::baseline_artifact_identity(&artifact).map_err(|_| InputReason::WrongModel)?;
        artifact
            .manifest
            .validate(settings, s.protocol.timeline().test.start_us)?;
        models.push(ResearchStudyModel {
            protocol: s.protocol.clone(),
            variant,
            artifact,
            identity,
            digest,
            offsets,
        });
    }
    Ok(models)
}

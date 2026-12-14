//! O(6) inference over an immutable prepared artifact; no artifact I/O or calibration.
use crate::PreparedBaseline;
use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{SharedSettingsSnapshot, UnixMicros};
#[derive(Debug)]
pub struct BaselineEstimator {
    artifact: Arc<PreparedBaseline>,
}
impl PinnedModel for BaselineEstimator {
    fn requested_bytes(&self) -> Option<usize> {
        self.artifact.requested_owned_bytes()
    }
}
impl BaselineEstimator {
    pub fn new(artifact: Arc<PreparedBaseline>) -> Self {
        Self { artifact }
    }
    pub fn artifact(&self) -> &Arc<PreparedBaseline> {
        &self.artifact
    }
}
impl EstimatorPort for BaselineEstimator {
    fn settings(&self) -> &SharedSettingsSnapshot {
        self.artifact.settings()
    }
    fn manifest(&self) -> &ModelManifest {
        self.artifact.manifest()
    }
    fn estimate(
        &self,
        input: &Arc<NativeFeatureVector>,
        at: UnixMicros,
    ) -> Result<AnalysisSnapshot, InputReason> {
        self.artifact
            .validate_at(&input.selection.input.settings, at)?;
        input.validate_for_model(&self.manifest().identity, self.settings(), at)?;
        // Fit/calibration/admission must predate the input origin, not just a later execution clock.
        self.artifact.validate_at(self.settings(), input.as_of_us)?;
        let settings_bytes = self
            .settings()
            .requested_allocation_bytes()
            .ok_or(InputReason::Capacity)?
            .saturating_add(16);
        let bytes = self
            .artifact
            .requested_owned_bytes()
            .ok_or(InputReason::Capacity)?
            .saturating_add(input.selection.requested_bytes)
            .saturating_sub(settings_bytes)
            .saturating_add(65536);
        if bytes > self.artifact.budget() {
            return Err(InputReason::Capacity);
        }
        let mut out = AnalysisSnapshot {
            schema_version: 1,
            measurement_schema_version: v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION,
            settings: self.settings().clone(),
            model: Some(self.manifest().identity.clone()),
            state: AnalysisState::Unavailable,
            reason: InputReason::NotAdmitted,
            assessed_at_us: at,
            expires_at_us: at,
            estimate: None,
            inputs: Some(input.clone()),
        };
        // Population authority is private and report-derived, never an artifact string.
        let sampled = input
            .selection
            .input
            .context
            .as_ref()
            .is_some_and(|p| p.sampled.is_some());
        if sampled != self.artifact.admits_sampled_population() {
            return Ok(out);
        }
        if !self
            .manifest()
            .admission
            .as_ref()
            .is_some_and(|a| a.disposition.allows_prediction())
        {
            return Ok(out);
        }
        let estimate = self.artifact.shadow_estimate(&input.values, at)?.terminal;
        let a = self.artifact.artifact();
        let mut expires = at
            .checked_add(self.settings().operation_profile().policy.profile_expiry_us)
            .ok_or(InputReason::OutOfRange)?
            .min(a.valid_until_us);
        let reference = input
            .selection
            .input
            .context
            .as_ref()
            .and_then(|p| p.source.as_ref())
            .ok_or(InputReason::MissingProvenance)?;
        expires = expires.min(
            reference
                .received_at_us
                .checked_add(self.settings().candidate().stale_after_us)
                .ok_or(InputReason::OutOfRange)?,
        );
        for field in &input.schema.fields {
            let source = input.selection.metrics[field.id as usize]
                .source
                .as_ref()
                .ok_or(InputReason::MissingProvenance)?;
            let budget = if matches!(
                field.id,
                BaselineMetric::ExecutedImbalance | BaselineMetric::LiquidityPairChange
            ) {
                self.settings().candidate().futures_freshness_us
            } else {
                self.settings().candidate().stale_after_us
            };
            expires = expires.min(
                source
                    .received_at_us
                    .checked_add(budget)
                    .ok_or(InputReason::OutOfRange)?,
            );
        }
        if expires <= at {
            return Err(InputReason::Stale);
        }
        out.expires_at_us = expires;
        out.state = AnalysisState::Available;
        out.reason = InputReason::None;
        out.estimate = Some(estimate);
        out.validate(Some(self.manifest()), Some(input), self.settings(), at)?;
        Ok(out)
    }
}

impl PreparedBaseline {
    /// Research-only numerical value; cannot satisfy AnalysisSnapshot admission.
    pub fn shadow_estimate(
        &self,
        values: &[FeatureScalar],
        at: u64,
    ) -> Result<ShadowEstimate, InputReason> {
        self.validate_at(self.settings(), at)?;
        if values.len() != self.artifact().coefficients.len()
            || values.iter().any(|x| !x.is_finite())
        {
            return Err(InputReason::WrongDefinition);
        }
        let a = self.artifact();
        let center =
            crate::linear_fit::ordered_native_center(a.intercept_bps, &a.coefficients, values)?;
        let q = self.offsets().map(|offset| center + offset);
        if q.iter().any(|v| !v.is_finite()) {
            return Err(InputReason::NonFinite);
        }
        Ok(ShadowEstimate {
            terminal: TerminalEstimate {
                center_bps: center,
                q10_bps: q[0],
                q50_bps: q[1],
                q90_bps: q[2],
            },
            model_digest: self.digest(),
        })
    }
}

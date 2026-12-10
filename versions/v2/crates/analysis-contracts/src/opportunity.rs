//! Checked horizon-specific terminal-return contract, not an estimator connection.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{DurationMicros, MeasurementUnit, SharedSettingsSnapshot, UnixMicros};

mod memory;
mod validation;

/// NextTick is explicitly distinguishable and unsupported by this H-time contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ForecastHorizon {
    ElapsedTime { duration_us: DurationMicros },
    NextTick,
}

/// Fixed quantile levels; nominal interval mass is NOT per-case profit probability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpportunityUncertainty {
    Unavailable,
    TerminalQ10Q50Q90,
}

#[derive(Clone, Debug)]
struct ForecastPayload {
    analysis: Arc<AnalysisSnapshot>,
    origin_at_us: UnixMicros,
    outcome_at_us: UnixMicros,
}

/// Private construction prevents unavailable publications from carrying numbers.
/// Reuse validation requires the original request and actual current owner context.
#[derive(Clone, Debug)]
pub struct OpportunitySnapshot {
    settings: SharedSettingsSnapshot,
    assessed_at_us: UnixMicros,
    reason: InputReason,
    payload: Option<ForecastPayload>,
    requested_bytes: usize,
}

impl OpportunitySnapshot {
    /// Numeric-free failure; no model, market-history lease or invented fallback.
    pub fn unavailable(c: &AnalysisReadContext, reason: InputReason) -> Result<Self, InputReason> {
        if reason == InputReason::None {
            return Err(InputReason::WrongModel);
        }
        let bytes = memory::unavailable(&c.settings).ok_or(InputReason::Capacity)?;
        if bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
            return Err(InputReason::Capacity);
        }
        Ok(Self {
            settings: c.settings.clone(),
            assessed_at_us: c.as_of_us,
            reason,
            payload: None,
            requested_bytes: bytes,
        })
    }

    /// Check an already supplied result; never call an estimator, fit or select one.
    /// A failed numerical candidate is dropped and becomes explicit Unavailable.
    pub fn from_analysis(
        source: Option<&Arc<AnalysisSnapshot>>,
        source_horizon: ForecastHorizon,
        manifest: Option<&ModelManifest>,
        original: Option<&Arc<NativeFeatureVector>>,
        c: &AnalysisReadContext,
    ) -> Result<Self, InputReason> {
        if source_horizon != Self::configured_horizon(&c.settings) {
            return Self::unavailable(c, InputReason::WrongHorizon);
        }
        let Some(source) = source else {
            return Self::unavailable(c, InputReason::MissingInput);
        };
        match validation::forecast(source, manifest, original, c) {
            Ok((origin_at_us, outcome_at_us, requested_bytes)) => Ok(Self {
                settings: c.settings.clone(),
                assessed_at_us: c.as_of_us,
                reason: InputReason::None,
                payload: Some(ForecastPayload {
                    analysis: source.clone(),
                    origin_at_us,
                    outcome_at_us,
                }),
                requested_bytes,
            }),
            Err(reason) => Self::unavailable(c, reason),
        }
    }

    pub fn validate(
        &self,
        manifest: Option<&ModelManifest>,
        original: Option<&Arc<NativeFeatureVector>>,
        c: &AnalysisReadContext,
    ) -> Result<(), InputReason> {
        if !Arc::ptr_eq(&self.settings, &c.settings) {
            return Err(InputReason::ForeignSettings);
        }
        if c.as_of_us < self.assessed_at_us {
            return Err(InputReason::FutureInput);
        }
        if self.requested_bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
            return Err(InputReason::Capacity);
        }
        if let Some(payload) = &self.payload {
            validation::forecast(&payload.analysis, manifest, original, c)?;
        }
        Ok(())
    }

    fn configured_horizon(settings: &SharedSettingsSnapshot) -> ForecastHorizon {
        ForecastHorizon::ElapsedTime {
            duration_us: settings.candidate().operation_horizon_us,
        }
    }
    pub fn schema_version(&self) -> u16 {
        1
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn horizon(&self) -> ForecastHorizon {
        Self::configured_horizon(&self.settings)
    }
    pub fn state(&self) -> AnalysisState {
        if self.payload.is_some() {
            AnalysisState::Available
        } else {
            AnalysisState::Unavailable
        }
    }
    pub fn reason(&self) -> InputReason {
        self.reason
    }
    pub fn assessed_at_us(&self) -> UnixMicros {
        self.assessed_at_us
    }
    pub fn analysis(&self) -> Option<&Arc<AnalysisSnapshot>> {
        self.payload.as_ref().map(|p| &p.analysis)
    }
    pub fn estimate(&self) -> Option<&TerminalEstimate> {
        self.analysis().and_then(|a| a.estimate.as_ref())
    }
    pub fn return_unit(&self) -> MeasurementUnit {
        MeasurementUnit::BasisPoints
    }
    pub fn uncertainty(&self) -> OpportunityUncertainty {
        if self.payload.is_some() {
            OpportunityUncertainty::TerminalQ10Q50Q90
        } else {
            OpportunityUncertainty::Unavailable
        }
    }
    pub fn nominal_coverage_bps(&self) -> Option<u64> {
        self.payload.as_ref().map(|_| 8000)
    }
    pub fn origin_at_us(&self) -> Option<UnixMicros> {
        self.payload.as_ref().map(|p| p.origin_at_us)
    }
    pub fn outcome_at_us(&self) -> Option<UnixMicros> {
        self.payload.as_ref().map(|p| p.outcome_at_us)
    }
    pub fn expires_at_us(&self) -> Option<UnixMicros> {
        self.analysis().map(|a| a.expires_at_us)
    }
    /// Requested ownership/reserve, not process RSS or another per-module pool.
    pub fn requested_bytes(&self) -> usize {
        self.requested_bytes
    }
}

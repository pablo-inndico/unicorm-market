//! Checked non-executable intent and missing payoff authority; no path estimator.
use crate::*;
use std::sync::Arc;
use v2_runtime_core::{
    BasisPoints, MeasurementUnit, PriceQuotePerBase, SharedSettingsSnapshot, UnixMicros,
};
mod reference;
mod validation;
pub const PAYOFF_POLICY_VERSION: &str = "barrier-intent-v1";
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BarrierSide {
    Long,
    Short,
}
/// Origin valuation reference ONLY. Does not specify order-trigger or fill semantics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BarrierReference {
    Midpoint,
}
/// Explicit hypothetical distances, not a prediction or an executable trade plan.
/// These are caller-selected numbers; their derivation cannot be proved here.
#[derive(Clone, Debug)]
pub struct BarrierRequest {
    pub schema_version: u16,
    pub policy_version: String,
    pub input: Arc<AnalysisInputView>,
    pub side: BarrierSide,
    pub reference: BarrierReference,
    pub target_distance_bps: BasisPoints,
    pub stop_distance_bps: BasisPoints,
    pub horizon: ForecastHorizon,
    pub expires_at_us: UnixMicros,
}
#[derive(Clone, Debug)]
pub struct BarrierIntent {
    request: Arc<BarrierRequest>,
    deadline_at_us: UnixMicros,
    assessed_at_us: UnixMicros,
    requested_bytes: usize,
}
impl BarrierIntent {
    pub fn from_request(
        request: Arc<BarrierRequest>,
        c: &AnalysisReadContext,
    ) -> Result<Self, InputReason> {
        let (deadline_at_us, requested_bytes) = validation::intent(&request, c)?;
        Ok(Self {
            request,
            deadline_at_us,
            assessed_at_us: c.as_of_us,
            requested_bytes,
        })
    }
    /// SAME original request/full Settings/current origin source and original expiry.
    pub fn validate(
        &self,
        original: &Arc<BarrierRequest>,
        c: &AnalysisReadContext,
    ) -> Result<(), InputReason> {
        if !Arc::ptr_eq(&self.request, original) {
            return Err(InputReason::MissingProvenance);
        }
        if c.as_of_us < self.assessed_at_us {
            return Err(InputReason::FutureInput);
        }
        validation::intent(&self.request, c)?;
        Ok(())
    }
    pub fn request(&self) -> &Arc<BarrierRequest> {
        &self.request
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.request.input.settings
    }
    pub fn origin_at_us(&self) -> UnixMicros {
        self.request.input.assessed_at_us
    }
    pub fn deadline_at_us(&self) -> UnixMicros {
        self.deadline_at_us
    }
    pub fn expires_at_us(&self) -> UnixMicros {
        self.request.expires_at_us
    }
    pub fn origin_midpoint(&self) -> PriceQuotePerBase {
        self.request
            .input
            .context
            .as_ref()
            .unwrap()
            .snapshot
            .fast
            .mid_price
            .unwrap()
    }
    pub fn reference_source(&self) -> &Arc<SourceStamp> {
        self.request
            .input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
    }
    pub fn distance_unit(&self) -> MeasurementUnit {
        MeasurementUnit::BasisPoints
    }
    pub fn requested_bytes(&self) -> usize {
        self.requested_bytes
    }
}
/// Closed missing-authority vocabulary. No caller-controlled Ready or positive payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PayoffBlocker {
    MissingBarrierIntent,
    MissingPathAuthority,
    TerminalRangeOnly,
    MissingExecutablePayoff,
    MissingExecutionCosts,
}
/// All three are independent: price path, executable outcome, complete costs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PayoffGates {
    pub path: PayoffBlocker,
    pub payoff: PayoffBlocker,
    pub costs: PayoffBlocker,
}
/// An immutable diagnostic report. This slice cannot construct Available payoff.
/// Accepted terminal values/model leases are never retained or promoted here.
#[derive(Clone, Debug)]
pub struct PayoffAuthoritySnapshot {
    settings: SharedSettingsSnapshot,
    intent: Option<Arc<BarrierIntent>>,
    assessed_at_us: UnixMicros,
    gates: PayoffGates,
    terminal: Option<(AnalysisState, InputReason)>,
    requested_bytes: usize,
}
impl PayoffAuthoritySnapshot {
    pub fn assess(
        intent: Option<&Arc<BarrierIntent>>,
        terminal: Option<&Arc<OpportunitySnapshot>>,
        manifest: Option<&ModelManifest>,
        original: Option<&Arc<NativeFeatureVector>>,
        c: &AnalysisReadContext,
    ) -> Result<Self, InputReason> {
        let bytes = validation::report_bytes(intent, &c.settings).ok_or(InputReason::Capacity)?;
        if bytes > c.available_bytes.min(ANALYSIS_TOTAL_BYTES) {
            return Err(InputReason::Capacity);
        }
        if let Some(i) = intent {
            i.validate(i.request(), c)?;
        }
        if let Some(o) = terminal {
            // Conservative peak: borrow validation and retained intent share ONE pool.
            if bytes.saturating_add(o.requested_bytes())
                > c.available_bytes.min(ANALYSIS_TOTAL_BYTES)
            {
                return Err(InputReason::Capacity);
            }
            o.validate(manifest, original, c)?;
            if let (Some(i), Some(a)) = (intent, o.analysis()) {
                let input = &a
                    .inputs
                    .as_ref()
                    .ok_or(InputReason::MissingInput)?
                    .selection
                    .input;
                if !Arc::ptr_eq(input, &i.request.input)
                    || o.origin_at_us() != Some(i.origin_at_us())
                    || o.horizon() != i.request.horizon
                {
                    return Err(InputReason::MissingProvenance);
                }
            }
        }
        let path = if intent.is_none() {
            PayoffBlocker::MissingBarrierIntent
        } else if terminal.is_some_and(|o| o.state() == AnalysisState::Available) {
            PayoffBlocker::TerminalRangeOnly
        } else {
            PayoffBlocker::MissingPathAuthority
        };
        Ok(Self {
            settings: c.settings.clone(),
            intent: intent.cloned(),
            assessed_at_us: c.as_of_us,
            gates: PayoffGates {
                path,
                payoff: PayoffBlocker::MissingExecutablePayoff,
                costs: PayoffBlocker::MissingExecutionCosts,
            },
            terminal: terminal.map(|o| (o.state(), o.reason())),
            requested_bytes: bytes,
        })
    }
    pub fn validate(
        &self,
        expected: Option<&Arc<BarrierIntent>>,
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
        match (&self.intent, expected) {
            (Some(i), Some(e)) if Arc::ptr_eq(i, e) => i.validate(e.request(), c),
            (None, None) => Ok(()),
            _ => Err(InputReason::MissingProvenance),
        }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn intent(&self) -> Option<&Arc<BarrierIntent>> {
        self.intent.as_ref()
    }
    pub fn schema_version(&self) -> u16 {
        1
    }
    pub fn state(&self) -> AnalysisState {
        AnalysisState::Unavailable
    }
    pub fn gates(&self) -> PayoffGates {
        self.gates
    }
    /// Assessment-time diagnostic only; not a current terminal forecast lease.
    pub fn terminal_reason(&self) -> Option<InputReason> {
        self.terminal.map(|(_, r)| r)
    }
    pub fn terminal_state(&self) -> Option<AnalysisState> {
        self.terminal.map(|(s, _)| s)
    }
    pub fn assessed_at_us(&self) -> UnixMicros {
        self.assessed_at_us
    }
    pub fn requested_bytes(&self) -> usize {
        self.requested_bytes
    }
}

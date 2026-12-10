//! Optional external display section; never an internal Settings or predictor input.
use crate::{InputReason, explanation_reason, operator_explanation::*};
use serde::{Deserialize, Serialize};
use v2_runtime_core::LatencyDistribution;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnalysisMetricsView {
    pub samples: usize,
    pub current_us: Option<u64>,
    pub p50_us: Option<u64>,
    pub p95_us: Option<u64>,
    pub p99_us: Option<u64>,
    pub max_us: Option<u64>,
    pub readiness: String,
    pub dispatch_age_us: Option<u64>,
    pub owned_bytes: usize,
    pub coalesced: u64,
    pub rejected: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learning: Option<crate::operator_adaptive::AdaptiveView>,
}
impl From<&LatencyDistribution> for AnalysisMetricsView {
    fn from(v: &LatencyDistribution) -> Self {
        Self {
            samples: v.count,
            current_us: v.current_us,
            p50_us: v.p50_us,
            p95_us: v.p95_us,
            p99_us: v.p99_us,
            max_us: v.max_us,
            readiness: v.readiness.as_str().into(),
            ..Default::default()
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalysisAssessmentView {
    pub schema_version: u16,
    pub status: String,
    pub reason: String,
    pub message: String,
    pub source_generation: u64,
    pub sequence: u64,
    pub metrics: Option<AnalysisMetricsView>,
    pub explanation: Option<ExplanationView>,
}
impl AnalysisAssessmentView {
    pub fn unavailable(status: &str, reason: InputReason, generation: u64, sequence: u64) -> Self {
        let (code, text) = explanation_reason(reason);
        Self {
            schema_version: 1,
            status: status.into(),
            reason: code.into(),
            message: text.into(),
            source_generation: generation,
            sequence,
            metrics: None,
            explanation: None,
        }
    }
}
pub(super) fn validate(
    v: &AnalysisAssessmentView,
    e: &super::AnalysisEnvelope,
) -> Result<(), String> {
    if v.schema_version != 1
        || ![
            "ADVISORY",
            "DISABLED",
            "WARMING",
            "UNAVAILABLE",
            "STALE",
            "BUDGET",
            "DEADLINE",
            "FAULT",
            "SUPERSEDED",
        ]
        .contains(&v.status.as_str())
        || v.reason.is_empty()
        || v.reason.len() > 64
        || v.message.len() > 256
        || v.message.chars().any(char::is_control)
    {
        return Err("unsupported analytical assessment".into());
    }
    if (v.status == "ADVISORY") != v.explanation.is_some() {
        return Err("mixed analytical availability".into());
    }
    if let Some(m) = &v.metrics {
        if m.learning
            .as_ref()
            .is_some_and(|learning| !learning.validate(e))
        {
            return Err("mixed or invalid model lifecycle".into());
        }
        if m.samples > 64
            || m.owned_bytes > 8 * 1024 * 1024
            || !["NO_SAMPLES", "WARMING", "READY", "CLOCK_SKEW"].contains(&m.readiness.as_str())
            || (m.samples == 0
                && [m.p50_us, m.p95_us, m.p99_us, m.max_us]
                    .into_iter()
                    .any(|x| x.is_some()))
        {
            return Err("invalid analytical telemetry".into());
        }
    }
    if let Some(x) = &v.explanation {
        validate_explanation_view(x).map_err(|r| format!("invalid explanation: {r:?}"))?;
        for row in &x.rows {
            if row.reason == "NONE"
                && let Some(s) = &row.source
                && ["CONTEXT", "LIQUIDITY"].contains(&s.owner.as_str())
                && (s.generation != v.source_generation || s.sequence > v.sequence)
            {
                return Err("assessment header disagrees with qualified canonical evidence".into());
            }
        }
        if Some(x.source_revision) != e.settings_revision
            || Some(x.source_fingerprint) != e.settings_fingerprint
            || x.assessed_at_us > e.assessed_at_us
            || x.expires_at_us.is_some_and(|t| t < e.assessed_at_us)
            || v.source_generation == 0
            || v.sequence == 0
        {
            return Err("mixed or expired analytical assessment".into());
        }
    }
    Ok(())
}

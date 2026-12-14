//! ONE external protocol for all Roadmap6 sections; never the predictor API.
use crate::operator_book::{BOOK_WIRE_MAX_BYTES, BookEdit, BookView};
use serde::{Deserialize, Serialize};
use v2_runtime_core::INTERNAL_MEASUREMENT_SCHEMA_VERSION;
mod assessment;
pub use assessment::{AnalysisAssessmentView, AnalysisMetricsView};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct AnalysisSections {
    pub book: Option<BookView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assessment: Option<AnalysisAssessmentView>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalysisEnvelope {
    pub schema_version: u16,
    pub measurement_schema_version: u32,
    pub assessed_at_us: u64,
    pub settings_revision: Option<u64>,
    pub settings_fingerprint: Option<u64>,
    pub sections: AnalysisSections,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "section", content = "edit", rename_all = "snake_case")]
pub enum AnalysisEdit {
    Book(BookEdit),
    Adaptive(crate::operator_adaptive::AdaptiveEdit),
}
pub fn encode_analysis(v: &AnalysisEnvelope) -> Result<String, String> {
    validate(v)?;
    let wire = format!(
        "ANALYSIS1|{}",
        serde_json::to_string(v).map_err(|e| e.to_string())?
    );
    if wire.len() > BOOK_WIRE_MAX_BYTES {
        return Err("analysis byte budget exceeded".into());
    }
    Ok(wire)
}
pub fn decode_analysis(s: &str) -> Result<AnalysisEnvelope, String> {
    if s.len() > BOOK_WIRE_MAX_BYTES {
        return Err("oversized analysis envelope".into());
    }
    let v = serde_json::from_str(
        s.strip_prefix("ANALYSIS1|")
            .ok_or("unsupported analysis protocol")?,
    )
    .map_err(|e| e.to_string())?;
    validate(&v)?;
    Ok(v)
}
fn validate(v: &AnalysisEnvelope) -> Result<(), String> {
    if v.schema_version != 1 || v.measurement_schema_version != INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err("unsupported analysis/measurement version".into());
    }
    if let Some(book) = &v.sections.book {
        if !crate::operator_book::valid(book)
            || book.applied_revision != v.settings_revision
            || book.applied_fingerprint != v.settings_fingerprint
            || book.assessed_at_us != v.assessed_at_us
        {
            return Err("mixed analytical publication identity".into());
        }
    }
    if let Some(assessment) = &v.sections.assessment {
        assessment::validate(assessment, v)?;
    }
    Ok(())
}

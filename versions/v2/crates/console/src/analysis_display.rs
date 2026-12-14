//! Local transport lease checks only; never derive or alter market/domain state.
use v2_analysis_contracts::analysis_channel::AnalysisAssessmentView;
#[derive(Clone)]
pub struct DisplayContext {
    pub applied_revision: Option<u64>,
    pub applied_fingerprint: Option<u64>,
    pub source_generation: u64,
    pub response_assessed_at_us: u64,
    /// Monotonic elapsed since request START, conservatively including round-trip time.
    pub request_age_us: u64,
}
pub fn display_guard(
    v: &AnalysisAssessmentView,
    revision: Option<u64>,
    fingerprint: Option<u64>,
    c: &DisplayContext,
) -> Result<(), &'static str> {
    if revision != c.applied_revision || fingerprint != c.applied_fingerprint {
        return Err("Runtime identity changed; refresh pending");
    }
    if v.source_generation != 0 && v.source_generation != c.source_generation {
        return Err("Canonical generation changed; refresh pending");
    }
    let now = c
        .response_assessed_at_us
        .checked_add(c.request_age_us)
        .ok_or("Display clock unavailable; refresh pending")?;
    if v.explanation
        .as_ref()
        .and_then(|e| e.expires_at_us)
        .is_some_and(|t| now > t)
    {
        return Err("Display expired; refresh pending");
    }
    Ok(())
}

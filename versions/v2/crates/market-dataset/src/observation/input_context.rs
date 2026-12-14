//! Optional portable recording evidence. Never a live producer or restore token.
use v2_market_observation::{FormulaId, PointInputProvenance};

mod codec;
pub(crate) mod envelope;
mod validation;
pub(crate) use validation::validate;

/// Actual result of an accepted RPI reducer application, not provider sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordedRpiOutcome {
    Applied,
    AppliedOverflow,
}

/// Actual optional owner policy and material boundary for numeric reproduction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecordedRpiContext {
    pub window_us: u64,
    pub capacity: usize,
    /// None means inherited/unprovable prefix; recording does not reset it.
    pub application_ordinal: Option<u64>,
    pub quantity_formula: FormulaId,
    pub share_formula: FormulaId,
    pub outcome: RecordedRpiOutcome,
}

/// Whether the actual owner applied a local quality input; no market contribution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordedQualityApplication {
    Applied,
    Refused,
}

/// Canonical recording clock and original input binding, separate from R1/O1
/// selected identities and outcomes. Serialized labels do not recreate a seal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecordedInputContext {
    pub recorded_at_us: u64,
    pub point: Option<PointInputProvenance>,
    pub rpi: Option<RecordedRpiContext>,
    pub quality_application: Option<RecordedQualityApplication>,
}

#[cfg(test)]
mod admission_spec;
#[cfg(test)]
mod envelope_spec;
#[cfg(test)]
mod spec;

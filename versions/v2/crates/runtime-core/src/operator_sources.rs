//! Closed external operator controls; internal consumers keep complete Settings.
use crate::{SessionState, UnixMicros};

/// Existing flags, in the stable OC1 wire and Settings F2..F8 order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ObservationSwitch {
    ExecutedTrades,
    RpiDepth,
    ReferencePrices,
    CurrentOpenInterest,
    ForcedLiquidations,
    HistoricalOpenInterest,
    OperatorAppendix,
}
impl ObservationSwitch {
    pub const ALL: [Self; 7] = [
        Self::ExecutedTrades,
        Self::RpiDepth,
        Self::ReferencePrices,
        Self::CurrentOpenInterest,
        Self::ForcedLiquidations,
        Self::HistoricalOpenInterest,
        Self::OperatorAppendix,
    ];
}

/// Versioned external presentation values, never internal module configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationControlsView {
    pub schema_version: u16,
    pub assessed_at_us: UnixMicros,
    pub session: SessionState,
    pub runtime_supported: bool,
    pub capture_enabled: bool,
    pub staged_enabled: [bool; 7],
    pub applied_schema_version: Option<u32>,
    pub applied_revision: Option<u64>,
    pub applied_fingerprint: Option<u64>,
    pub applied_enabled: Option<[bool; 7]>,
}

#[cfg(test)]
#[path = "operator_sources_spec.rs"]
mod spec;

//! Original parser clock basis, carried with the same point input; no market authority.
use crate::MarkPriceCompanion;
use v2_runtime_core::MarketEvent;
mod frame;
mod open_interest;
use frame::TimeFrame;
pub use open_interest::{ParsedOpenInterest, parse_open_interest_with_time};

/// Which timestamp the parser used, not clock accuracy or synchronization.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SourceTimeBasis {
    #[default]
    Unknown,
    Provider,
    ReceiveFallback,
}
/// Opaque original evidence bound to an exact point frame. Only parsing creates it.
/// Mutable Settings IDs are deliberately excluded; runtime checks the full snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SourceTimeEvidence {
    basis: SourceTimeBasis,
    frame: Option<TimeFrame>,
}
impl SourceTimeEvidence {
    /// Context-free compatibility cannot manufacture original provider-clock evidence.
    #[must_use]
    pub fn unknown() -> Self {
        Self::default()
    }
    fn captured(frame: TimeFrame, native: Option<u64>) -> Option<Self> {
        let (event, receive) = frame.clocks();
        let basis = match native {
            Some(value) if value == event => SourceTimeBasis::Provider,
            None if event == receive => SourceTimeBasis::ReceiveFallback,
            _ => return None,
        };
        Some(Self {
            basis,
            frame: Some(frame),
        })
    }
    /// Check the exact captured mark context, including original source generation.
    #[must_use]
    pub fn basis_for_mark(&self, context: MarkPriceCompanion) -> Option<SourceTimeBasis> {
        match self.frame {
            None => Some(SourceTimeBasis::Unknown),
            Some(frame) if frame == TimeFrame::mark(context) => Some(self.basis),
            _ => None,
        }
    }
    /// Check the actual OI frame, preserving every immutable numeric/cadence word.
    #[must_use]
    pub fn basis_for_open_interest(&self, event: &MarketEvent) -> Option<SourceTimeBasis> {
        match self.frame {
            None => Some(SourceTimeBasis::Unknown),
            Some(frame) if Some(frame) == TimeFrame::oi(event) => Some(self.basis),
            _ => None,
        }
    }
    pub(super) fn oi(event: &MarketEvent, native: Option<u64>) -> Option<Self> {
        Self::captured(TimeFrame::oi(event)?, native)
    }
}
/// Called from the original one-decode parser; reuse its already-projected frame.
pub(crate) fn capture_mark(
    context: Option<MarkPriceCompanion>,
    native: Option<u64>,
) -> Option<SourceTimeEvidence> {
    SourceTimeEvidence::captured(TimeFrame::mark(context?), native)
}
#[cfg(test)]
mod spec;

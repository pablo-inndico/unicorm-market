//! Pure continuation metadata. No constructor proves storage durability,
//! unique ownership, valid restored state, or empty private reducer state.

mod coverage;
mod fence;
mod identity;

pub use coverage::{CoveragePrecision, HistoryCoverage};
pub use fence::{ProcessingClock, ProcessingFence, ProcessingTicket};
pub use identity::{BoundaryOrigin, ContinuationInstanceId, ContinuationOwnerRole};

/// Metadata failure; callers must not stop live calculation merely because
/// continuation is unavailable. This module performs no I/O or waiting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContinuationError {
    /// Unsupported closed-vocabulary value.
    UnknownCode,
    /// Process or owner-epoch identity component is zero.
    ZeroInstanceComponent,
    /// A noninitial fence was labelled genuine initial state.
    InvalidEmptyOrigin,
    /// A turn has not completed; nested begin also invalidates its clock.
    TransitionInFlight,
    /// No pending turn matches this consumed ticket.
    UnexpectedTicket,
    /// No next ordinal can be minted without reusing an old identity.
    OrdinalExhausted,
    /// This clock cannot publish another continuation boundary.
    ClockInvalidated,
}

//! Read-only status of the measuring process, for monitoring. MEASUREMENT
//! ONLY.
//!
//! One small JSON document, replaced atomically every
//! `execution.status_period_us` in the file named by
//! `V2_FLOW_STATUS_PATH`, by a thread of its own. The decision path only
//! stores into lock-free counters or `try_lock`s a tally it never waits
//! for; a status file that cannot be written is counted and changes
//! nothing else. It is no operator-surface contract: nothing reads it back.
mod document;
mod intake;
mod live;
mod live_levels;
mod tally;
mod writer;

pub(crate) use intake::intake;
pub(crate) use live::LiveView;
pub(crate) use tally::StatusTally;
pub(crate) use writer::{Publisher, Read, Sources, StatusWriter, spawn};

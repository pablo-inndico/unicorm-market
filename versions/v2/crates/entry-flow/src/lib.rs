//! The simulation chain of the main flow. MEASUREMENT ONLY.
//!
//! One decision instant of the direction layer that names a side becomes a
//! candidate: barriers placed with volatility and the zone map, immutable
//! plan terms, the cost figures of `execution-economics`, a probability
//! from the resolved history of the fusion's own past candidates, the
//! clock control and its advantage gate, Entry Risk with every rule, and
//! the shadow execution port. Nothing here can send an order: the only
//! port that opens is the local simulation.
//!
//! The crate is pure: no I/O, no clock, no thread. Every value of a
//! decision is built once from the accepted settings and never changed.
mod activity;
mod barriers;
mod chain;
mod channel_plan;
mod conviction;
pub mod conviction_family;
mod day_memory;
mod exposure;
mod followup;
mod history;
mod ledger;
mod passive;
mod pullback;
mod record;
mod shadow_cause;
mod start;
mod structure;
mod supervisor;
mod terms;
mod utility;
mod wall;
mod walls;

pub use activity::{Activity, ActivityReading};
pub use barriers::{Barriers, MidWindow, place};
pub use chain::EntryFlow;
pub use channel_plan::{ChannelPlan, ChannelRole, channel_plan};
pub use conviction::{Conviction, ConvictionReading};
pub use conviction_family::{family, is_slow};
pub use day_memory::{DayMemory, Samples};
pub use exposure::{ChangeKind, Exposure, ExposureChange, RiskGate};
pub use followup::{Followup, Followups, MARKS_MIN, Origin};
pub use history::{History, Resolved, Source};
pub use ledger::{
    LEDGER_WINDOW_US, LedgerClose, LedgerRejection, LedgerStart, hold_policy, session,
};
pub use passive::{PassiveBook, PassiveKeys, PassiveOrder, PassiveResolved};
pub use pullback::PullbackWatch;
pub use record::{Book, Candidate, ChannelTag, FlowRecord, Instant, Resumption, Verdict};
pub use shadow_cause::{Cause, OpenTrigger, Readings};
pub use start::{StartError, start};
pub use structure::{Around, NoPlace, place_on_structure, reward_risk};
pub use supervisor::{ExitReason, ShadowClose, ShadowPosition, Supervised, Supervisor};
pub use terms::{Placement, entry_policy, plan_terms, session_terms};
pub use wall::{WallEntry, WallOutcome, WallTrigger, WallWatch};

#[cfg(test)]
mod barriers_spec;
#[cfg(test)]
mod chain_channel_spec;
#[cfg(test)]
mod chain_passive_spec;
#[cfg(test)]
mod chain_spec;
#[cfg(test)]
mod chain_structure_spec;
#[cfg(test)]
mod followup_spec;
#[cfg(test)]
mod history_spec;
#[cfg(test)]
mod ledger_spec;
#[cfg(test)]
mod start_spec;
#[cfg(test)]
mod supervisor_spec;
#[cfg(test)]
mod terms_spec;
#[cfg(test)]
mod wall_spec;

pub use utility::{
    Advantage, Assessment, ControlVerdict, EmpiricalUtility, assess, control_advantage,
};
/// The side type an `Instant` names and how a followed path ends.
pub use v2_entry_signals::{Direction, PathOutcome};

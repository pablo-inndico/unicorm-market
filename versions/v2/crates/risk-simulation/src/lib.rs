//! Deterministic Shadow simulation of the V2-7 Risk engine.
//!
//! A second, isolated test environment: no network, no ports, no data folder,
//! no real orders and no link to the runtime service. It drives complete
//! simulated trades through the cost plan, Entry Risk, the venue-resident
//! protection, the tier-0 safety table, the cost ledger and the limit ledger.
mod entry;
mod exit_policy;
mod exit_policy_outlook;
mod exit_policy_types;
mod policy;
mod prepared_offer;
mod recover;
mod report;
mod run;
mod scenario;
mod trade;
mod trade_open;
mod venue;

pub use entry::UtilitySource;
pub use exit_policy::PhantomPolicy;
pub use exit_policy_outlook::{OutlookSource, OutlookView};
pub use exit_policy_types::{
    PathSample, PathTerms, PhantomExit, PhantomResult, PolicyKind, PolicyProfile, RouteCosts,
};
pub use policy::{EntryPolicy, HoldPolicy};
pub use prepared_offer::{Admission, Offer, PreparedOffer};
pub use recover::{OpenState, RecoveryError};
pub use report::{ExitReason, TradeReport};
pub use run::{Session, run_trade};
pub use scenario::{Scenario, catalogue, reference_terms};
pub use trade::{EntryView, HORIZON_US as TRADE_HORIZON_US, OpenTrade, Opening, Tick};
pub use trade_open::vetoes;
pub use venue::{Fault, ShadowVenue};

#[path = "exit_policy_spec.rs"]
mod exit_policy_spec;
#[path = "policy_spec.rs"]
mod policy_spec;
#[path = "recover_spec.rs"]
mod recover_spec;
#[path = "run_spec.rs"]
mod run_spec;
#[path = "trade_spec.rs"]
mod trade_spec;
#[path = "utility_spec.rs"]
mod utility_spec;

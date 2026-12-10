//! Signal Shadow: V2-6 entry signals propose, the V2-7 Risk engine decides.
//!
//! A third, isolated test environment. It reads public Binance USD-M market
//! data only (depth and aggregated trades; no account, no keys, no orders),
//! turns three short-horizon signals into entry candidates, estimates their
//! first-passage probabilities from earlier candidates of the same run
//! history, and offers each candidate to the same shadow trade pipeline as
//! the probe shadow, with the net-utility rule enforced. Every candidate is
//! persisted with its signal, probabilities, size, leg liquidity, barriers,
//! planned costs, verdict and virtual outcome, traded or not.
//!
//! The probabilities are a provisional empirical estimate, not an admitted
//! V2-6 model, and the fees are illustrative: results measure the pipeline
//! and the signals' raw behaviour, never a validated edge.
mod advantage;
mod calibration;
mod candidate;
mod decide;
mod exit_follow;
mod exit_lab;
mod paths;
mod signals;
mod store;
mod store_context;
mod store_exit;
mod store_response;
mod store_settings;
mod utility;
mod warmup;

pub use advantage::{Advantage, ControlVerdict, control_advantage};
pub use calibration::Calibration;
pub use candidate::CandidateRow;
pub use decide::{Decided, MarketView, Slots, decide};
pub use exit_follow::{Followed, LabEntry, LabFees, PathTrace};
pub use exit_lab::{ExitLab, tier1_policy};
pub use paths::{PathBook, PathSpec, Resolved};
pub use signals::{Algorithm, Proposal, SignalBoard};
pub use store::CandidateStore;
pub use utility::{Assessment, EmpiricalUtility, assess};
pub use warmup::{LiveClock, StallWatch, WarmupFacts, warming};

#[path = "decide_spec.rs"]
mod decide_spec;
#[path = "exit_lab_spec.rs"]
mod exit_lab_spec;
#[path = "exit_latency_spec.rs"]
mod exit_latency_spec;
#[path = "gates_spec.rs"]
mod gates_spec;
#[path = "signals_spec.rs"]
mod signals_spec;
#[path = "store_spec.rs"]
mod store_spec;
#[path = "utility_spec.rs"]
mod utility_spec;

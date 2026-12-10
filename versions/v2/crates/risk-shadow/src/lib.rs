//! Live Shadow of the V2-7 Risk engine on real public market data.
//!
//! Reads the public Binance USD-M depth stream (no account, no keys, no
//! orders), simulates entries and exits through the same pipeline as the
//! deterministic scenarios and persists every shadow trade in its own SQLite
//! file. Entries come from a labelled test probe, not from a signal: results
//! measure the Risk and cost machinery, never an edge.
mod barriers;
mod faults;
mod open_store;
mod probe;
mod quote;
mod store;

pub use barriers::{Barriers, VolatilityBarriers};
pub use faults::InjectedFault;
pub use probe::EntryProbe;
pub use quote::{BookQuote, book_quote, copy_levels};
pub use store::{ClosedTrade, Store, Summary};

#[path = "measure_spec.rs"]
mod measure_spec;
#[path = "shadow_spec.rs"]
mod shadow_spec;

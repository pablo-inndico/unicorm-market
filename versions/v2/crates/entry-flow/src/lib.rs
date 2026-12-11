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
mod terms;

pub use terms::{entry_policy, plan_terms, session_terms};

#[cfg(test)]
mod terms_spec;

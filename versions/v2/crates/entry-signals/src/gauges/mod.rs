//! Unsigned gauges ported from V1. A gauge states how stressed, fragile or
//! excited the market is, in `[0, 1]` unless it says otherwise; it has no
//! side, so it is not directional evidence and never votes. The regime and
//! risk layers read gauges; pieces do not.
mod book_fragility;
mod derivatives_stress;
mod hawkes_proxy;
mod liquidity_resiliency;
mod market_state;
mod transition_pressure;

pub use book_fragility::{FragilityReading, book_fragility};
pub use derivatives_stress::{DerivativesReading, derivatives_stress};
pub use hawkes_proxy::HawkesProxy;
pub use liquidity_resiliency::{BookState, liquidity_resiliency};
pub use market_state::{MarketStateKind, StateAssessment, StateReading, classify_state};
pub use transition_pressure::{
    TransitionPressure, TransitionReading, TransitionTarget, transition_pressure,
};

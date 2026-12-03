use crate::{BookIdentity, Reading};

/// Band/cumulative imbalance v1; both ranges preserve their own meaning.
#[derive(Clone, Debug, PartialEq)]
pub struct BandImbalance {
    pub identity: BookIdentity,
    pub formula_version: u16,
    pub bands: Vec<Reading<v2_runtime_core::Ratio>>,
    pub cumulative: Vec<Reading<v2_runtime_core::Ratio>>,
}

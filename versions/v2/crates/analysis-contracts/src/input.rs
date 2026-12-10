use crate::BOOK_ANALYSIS_SCHEMA_VERSION;
use std::sync::Arc;
use v2_runtime_core::{BookValidity, MarketStateSnapshot, SharedSettingsSnapshot, UnixMicros};

/// Exact local failure; no implicit neutral or fallback value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnalysisError {
    UnsupportedSchema,
    ForeignSettings,
    Disabled,
    InvalidIdentity,
    FutureInput,
    Stale,
    InvalidBook,
    InvalidGrid,
    Overflow,
    Duplicate,
    OutOfOrder,
    BeforeCadence,
}

/// A source-owned immutable publication selected by the outer composition.
/// Route and publication time must come from that owner, never the TUI.
#[derive(Clone, Debug)]
pub struct BookInput {
    pub schema_version: u16,
    pub settings: SharedSettingsSnapshot,
    pub market: Arc<MarketStateSnapshot>,
    pub route: String,
    pub revision: u64,
    pub published_at_us: UnixMicros,
}

/// Borrowed causal view; never owns a second book or reduced Settings object.
#[derive(Debug)]
pub struct AdmittedBook<'a> {
    input: &'a BookInput,
    midpoint: f64,
    as_of_us: UnixMicros,
}

impl BookInput {
    /// Admit this publication against the actual applied complete Arc.
    pub fn admit<'a>(
        &'a self,
        applied: &SharedSettingsSnapshot,
        as_of_us: UnixMicros,
    ) -> Result<AdmittedBook<'a>, AnalysisError> {
        if self.schema_version != BOOK_ANALYSIS_SCHEMA_VERSION {
            return Err(AnalysisError::UnsupportedSchema);
        }
        if !Arc::ptr_eq(&self.settings, applied) {
            return Err(AnalysisError::ForeignSettings);
        }
        if !applied.candidate().book_analysis.enabled {
            return Err(AnalysisError::Disabled);
        }
        let m = &self.market;
        if m.symbol != applied.pair().as_str()
            || self.route.is_empty()
            || self.revision == 0
            || m.source_generation == 0
            || m.last_update_id == 0
        {
            return Err(AnalysisError::InvalidIdentity);
        }
        if self.published_at_us > as_of_us
            || m.last_receive_time_us > self.published_at_us
            || m.last_exchange_time_us > as_of_us
        {
            return Err(AnalysisError::FutureInput);
        }
        if as_of_us - m.last_receive_time_us > applied.candidate().stale_after_us {
            return Err(AnalysisError::Stale);
        }
        if m.validity != BookValidity::Valid
            || m.bids.is_empty()
            || m.asks.is_empty()
            || m.bids.len() != m.exact_bids.len()
            || m.asks.len() != m.exact_asks.len()
            || m.retained_bid_levels != m.bids.len()
            || m.retained_ask_levels != m.asks.len()
            || m.bids.len().max(m.asks.len()) > v2_runtime_core::CANONICAL_BOOK_LEVELS
        {
            return Err(AnalysisError::InvalidBook);
        }
        m.grid.validate().map_err(|_| AnalysisError::InvalidGrid)?;
        for (levels, exact, bids) in [
            (&m.bids, &m.exact_bids, true),
            (&m.asks, &m.exact_asks, false),
        ] {
            if exact.windows(2).any(|p| {
                if bids {
                    p[0].price <= p[1].price
                } else {
                    p[0].price >= p[1].price
                }
            }) {
                return Err(AnalysisError::InvalidBook);
            }
            for (level, exact) in levels.iter().zip(exact.iter()) {
                if exact.price.0 <= 0
                    || exact.quantity.0 <= 0
                    || !level.price.is_finite()
                    || !level.quantity.is_finite()
                    || m.grid.level(exact.price, exact.quantity) != *level
                {
                    return Err(AnalysisError::InvalidGrid);
                }
            }
        }
        if m.bids[0].price >= m.asks[0].price {
            return Err(AnalysisError::InvalidBook);
        }
        let midpoint = m.bids[0].price / 2. + m.asks[0].price / 2.;
        if !midpoint.is_finite() || midpoint <= 0. {
            return Err(AnalysisError::InvalidBook);
        }
        Ok(AdmittedBook {
            input: self,
            midpoint,
            as_of_us,
        })
    }
}

impl AdmittedBook<'_> {
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.input.settings
    }
    pub fn market(&self) -> &MarketStateSnapshot {
        &self.input.market
    }
    pub fn midpoint(&self) -> f64 {
        self.midpoint
    }
    pub fn as_of_us(&self) -> UnixMicros {
        self.as_of_us
    }
    pub fn publication(&self) -> &BookInput {
        self.input
    }
}

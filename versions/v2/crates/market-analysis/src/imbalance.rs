use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::SharedSettingsSnapshot;

/// Pure selection from the shared depth profile; no second book traversal.
pub struct BookImbalance {
    settings: SharedSettingsSnapshot,
}
impl BookImbalance {
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self { settings }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn calculate(&self, p: &DepthProfile) -> Result<BandImbalance, AnalysisError> {
        validate_profile(&self.settings, p)?;
        let mut bands = Vec::with_capacity(p.bids.len());
        let mut cumulative = Vec::with_capacity(p.bids.len());
        for (bid, ask) in p.bids.iter().zip(&p.asks) {
            bands.push(compare(bid.depth, ask.depth)?);
            cumulative.push(compare(bid.cumulative_depth, ask.cumulative_depth)?);
        }
        Ok(BandImbalance {
            identity: p.identity.clone(),
            formula_version: 1,
            bands,
            cumulative,
        })
    }
}

pub(crate) fn validate_profile(
    s: &SharedSettingsSnapshot,
    p: &DepthProfile,
) -> Result<(), AnalysisError> {
    if !Arc::ptr_eq(s, &p.identity.settings) {
        return Err(AnalysisError::ForeignSettings);
    }
    if p.schema_version != 1 || p.formula_version != 1 {
        return Err(AnalysisError::UnsupportedSchema);
    }
    let edges = &s.candidate().book_analysis.band_edges_bps;
    if p.bids.len() != edges.len() || p.asks.len() != edges.len() {
        return Err(AnalysisError::InvalidIdentity);
    }
    for side in [&p.bids, &p.asks] {
        let mut lower = 0.;
        for (band, edge) in side.iter().zip(edges) {
            if band.lower_bps != lower || band.upper_bps != *edge {
                return Err(AnalysisError::InvalidIdentity);
            }
            lower = *edge;
        }
    }
    Ok(())
}

fn compare(bid: Reading<f64>, ask: Reading<f64>) -> Result<Reading<f64>, AnalysisError> {
    match (bid, ask) {
        (Reading::Unavailable(r), _) | (_, Reading::Unavailable(r)) => Ok(Reading::Unavailable(r)),
        (Reading::Value(b), Reading::Value(a)) => {
            if !b.is_finite() || !a.is_finite() || b < 0. || a < 0. {
                return Err(AnalysisError::Overflow);
            }
            let scale = b.max(a);
            if scale == 0. {
                return Ok(Reading::Unavailable(BookReason::EmptyRegion));
            }
            Ok(Reading::Value(
                (b / scale - a / scale) / (b / scale + a / scale),
            ))
        }
    }
}

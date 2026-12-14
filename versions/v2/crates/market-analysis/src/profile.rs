use std::sync::Arc;
use v2_analysis_contracts::*;
use v2_runtime_core::{
    quote_notional, BookLevel, ExactBookLevel, PriceTicks, SharedSettingsSnapshot,
};

/// Computes distance-resolved depth once, outside canonical acceptance.
pub struct BookProfile {
    settings: SharedSettingsSnapshot,
}
impl BookProfile {
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self { settings }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn calculate(&self, frame: &AdmittedBook<'_>) -> Result<DepthProfile, AnalysisError> {
        if !Arc::ptr_eq(&self.settings, frame.settings()) {
            return Err(AnalysisError::ForeignSettings);
        }
        let edges = &self.settings.candidate().book_analysis.band_edges_bps;
        let center = i128::from(frame.market().exact_bids[0].price.0)
            + i128::from(frame.market().exact_asks[0].price.0);
        Ok(DepthProfile {
            schema_version: 1,
            formula_version: 1,
            identity: BookIdentity::from_frame(frame),
            midpoint: frame.midpoint(),
            bids: side(
                &frame.market().bids,
                &frame.market().exact_bids,
                center,
                edges,
            )?,
            asks: side(
                &frame.market().asks,
                &frame.market().exact_asks,
                center,
                edges,
            )?,
        })
    }
}

fn side(
    levels: &[BookLevel],
    exact: &[ExactBookLevel],
    center: i128,
    edges: &[f64],
) -> Result<Vec<DepthBand>, AnalysisError> {
    let mut totals = vec![0.; edges.len()];
    let mut band = 0;
    let mut structures = (0..edges.len())
        .map(|_| crate::structure::BandAccumulator::default())
        .collect::<Vec<_>>();
    for (level, exact) in levels.iter().zip(exact) {
        let distance = distance_bps(exact.price, center);
        while band < edges.len() && distance > edges[band] {
            band += 1;
        }
        if band == edges.len() {
            break;
        }
        let quote =
            quote_notional(level.price, level.quantity).map_err(|_| AnalysisError::Overflow)?;
        totals[band] += quote;
        let lower = if band == 0 { 0. } else { edges[band - 1] };
        structures[band].push(
            level,
            exact,
            quote,
            center,
            distance > lower && distance < edges[band],
        );
        if !totals[band].is_finite() {
            return Err(AnalysisError::Overflow);
        }
    }
    let support = distance_bps(
        exact.last().ok_or(AnalysisError::InvalidBook)?.price,
        center,
    );
    let mut cumulative = 0.;
    let mut lower = 0.;
    let mut result = Vec::with_capacity(edges.len());
    for ((&upper, &total), structure) in edges.iter().zip(&totals).zip(&structures) {
        cumulative += total;
        if !cumulative.is_finite() {
            return Err(AnalysisError::Overflow);
        }
        let covered = upper <= support;
        result.push(DepthBand {
            lower_bps: lower,
            upper_bps: upper,
            structure: structure.finish(total, covered),
            depth: if covered {
                Reading::Value(total)
            } else {
                Reading::Unavailable(BookReason::UnsupportedRegion)
            },
            cumulative_depth: if covered {
                Reading::Value(cumulative)
            } else {
                Reading::Unavailable(BookReason::UnsupportedRegion)
            },
        });
        lower = upper;
    }
    Ok(result)
}

// Grid ticks cancel the price unit; the shared measurement helper owns bps scaling.
pub(crate) fn distance_bps(price: PriceTicks, center: i128) -> f64 {
    let numerator = (i128::from(price.0) * 2 - center).abs();
    v2_runtime_core::ratio_to_bps(numerator as f64 / center as f64)
        .expect("finite exact-grid ratio")
}

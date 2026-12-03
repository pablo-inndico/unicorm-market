use v2_analysis_contracts::*;
use v2_runtime_core::{BookLevel, ExactBookLevel, PriceTicks, SharedSettingsSnapshot};

/// Structure owns its formulas; downstream consumers only select their results.
pub struct BookStructure {
    settings: SharedSettingsSnapshot,
}
impl BookStructure {
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self { settings }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    pub fn calculate(&self, p: &DepthProfile) -> Result<BookStructureSnapshot, AnalysisError> {
        crate::imbalance::validate_profile(&self.settings, p)?;
        Ok(BookStructureSnapshot {
            identity: p.identity.clone(),
            formula_version: 1,
            bids: p.bids.iter().map(|x| x.structure).collect(),
            asks: p.asks.iter().map(|x| x.structure).collect(),
        })
    }
}

#[derive(Default)]
pub(crate) struct BandAccumulator {
    largest: Option<LargestLevel>,
    gap: Option<InteriorGap>,
    previous: Option<(PriceTicks, f64)>,
}
impl BandAccumulator {
    pub(crate) fn push(
        &mut self,
        level: &BookLevel,
        exact: &ExactBookLevel,
        quote: f64,
        center: i128,
        interior: bool,
    ) {
        if self.largest.is_none_or(|old| quote > old.quote) {
            self.largest = Some(LargestLevel {
                price_ticks: exact.price,
                price: level.price,
                quote,
                share: 0.,
            });
        }
        if !interior {
            return;
        }
        if let Some((price, display)) = self.previous {
            let ticks = (i128::from(price.0) - i128::from(exact.price.0)).unsigned_abs();
            let gap = InteriorGap {
                inner_price: display,
                outer_price: level.price,
                spacing_bps: v2_runtime_core::ratio_to_bps((ticks * 2) as f64 / center as f64)
                    .expect("finite exact-grid spacing"),
                empty_ticks: (ticks - 1) as u64,
            };
            if self.gap.is_none_or(|old| gap.spacing_bps > old.spacing_bps) {
                self.gap = Some(gap);
            }
        }
        self.previous = Some((exact.price, level.price));
    }
    pub(crate) fn finish(&self, total: f64, covered: bool) -> BandStructure {
        if !covered {
            return BandStructure {
                largest_level: Reading::Unavailable(BookReason::UnsupportedRegion),
                interior_gap: Reading::Unavailable(BookReason::UnsupportedRegion),
            };
        }
        BandStructure {
            largest_level: self.largest.map_or(
                Reading::Unavailable(BookReason::EmptyRegion),
                |mut x| {
                    x.share = x.quote / total;
                    Reading::Value(x)
                },
            ),
            interior_gap: self.gap.map_or(
                Reading::Unavailable(BookReason::NoInteriorPair),
                Reading::Value,
            ),
        }
    }
}

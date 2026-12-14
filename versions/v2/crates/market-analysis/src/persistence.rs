use std::{collections::VecDeque, sync::Arc};
use v2_analysis_contracts::*;
use v2_runtime_core::{PriceTicks, SharedSettingsSnapshot};
#[path = "persistence_stats.rs"]
mod stats;

#[derive(Clone, Copy)]
struct Anchor {
    side: BookSide,
    price: PriceTicks,
    display: f64,
    born: u64,
    last_qualified: u64,
}
#[derive(Clone, Copy)]
struct Sample {
    at: u64,
    known: u16,
    qualified: u16,
}
/// Bounded sampled persistence; no historical book retention.
pub struct BookPersistence {
    settings: SharedSettingsSnapshot,
    anchors: [Option<Anchor>; 16],
    samples: VecDeque<Sample>,
    epoch: Option<(String, u64, v2_runtime_core::InstrumentGrid, u64)>,
    sequence: u64,
}
impl BookPersistence {
    pub(crate) fn retained_heap_bytes(&self) -> usize {
        self.samples.capacity() * std::mem::size_of::<Sample>()
            + self.epoch.as_ref().map_or(0, |x| x.0.capacity())
    }
    pub fn new(settings: SharedSettingsSnapshot) -> Self {
        Self {
            settings,
            anchors: [None; 16],
            samples: VecDeque::with_capacity(4096),
            epoch: None,
            sequence: 0,
        }
    }
    pub fn settings(&self) -> &SharedSettingsSnapshot {
        &self.settings
    }
    /// Clears temporal authority after failed input admission without replacing
    /// the full Settings allocation or allocating another history buffer.
    pub fn invalidate(&mut self) {
        self.anchors = [None; 16];
        self.samples.clear();
        self.epoch = None;
        self.sequence = 0;
    }
    pub fn update(
        &mut self,
        frame: &AdmittedBook<'_>,
        p: &DepthProfile,
    ) -> Result<PersistenceSnapshot, AnalysisError> {
        crate::imbalance::validate_profile(&self.settings, p)?;
        if !Arc::ptr_eq(&self.settings, frame.settings()) {
            return Err(AnalysisError::ForeignSettings);
        }
        if p.identity != BookIdentity::from_frame(frame) {
            return Err(AnalysisError::InvalidIdentity);
        }
        let now = frame.as_of_us();
        let policy = &self.settings.candidate().book_analysis;
        let cadence = policy.sample_cadence_us;
        let threshold = policy.concentration_min_share;
        let window = self.settings.operation_profile().policy.fast_window_us;
        if self.samples.back().is_some_and(|x| now <= x.at) {
            return Err(AnalysisError::OutOfOrder);
        }
        let epoch = (
            p.identity.route.clone(),
            p.identity.source_generation,
            p.identity.grid,
            frame.market().gap_count,
        );
        if self.epoch.as_ref() != Some(&epoch) {
            self.anchors = [None; 16];
            self.samples.clear();
            self.sequence = 0;
            self.epoch = Some(epoch);
        }
        if p.identity.sequence < self.sequence {
            return Err(AnalysisError::OutOfOrder);
        }
        if self.sequence == p.identity.sequence {
            return Err(AnalysisError::Duplicate);
        }
        if self.samples.back().is_some_and(|x| now - x.at < cadence) {
            return Err(AnalysisError::BeforeCadence);
        }
        let cutoff = now.saturating_sub(window);
        while self.samples.len() > 1 && self.samples[1].at <= cutoff {
            self.samples.pop_front();
        }
        if self.samples.len() >= 4096 {
            return Err(AnalysisError::Overflow);
        }
        for anchor in &mut self.anchors {
            if anchor.is_some_and(|a| now - a.last_qualified > window) {
                *anchor = None;
            }
        }
        let mut limited = false;
        for (side, bands) in [(BookSide::Bid, &p.bids), (BookSide::Ask, &p.asks)] {
            for band in bands {
                if let Some(c) = band
                    .structure
                    .largest_level
                    .value()
                    .filter(|c| c.share >= threshold)
                {
                    if self
                        .anchors
                        .iter()
                        .flatten()
                        .any(|a| a.side == side && a.price == c.price_ticks)
                    {
                        continue;
                    }
                    if let Some(slot) = self.anchors.iter_mut().find(|x| x.is_none()) {
                        *slot = Some(Anchor {
                            side,
                            price: c.price_ticks,
                            display: c.price,
                            born: now,
                            last_qualified: now,
                        });
                    } else {
                        limited = true;
                    }
                }
            }
        }
        let mut sample = Sample {
            at: now,
            known: 0,
            qualified: 0,
        };
        let center = i128::from(frame.market().exact_bids[0].price.0)
            + i128::from(frame.market().exact_asks[0].price.0);
        for (index, anchor) in self.anchors.iter_mut().enumerate() {
            let Some(a) = anchor else {
                continue;
            };
            let distance = crate::profile::distance_bps(a.price, center);
            let bands = if a.side == BookSide::Bid {
                &p.bids
            } else {
                &p.asks
            };
            let Some(band) = bands
                .iter()
                .find(|b| distance > b.lower_bps && distance <= b.upper_bps)
            else {
                continue;
            };
            let Some(total) = band.depth.value() else {
                continue;
            };
            sample.known |= 1 << index;
            let (levels, exact) = if a.side == BookSide::Bid {
                (&frame.market().bids, &frame.market().exact_bids)
            } else {
                (&frame.market().asks, &frame.market().exact_asks)
            };
            let quote = exact
                .iter()
                .position(|x| x.price == a.price)
                .map_or(0., |i| levels[i].price * levels[i].quantity);
            if total > 0. && quote / total >= threshold {
                sample.qualified |= 1 << index;
                a.last_qualified = now;
            }
        }
        self.samples.push_back(sample);
        self.sequence = p.identity.sequence;
        let anchors = self
            .anchors
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                a.map(|a| {
                    stats::reading(
                        a,
                        i,
                        &self.samples,
                        window,
                        cadence * 2,
                        policy.persistence_min_coverage_bps,
                    )
                })
            })
            .collect();
        Ok(PersistenceSnapshot {
            identity: p.identity.clone(),
            formula_version: 1,
            anchors,
            capacity_limited: limited,
        })
    }
}

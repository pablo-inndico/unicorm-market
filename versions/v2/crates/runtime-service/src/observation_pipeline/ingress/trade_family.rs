//! Sole-actor progress. Aggregate generation is display metadata, not a clock.
use super::{ObservationReceiver, trade_currency::TradeNamespace};
use crate::observation_pipeline::{family_state, mapper::ObservationWorkItem};
use v2_market_observation::{FamilySnapshot, ObservationAvailability as A, ObservationFamily};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Copy, Default)]
struct Progress {
    generation: u64,
    observed: u64,
    received_us: u64,
}
#[derive(Default)]
pub(super) struct TradeFamilyProgress {
    rows: [Progress; 8],
}

impl ObservationReceiver {
    pub(crate) fn apply_family_state(
        &mut self,
        families: &mut [FamilySnapshot],
        item: &ObservationWorkItem,
        settings: &SharedSettingsSnapshot,
    ) -> Option<usize> {
        if item.observation.header.family != ObservationFamily::ExecutedTrade {
            return family_state::apply_family_state(families, item, settings);
        }
        self.trade_family.apply(families, item)
    }
}
impl TradeFamilyProgress {
    fn apply(
        &mut self,
        families: &mut [FamilySnapshot],
        item: &ObservationWorkItem,
    ) -> Option<usize> {
        let h = item.observation.header;
        let key = TradeNamespace::classify(item.observation)?;
        let row = &mut self.rows[key.counter()];
        let generation = h.sample.source.source_generation;
        if generation == 0 || generation < row.generation {
            return None;
        }
        let family = &mut families[usize::from(ObservationFamily::ExecutedTrade.code() - 1)];
        let recovered =
            (generation > row.generation && row.generation > 0) || family.availability == A::Stale;
        if generation > row.generation {
            *row = Progress {
                generation,
                ..Progress::default()
            };
        }
        family.telemetry.observed_cadence_us =
            (row.received_us > 0).then(|| h.sample.receive_time_us.saturating_sub(row.received_us));
        row.received_us = h.sample.receive_time_us;
        row.observed = row.observed.saturating_add(1);
        family.generation = family.generation.max(generation);
        family.observed = self
            .rows
            .iter()
            .fold(0u64, |sum, row| sum.saturating_add(row.observed));
        family.last_sequence = h.sample.provider_sequence;
        family.last_source = Some(h.sample.source);
        family.last_receive_time_us = h.sample.receive_time_us;
        family.limitations = h.limitations.iter().collect();
        family.availability = if h.limitations.is_empty() {
            A::Authoritative
        } else {
            A::Partial
        };
        family.telemetry.recoveries = family
            .telemetry
            .recoveries
            .saturating_add(u64::from(recovered));
        Some(usize::from(ObservationFamily::ExecutedTrade.code() - 1))
    }
}
#[cfg(test)]
mod spec;

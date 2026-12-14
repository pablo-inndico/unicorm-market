//! OI-consumer mark retirement. This is not admission or live-publication authority.
use super::{OpenInterestApplyOutcome, OpenInterestOwner};
use crate::observation_pipeline::mapper::ObservationWorkItem;
use std::sync::Arc;
use v2_market_observation::{
    DataClass, MarketFamily, OBSERVATION_SCHEMA_VERSION, ObservationFamily, SourceRoute, VenueId,
};

impl OpenInterestOwner {
    /// Guard the selected mark before mutation, using this owner's full Settings.
    /// A refusal belongs to OI; independent consumers keep their existing handoff.
    pub(super) fn apply_mark_input(&mut self, item: &ObservationWorkItem, assessed_at_us: u64) {
        let header = item.observation.header;
        let sample = header.sample;
        let source = sample.source;
        if !Arc::ptr_eq(&item.settings, &self.settings)
            || header.schema_version != OBSERVATION_SCHEMA_VERSION
            || header.data_class != DataClass::ProviderAggregateSample
            || header.family != ObservationFamily::ReferencePrice
            || source.venue != VenueId::Binance
            || source.market_family != MarketFamily::UsdM
            || source.route != SourceRoute::MarkPrice
            || source.pair.as_str() != self.settings.pair().as_str()
            || source.settings_revision != self.settings.revision()
            || source.settings_fingerprint != self.settings.fingerprint()
            || source.source_generation == 0
            || sample.event_time_us > sample.receive_time_us
        {
            return;
        }
        if self.mark_floor.is_some_and(|previous| {
            let generation = previous.source.source_generation;
            source.source_generation < generation
                || (source.source_generation == generation
                    && (sample.receive_time_us <= previous.receive_time_us
                        // Mark sequences may change representation even within one provenance.
                        || sample.event_time_us <= previous.event_time_us))
        }) {
            return;
        }
        if self.reducer.apply(item.observation, assessed_at_us) == OpenInterestApplyOutcome::Applied
        {
            self.mark_floor = Some(sample);
            self.point_witness
                .mark_committed(item, &self.reducer.snapshot());
        }
    }
}

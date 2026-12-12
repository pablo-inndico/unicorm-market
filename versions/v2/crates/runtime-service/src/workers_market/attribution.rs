//! Attribution captured before the canonical restamp.
use v2_market_data_binance::{AdapterStatus, AggregateTradeCompanionDisposition};
use v2_runtime_core::{MarketEvent, SettingsSnapshot};

#[derive(Default)]
pub(super) struct FuturesCompanions {
    #[cfg(feature = "roadmap-5e")]
    pub(super) source_time: Option<v2_market_data_binance::source_time::SourceTimeEvidence>,
    pub(super) trade: Option<AggregateTradeCompanionDisposition>,
    #[cfg(feature = "roadmap-5e")]
    pub(super) liquidation:
        Option<v2_market_data_binance::liquidation::LiquidationCompanionDisposition>,
    pub(super) mark: Option<v2_market_data_binance::MarkPriceCompanion>,
    #[cfg(feature = "roadmap-5e")]
    pub(super) interest: Option<crate::market_worker_open_interest::slot::CurrentOiSourceBinding>,
    pub(super) from_transport: bool,
}

impl FuturesCompanions {
    /// Capture native eligibility before applying canonical and observation attribution.
    pub(super) fn attribute(
        &mut self,
        event: &mut MarketEvent,
        settings: &v2_runtime_core::SharedSettingsSnapshot,
        route: Option<&AdapterStatus>,
    ) -> bool {
        let direction_eligible =
            !cfg!(feature = "direction-measure") || self.belongs_to(event, settings, route);
        let source_revision = settings.revision();
        let source_fingerprint = settings.fingerprint();
        crate::market_adapter_control::stamp_provenance(event, source_revision, source_fingerprint);
        #[cfg(feature = "roadmap-5e")]
        crate::observation_pipeline::liquidation::restamp(&mut self.liquidation, settings);
        #[cfg(feature = "roadmap-5e")]
        crate::observation_pipeline::mark_transport::restamp(&mut self.mark, settings);
        #[cfg(feature = "roadmap-5e")]
        if let Some(AggregateTradeCompanionDisposition::Available(companion)) = self.trade.as_mut()
        {
            companion.source_revision = source_revision;
            companion.source_fingerprint = source_fingerprint;
        }
        direction_eligible
    }

    fn belongs_to(
        &self,
        event: &MarketEvent,
        applied: &SettingsSnapshot,
        route: Option<&AdapterStatus>,
    ) -> bool {
        let instrument = applied.pair().as_str();
        if event.instrument() != instrument {
            return false;
        }
        let matches = |revision, fingerprint| {
            revision == applied.revision() && fingerprint == applied.fingerprint()
        };
        if event
            .source_identity()
            .is_some_and(|source| !matches(source.source_revision, source.source_fingerprint))
        {
            return false;
        }
        if let Some(mark) = self.mark {
            // A mark-only canonical frame carries its native identity in the sibling.
            return mark.symbol.as_str() == instrument
                && matches(mark.source_revision, mark.source_fingerprint);
        }
        if !self.from_transport || !matches!(event, MarketEvent::AggressorTrade(_)) {
            return true;
        }
        let generation = match self.trade {
            Some(AggregateTradeCompanionDisposition::Available(c)) => {
                if c.pair.as_str() != instrument
                    || !matches(c.source_revision, c.source_fingerprint)
                {
                    return false;
                }
                c.source_generation
            }
            Some(AggregateTradeCompanionDisposition::Rejected(c)) => c.source_generation,
            _ => return false,
        };
        // The native market poll publishes route status before calling admission.
        // Detached envelopes can verify the parser identity, but have no active socket.
        generation != 0
            && route.is_none_or(|r| r.symbol == instrument && r.source_generation == generation)
    }
}

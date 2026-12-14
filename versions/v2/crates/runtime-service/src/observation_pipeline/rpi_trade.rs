use v2_market_data_binance::{
    AggregateTradeCompanion, AggregateTradeIdentityProvenance,
    FuturesMarketFamily as AdapterMarketFamily,
};
use v2_market_observation::{
    BoundedReducer, DataClass, FamilyCoverage, IdentityProvenance, LimitationCode, MarketFamily,
    MetricSnapshot, Observation, ObservationAvailability, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderSampleIdentity, RpiExecutedReducer, RpiExecutedTrade,
    RpiReducerOutcome, SourceIdentity, SourceRoute, TradeSide, VenueId,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) mod continuation;
pub(super) mod facts;
#[cfg(test)]
#[path = "rpi_trade/generation_spec.rs"]
mod generation_spec;
#[path = "rpi_trade/recording.rs"]
mod recording;

use super::{
    mapper::{ObservationWorkItem, monotonic_now_us},
    open_interest_audit::CaptureBinding,
};

pub(crate) fn map_aggregate_trade_companion(
    value: &AggregateTradeCompanion,
    settings: &SharedSettingsSnapshot,
) -> Option<ObservationWorkItem> {
    if !settings
        .candidate()
        .observation_policy
        .executed_trade_bridge
        || value.route != v2_market_data_binance::FuturesStreamRoute::Market
        || value.source_revision != settings.revision()
        || value.source_fingerprint != settings.fingerprint()
        || value.pair.as_str() != settings.candidate().pair().as_str()
    {
        return None;
    }
    let market_family = match value.market_family {
        AdapterMarketFamily::UsdM => MarketFamily::UsdM,
        AdapterMarketFamily::CoinM => MarketFamily::CoinM,
    };
    let provenance = match value.identity_provenance {
        AggregateTradeIdentityProvenance::RouteConfigured => IdentityProvenance::RouteConfigured,
        AggregateTradeIdentityProvenance::PayloadVerified => IdentityProvenance::PayloadVerified,
    };
    let source = SourceIdentity::new(
        VenueId::Binance,
        market_family,
        PairIdentity::new(value.pair.as_str()).ok()?,
        SourceRoute::FuturesPublicTrade,
        provenance,
        value.source_generation,
        value.source_revision,
        value.source_fingerprint,
    );
    let sample = ProviderSampleIdentity::new(
        source,
        value.aggregate_id,
        value.event_time_us,
        value.receive_time_us,
    )
    .ok()?;
    let limitations = [
        value
            .payload_identity_missing
            .then_some(LimitationCode::PayloadIdentityMissing),
        value
            .non_rpi_quantity
            .is_none()
            .then_some(LimitationCode::MissingNonRpiQuantity),
    ]
    .into_iter()
    .flatten();
    Some(ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                sample,
                limitations,
            ),
            ObservationPayload::ExecutedTradeRpi {
                side: if value.buyer_is_maker {
                    TradeSide::Sell
                } else {
                    TradeSide::Buy
                },
                buyer_is_maker: value.buyer_is_maker,
                price: value.price,
                total_quantity: value.total_quantity,
                non_rpi_quantity: value.non_rpi_quantity,
            },
        ),
        settings: settings.clone(),
        admitted_at_us: monotonic_now_us(),
        capture_binding: CaptureBinding::unbound(),
    })
}

pub(crate) struct RpiTradeState {
    pub(in crate::observation_pipeline) facts: facts::TradeFacts,
    settings: SharedSettingsSnapshot,
    latest_fact: Option<v2_market_observation::TypedObservation>,
    restored_currency_unknown: bool,
    recording_ordinal: Option<u64>,
    reducer: Option<RpiExecutedReducer>,
    latest: Option<[MetricSnapshot; 2]>,
    coverage: Option<FamilyCoverage>,
    generation: u64,
}

impl RpiTradeState {
    pub(crate) fn new(settings: &SharedSettingsSnapshot) -> Self {
        let policy = &settings.candidate().observation_policy;
        let capacity = policy
            .high_rate_queue_capacity
            .checked_mul(32)
            .filter(|_| policy.executed_trade_bridge);
        Self {
            facts: facts::TradeFacts::new(settings),
            settings: settings.clone(),
            latest_fact: None,
            restored_currency_unknown: false,
            recording_ordinal: Some(0),
            reducer: capacity.and_then(|capacity| {
                RpiExecutedReducer::new(
                    settings
                        .candidate()
                        .operation_profile()
                        .policy
                        .fast_window_us,
                    capacity,
                )
            }),
            latest: None,
            coverage: None,
            generation: 0,
        }
    }

    pub(crate) fn apply(&mut self, item: &ObservationWorkItem) -> Option<RpiReducerOutcome> {
        let ObservationPayload::ExecutedTradeRpi {
            total_quantity,
            non_rpi_quantity,
            ..
        } = item.observation.payload
        else {
            return None;
        };
        let source = item.observation.header.sample;
        if source.source.market_family != MarketFamily::UsdM
            || source.source.route != SourceRoute::FuturesPublicTrade
            || source.source.provenance == IdentityProvenance::CompatibilityRoute
            || !std::sync::Arc::ptr_eq(&item.settings, &self.settings)
            || source.source.settings_revision != self.settings.revision()
            || source.source.settings_fingerprint != self.settings.fingerprint()
            || source.source.pair.as_str() != self.settings.candidate().pair().as_str()
        {
            return Some(RpiReducerOutcome::RejectedInvalid);
        }
        let reducer = self.reducer.as_mut()?;
        if source.source.source_generation < self.generation {
            return Some(RpiReducerOutcome::RejectedGeneration);
        }
        if source.source.source_generation > self.generation {
            reducer.reset();
            self.generation = source.source.source_generation;
            self.latest = None;
            self.coverage = None;
            self.latest_fact = None;
            self.restored_currency_unknown = false;
            self.recording_ordinal = Some(0);
        }
        let outcome = reducer.apply(RpiExecutedTrade {
            sequence: source.provider_sequence,
            receive_time_us: source.receive_time_us,
            total_quantity,
            non_rpi_quantity,
        });
        if !matches!(
            outcome,
            RpiReducerOutcome::Applied | RpiReducerOutcome::AppliedOverflow
        ) {
            return Some(outcome);
        }
        let snapshot = reducer.snapshot();
        self.recording_ordinal = self
            .recording_ordinal
            .and_then(|value| value.checked_add(1));
        self.coverage = Some(FamilyCoverage {
            retained_samples: snapshot.retained_samples,
            complete_samples: snapshot.non_rpi_covered_samples,
        });
        self.latest = Some([snapshot.quantity, snapshot.share]);
        self.latest_fact = Some(item.observation);
        Some(outcome)
    }

    /// Eligible publication witness. A fresh row cannot certify older restored
    /// contributions; raw numeric continuation remains separately inspectable.
    pub(crate) const fn latest_fact(&self) -> Option<v2_market_observation::TypedObservation> {
        if self.restored_currency_unknown {
            None
        } else {
            self.latest_fact
        }
    }

    pub(crate) fn metrics(&self) -> &[MetricSnapshot] {
        let Some(latest) = &self.latest else {
            return &[];
        };
        latest
    }

    pub(crate) const fn coverage(&self) -> Option<FamilyCoverage> {
        self.coverage
    }

    pub(super) fn refresh_stale(&mut self, now_us: u64, stale_after_us: u64) {
        let Some(latest) = &mut self.latest else {
            return;
        };
        if now_us.saturating_sub(latest[0].observed_at_us) <= stale_after_us {
            return;
        }
        for metric in latest {
            metric.availability = ObservationAvailability::Stale;
            if !metric.limitations.contains(LimitationCode::StaleInput) {
                metric.limitations.insert(LimitationCode::StaleInput);
            }
        }
    }
}

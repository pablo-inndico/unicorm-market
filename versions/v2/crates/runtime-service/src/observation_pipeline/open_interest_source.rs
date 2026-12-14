use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationCode, MarketFamily, Observation, ObservationFamily,
    ObservationHeader, ObservationPayload, PairIdentity, ProviderSampleIdentity, SourceIdentity,
    SourceRoute, TypedObservation, VenueId,
};
use v2_runtime_core::{OpenInterestSample, SharedSettingsSnapshot, SourceVenue};

pub(super) mod current_status;
mod quality;
pub(super) mod supervisor;

pub(super) use quality::{
    map_current_open_interest_quality as map_current_quality, map_current_start_failure_quality,
    map_history_quality,
};

/// Maps only a valid post-accept current-OI companion; canonical state is untouched.
pub(super) fn map_current_open_interest(
    value: &OpenInterestSample,
    settings: &SharedSettingsSnapshot,
    generation: u64,
) -> Option<TypedObservation> {
    if generation == 0
        || value.source.venue != SourceVenue::FuturesPerpetual
        || value.source.instrument != settings.candidate().pair().as_str()
        || value.source.source_revision != settings.revision()
        || value.source.source_fingerprint != settings.fingerprint()
        || !value.open_interest_base.is_finite()
        || value.open_interest_base < 0.0
        || value.requested_cadence_us != settings.candidate().open_interest_poll_us
        || value
            .observed_cadence_us
            .is_some_and(|cadence| cadence == 0)
    {
        return None;
    }
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(&value.source.instrument).ok()?,
        SourceRoute::CurrentOpenInterest,
        IdentityProvenance::CompatibilityRoute,
        generation,
        value.source.source_revision,
        value.source.source_fingerprint,
    );
    let sample = ProviderSampleIdentity::new(
        source,
        value.source.sequence,
        value.source.event_time_us,
        value.source.receive_time_us,
    )
    .ok()?;
    Some(Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::CurrentOpenInterest,
            sample,
            [LimitationCode::ProviderUnitNotExplicit],
        ),
        ObservationPayload::CurrentOpenInterest {
            open_interest_base: value.open_interest_base,
            requested_cadence_us: value.requested_cadence_us,
            observed_cadence_us: value.observed_cadence_us,
            rate_limited: value.rate_limited,
        },
    ))
}

/// Maps one validated historical row to a dataset-only observation.
pub(super) fn map_historical_open_interest(
    value: &v2_market_data_binance::HistoricalOpenInterestRow,
    settings: &SharedSettingsSnapshot,
) -> Option<TypedObservation> {
    if value.symbol != settings.pair().as_str()
        || value.period != "5m"
        || value.source_revision != settings.revision()
        || value.source_fingerprint != settings.fingerprint()
        || value.sampler_generation == 0
        || value.request_sequence == 0
        || value.period_end_us == 0
        || value.request_started_us == 0
        || value.received_at_us < value.request_started_us
        || !value.open_interest_compatibility_base.is_finite()
        || value.open_interest_compatibility_base < 0.0
        || !value.provider_reported_value.is_finite()
        || value.provider_reported_value < 0.0
    {
        return None;
    }
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new(&value.symbol).ok()?,
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        value.sampler_generation,
        value.source_revision,
        value.source_fingerprint,
    );
    let sample = ProviderSampleIdentity::new(
        source,
        value.period_end_us,
        value.period_end_us,
        value.received_at_us,
    )
    .ok()?;
    let late_by_us = value.received_at_us.saturating_sub(value.period_end_us);
    let mut limitations = vec![
        LimitationCode::ProviderUnitNotExplicit,
        LimitationCode::DatasetOnly,
    ];
    if late_by_us > 0 {
        limitations.push(LimitationCode::LateArrival);
    }
    Some(Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            sample,
            limitations,
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: value.open_interest_compatibility_base,
            provider_reported_value: value.provider_reported_value,
            provider_value_unit: v2_market_observation::ProviderReportedValueUnit::Unspecified,
            period: v2_market_observation::HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: value.request_started_us,
            request_sequence: value.request_sequence,
            late_by_us,
        },
    ))
}

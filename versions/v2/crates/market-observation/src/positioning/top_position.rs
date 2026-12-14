//! F3 provider-reported position population, separate from both account populations.
pub mod change;
use crate::{
    DataClass, IdentityProvenance, LimitationCode, MarketFamily, ObservationFamily,
    ObservationHeader, SourceRoute, VenueId,
};
use v2_runtime_core::{DurationMicros, Fraction, Ratio, UnixMicros};

/// Requested provider period, independent of operation and context windows.
pub const TOP_TRADER_POSITION_PERIOD_US: DurationMicros = 300_000_000;

/// Reported top-trader POSITION population, never global or top-trader account counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopTraderPositionRatioDetails {
    /// Provider ratio, finite and nonnegative, with no upper bound of one.
    pub long_short_ratio: Ratio,
    /// Independent provider-reported position fraction, not a reconstructed ratio.
    pub long_position_fraction: Fraction,
    /// Independent provider-reported position fraction; no sum-to-one constraint.
    pub short_position_fraction: Fraction,
    /// Request-derived canonical duration; the response does not echo a period.
    pub period_us: DurationMicros,
    /// Provider period END, distinct from the request and receipt clocks.
    pub period_end_us: UnixMicros,
    /// Local request start in canonical microseconds.
    pub request_started_us: UnixMicros,
    /// Positive local request ordinal; this is not a native provider sequence.
    pub request_sequence: u64,
}

impl TopTraderPositionRatioDetails {
    /// Validate the provider shape without inspecting wall time or another source.
    pub fn is_valid(&self) -> bool {
        self.long_short_ratio.is_finite()
            && self.long_short_ratio >= 0.0
            && [self.long_position_fraction, self.short_position_fraction]
                .into_iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
            && self.period_us == TOP_TRADER_POSITION_PERIOD_US
            && self.period_end_us > 0
            && self.request_started_us > 0
            && self.request_sequence > 0
    }

    /// Bind clocks and origin; native provider sequence must be zero/unreported.
    pub fn matches_header(&self, header: &ObservationHeader) -> bool {
        let source = header.sample.source;
        self.is_valid()
            && header.schema_version == crate::OBSERVATION_SCHEMA_VERSION
            && header.data_class == DataClass::ProviderAggregateSample
            && header.family == ObservationFamily::TopTraderPositionRatio
            && source.venue == VenueId::Binance
            && source.market_family == MarketFamily::UsdM
            && source.route == SourceRoute::TopTraderPositionRatio
            && source.provenance == IdentityProvenance::PayloadVerified
            && source.source_generation > 0
            && source.settings_revision > 0
            && header.sample.provider_sequence == 0
            && header.sample.event_time_us == self.period_end_us
            && self.period_end_us <= header.sample.receive_time_us
            && self.request_started_us <= header.sample.receive_time_us
            && !header
                .limitations
                .contains(LimitationCode::PayloadIdentityMissing)
    }
}

/// One immutable normalized F3 sample with original clocks/provenance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopTraderPositionFact {
    pub header: ObservationHeader,
    pub details: TopTraderPositionRatioDetails,
}

#[cfg(test)]
#[path = "top_position/contract_spec.rs"]
mod contract_spec;

pub mod change_qualification;
pub mod quality;
mod quality_kind;
pub mod snapshot;
pub mod state;
/// Closed position-population input; operational quality contains no market value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TopTraderPositionInput {
    Provider(TopTraderPositionRatioDetails),
    Quality(quality::TopTraderPositionQuality),
}
impl TopTraderPositionInput {
    /// Both variants belong only to the F3 position population.
    pub const fn family(self) -> ObservationFamily {
        ObservationFamily::TopTraderPositionRatio
    }
    /// Keeps provider aggregates separate from operational-only quality metadata.
    pub const fn data_class(self) -> DataClass {
        match self {
            Self::Provider(_) => DataClass::ProviderAggregateSample,
            Self::Quality(_) => DataClass::QualityMetadata,
        }
    }
}
/// Original immutable F3 header plus population-specific input, without a secret.
pub type TopTraderPositionObservation = crate::Observation<TopTraderPositionInput>;

/// Projects a validated F3 common observation without reparsing or unit conversion.
/// Foreign families and incoherent headers are unavailable, never reinterpreted.
pub fn from_typed_observation(
    observation: crate::TypedObservation,
) -> Option<TopTraderPositionObservation> {
    let payload = match observation.payload {
        crate::ObservationPayload::TopTraderPositionRatioDetails(v)
            if v.matches_header(&observation.header) =>
        {
            TopTraderPositionInput::Provider(v)
        }
        crate::ObservationPayload::TopTraderPositionQuality(v)
            if v.matches_header(&observation.header) =>
        {
            TopTraderPositionInput::Quality(v)
        }
        _ => return None,
    };
    Some(crate::Observation::new(observation.header, payload))
}

#[cfg(test)]
#[path = "top_position/payload_spec.rs"]
mod payload_spec;

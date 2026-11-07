use serde::{Deserialize, Serialize};
use v2_market_observation::{ObservationFamily, ObservationPayload, TypedObservation};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationLossLineage {
    #[serde(default)]
    pub lineage_schema_version: u32,
    #[serde(default)]
    pub cause_code: u16,
    pub source_generation: u64,
    pub provider_sequence: u64,
    pub event_time_us: u64,
    pub receive_time_us: u64,
    #[serde(default)]
    pub historical_tuple: Option<HistoricalOpenInterestLossTuple>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoricalOpenInterestLossTuple {
    pub pair: String,
    pub period: String,
    pub period_end_us: u64,
    pub open_interest_bits: u64,
    pub provider_value_bits: u64,
    pub source_revision: u64,
    pub source_fingerprint: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum ObservationLossCause {
    IngressFull = 1,
    IngressDisconnected = 2,
    SettingsMismatch = 3,
    ChangedTuple = 4,
    TemporalRegression = 5,
    RecorderStartFailed = 6,
    RecorderUnavailable = 7,
    RecorderSaturated = 8,
}

impl ObservationLossLineage {
    #[must_use]
    pub const fn legacy(
        source_generation: u64,
        provider_sequence: u64,
        event_time_us: u64,
        receive_time_us: u64,
    ) -> Self {
        Self {
            lineage_schema_version: 0,
            cause_code: 0,
            source_generation,
            provider_sequence,
            event_time_us,
            receive_time_us,
            historical_tuple: None,
        }
    }

    #[must_use]
    pub fn from_observation(observation: TypedObservation, cause: ObservationLossCause) -> Self {
        let sample = observation.header.sample;
        let historical_tuple = match observation.payload {
            ObservationPayload::HistoricalOpenInterest {
                open_interest_compatibility_base,
                provider_reported_value,
                period,
                ..
            } => Some(HistoricalOpenInterestLossTuple {
                pair: sample.source.pair.as_str().to_owned(),
                period: match period {
                    v2_market_observation::HistoricalOpenInterestPeriod::FiveMinutes => {
                        "5m".to_owned()
                    }
                },
                period_end_us: sample.event_time_us,
                open_interest_bits: open_interest_compatibility_base.to_bits(),
                provider_value_bits: provider_reported_value.to_bits(),
                source_revision: sample.source.settings_revision,
                source_fingerprint: sample.source.settings_fingerprint,
            }),
            _ => None,
        };
        if observation.header.family == ObservationFamily::HistoricalOpenInterest
            && historical_tuple.is_none()
        {
            return Self::legacy(
                sample.source.source_generation,
                sample.provider_sequence,
                sample.event_time_us,
                sample.receive_time_us,
            );
        }
        Self {
            lineage_schema_version: 2,
            cause_code: cause as u16,
            source_generation: sample.source.source_generation,
            provider_sequence: sample.provider_sequence,
            event_time_us: sample.event_time_us,
            receive_time_us: sample.receive_time_us,
            historical_tuple,
        }
    }

    pub(crate) fn validate_for_family(&self, family: ObservationFamily) -> Result<(), String> {
        if self.lineage_schema_version == 0 {
            return (self.cause_code == 0 && self.historical_tuple.is_none())
                .then_some(())
                .ok_or_else(|| "invalid legacy observation loss lineage".to_owned());
        }
        if self.lineage_schema_version != 2 || !(1..=8).contains(&self.cause_code) {
            return Err("unsupported observation loss lineage".to_owned());
        }
        let historical = family == ObservationFamily::HistoricalOpenInterest;
        if historical != self.historical_tuple.is_some() {
            return Err("observation loss lineage family mismatch".to_owned());
        }
        if let Some(tuple) = &self.historical_tuple
            && (tuple.pair.is_empty()
                || tuple.period != "5m"
                || tuple.period_end_us == 0
                || tuple.source_revision == 0)
        {
            return Err("invalid historical observation loss tuple".to_owned());
        }
        Ok(())
    }
}

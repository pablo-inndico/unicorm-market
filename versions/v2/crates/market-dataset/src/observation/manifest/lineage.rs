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
    pub historical_tuple: Option<Box<HistoricalOpenInterestLossTuple>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_scope: Option<crate::observation::ObservationLossSource>,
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
            source_scope: None,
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
            } => Some(Box::new(HistoricalOpenInterestLossTuple {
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
            })),
            _ => None,
        };
        let source_scope = crate::observation::ObservationLossSource::from_observation(observation);
        if observation.header.family == ObservationFamily::HistoricalOpenInterest
            && historical_tuple.is_none()
            && source_scope.is_none_or(|s| s.kind != crate::observation::RecordedInputKind::Quality)
        {
            return Self::legacy(
                sample.source.source_generation,
                sample.provider_sequence,
                sample.event_time_us,
                sample.receive_time_us,
            );
        }
        Self {
            lineage_schema_version: if source_scope.is_some() { 3 } else { 2 },
            cause_code: cause as u16,
            source_generation: sample.source.source_generation,
            provider_sequence: sample.provider_sequence,
            event_time_us: sample.event_time_us,
            receive_time_us: sample.receive_time_us,
            historical_tuple,
            source_scope,
        }
    }

    /// Attach actual source metadata without relabeling original loss counters.
    #[must_use]
    pub fn with_source_scope(mut self, source: crate::observation::ObservationLossSource) -> Self {
        self.lineage_schema_version = 3;
        self.source_scope = Some(source);
        self
    }

    pub(crate) fn validate_for_family(&self, family: ObservationFamily) -> Result<(), String> {
        if self.lineage_schema_version == 0 {
            return (self.cause_code == 0
                && self.historical_tuple.is_none()
                && self.source_scope.is_none())
            .then_some(())
            .ok_or_else(|| "invalid legacy observation loss lineage".to_owned());
        }
        match (self.lineage_schema_version, self.source_scope) {
            (2, None) if (1..=8).contains(&self.cause_code) => {}
            (3, Some(scope))
                if self.cause_code <= 8
                    && scope.valid_for(family)
                    && scope.source.source_generation == self.source_generation => {}
            _ => return Err("unsupported observation loss lineage".to_owned()),
        }
        let historical = family == ObservationFamily::HistoricalOpenInterest;
        if (!historical && self.historical_tuple.is_some())
            || (historical
                && self.cause_code != 0
                && self.historical_tuple.is_none()
                && self
                    .source_scope
                    .is_none_or(|s| s.kind != crate::observation::RecordedInputKind::Quality))
        {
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
        if let (Some(tuple), Some(scope)) = (&self.historical_tuple, self.source_scope)
            && (tuple.pair != scope.source.pair.as_str()
                || tuple.period_end_us != self.event_time_us
                || tuple.source_revision != scope.source.settings_revision
                || tuple.source_fingerprint != scope.source.settings_fingerprint)
        {
            return Err("historical observation loss source mismatch".to_owned());
        }
        Ok(())
    }
}

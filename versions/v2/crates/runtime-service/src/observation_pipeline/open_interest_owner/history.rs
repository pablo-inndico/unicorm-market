use std::collections::VecDeque;

pub(super) mod continuation;

use v2_market_dataset::{
    BaseCaptureRunId, HistoricalOpenInterestDisposition, HistoricalOpenInterestDispositionKind,
};
use v2_market_observation::{
    HistoricalOpenInterestPeriod, ObservationPayload, PairIdentity, TypedObservation,
};

const RETAINED_TUPLES: usize = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct HistoricalTuple {
    pair: PairIdentity,
    period: HistoricalOpenInterestPeriod,
    period_end_us: u64,
    open_interest_bits: u64,
    provider_value_bits: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HistoricalClassification {
    Candidate(HistoricalTuple),
    ExactDuplicate,
    ChangedTuple,
    TemporalRegression,
    SettingsMismatch,
}

#[derive(Default)]
pub(super) struct HistoricalTupleLedger {
    capture: Option<BaseCaptureRunId>,
    retained: VecDeque<HistoricalTuple>,
    greatest_period_end_us: u64,
}

impl HistoricalTupleLedger {
    pub(super) fn classify(
        &mut self,
        observation: TypedObservation,
        expected_revision: u64,
        expected_fingerprint: u64,
        capture: Option<&BaseCaptureRunId>,
    ) -> HistoricalClassification {
        self.bind(capture);
        let sample = observation.header.sample;
        if sample.source.settings_revision != expected_revision
            || sample.source.settings_fingerprint != expected_fingerprint
        {
            return HistoricalClassification::SettingsMismatch;
        }
        let ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base,
            provider_reported_value,
            period,
            ..
        } = observation.payload
        else {
            return HistoricalClassification::SettingsMismatch;
        };
        let candidate = HistoricalTuple {
            pair: sample.source.pair,
            period,
            period_end_us: sample.event_time_us,
            open_interest_bits: open_interest_compatibility_base.to_bits(),
            provider_value_bits: provider_reported_value.to_bits(),
        };
        if let Some(previous) = self.retained.iter().find(|previous| {
            previous.pair == candidate.pair
                && previous.period == candidate.period
                && previous.period_end_us == candidate.period_end_us
        }) {
            return if *previous == candidate {
                HistoricalClassification::ExactDuplicate
            } else {
                HistoricalClassification::ChangedTuple
            };
        }
        if candidate.period_end_us < self.greatest_period_end_us {
            HistoricalClassification::TemporalRegression
        } else {
            HistoricalClassification::Candidate(candidate)
        }
    }

    pub(super) fn commit(&mut self, tuple: HistoricalTuple) {
        if self.capture.is_none() {
            return;
        }
        if self.retained.len() == RETAINED_TUPLES {
            self.retained.pop_front();
        }
        self.greatest_period_end_us = self.greatest_period_end_us.max(tuple.period_end_us);
        self.retained.push_back(tuple);
    }

    fn bind(&mut self, capture: Option<&BaseCaptureRunId>) {
        if self.capture.as_ref() == capture {
            return;
        }
        self.capture = capture.cloned();
        self.retained.clear();
        self.greatest_period_end_us = 0;
    }
}

pub(super) fn disposition(
    observation: TypedObservation,
    kind: HistoricalOpenInterestDispositionKind,
) -> Option<HistoricalOpenInterestDisposition> {
    let sample = observation.header.sample;
    let ObservationPayload::HistoricalOpenInterest {
        open_interest_compatibility_base,
        provider_reported_value,
        period,
        request_sequence,
        ..
    } = observation.payload
    else {
        return None;
    };
    Some(HistoricalOpenInterestDisposition {
        schema_version: 1,
        kind_code: kind as u16,
        pair: sample.source.pair.as_str().to_owned(),
        period: match period {
            HistoricalOpenInterestPeriod::FiveMinutes => "5m".to_owned(),
        },
        period_end_us: sample.event_time_us,
        open_interest_bits: open_interest_compatibility_base.to_bits(),
        provider_value_bits: provider_reported_value.to_bits(),
        source_generation: sample.source.source_generation,
        request_sequence,
        source_revision: sample.source.settings_revision,
        source_fingerprint: sample.source.settings_fingerprint,
        receive_time_us: sample.receive_time_us,
    })
}

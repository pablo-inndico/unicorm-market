use v2_runtime_core::{BaseQuantity, MeasurementUnit, QuoteAmount, Ratio, UnixMicros};

use crate::{
    FormulaId, LimitationCode, LimitationSet, MetricId, MetricIdentity, ObservationAvailability,
    ObservationFamily, ObservationPayload, ProviderSampleIdentity, SourceRoute, TypedObservation,
};

use super::{
    CurrentOpenInterestQuality, CurrentOpenInterestView, HistoricalOpenInterestDatasetStatus,
    OpenInterestApplyOutcome, OpenInterestMetricInputs, OpenInterestObservationSnapshot,
    OpenInterestPolicy,
    contract::{OPEN_INTEREST_SNAPSHOT_SCHEMA_VERSION, same_source_context, unavailable_metric},
};

/// O(1) state owner for current OI and its two descriptive metrics.
pub struct OpenInterestReducer {
    pub(super) policy: OpenInterestPolicy,
    pub(super) current: Option<CurrentOpenInterestView>,
    pub(super) mark: Option<(ProviderSampleIdentity, f64)>,
    pub(super) snapshot: OpenInterestObservationSnapshot,
}

impl OpenInterestReducer {
    pub fn new(policy: OpenInterestPolicy) -> Result<Self, crate::IdentityError> {
        if policy.freshness_us == 0 || policy.max_join_skew_us == 0 || policy.metric_window_us == 0
        {
            return Err(crate::IdentityError::ZeroWindow);
        }
        let relative = MetricIdentity::new(
            MetricId::OpenInterestChange,
            FormulaId::OpenInterestChangeV1,
            MeasurementUnit::Ratio,
            policy.metric_window_us,
        )?;
        let marked = MetricIdentity::new(
            MetricId::OpenInterestMarkedQuoteAmount,
            FormulaId::OpenInterestMarkedQuoteAmountV1,
            MeasurementUnit::QuoteAmount,
            policy.metric_window_us,
        )?;
        Ok(Self {
            policy,
            current: None,
            mark: None,
            snapshot: OpenInterestObservationSnapshot {
                schema_version: OPEN_INTEREST_SNAPSHOT_SCHEMA_VERSION,
                current: None,
                current_quality: CurrentOpenInterestQuality::unavailable(),
                relative_change: unavailable_metric(relative, ObservationAvailability::Warming, []),
                relative_inputs: None,
                marked_quote_amount: unavailable_metric(
                    marked,
                    ObservationAvailability::Warming,
                    [LimitationCode::MissingReferencePrice],
                ),
                marked_inputs: None,
                history: HistoricalOpenInterestDatasetStatus::disabled(),
            },
        })
    }

    #[must_use]
    pub const fn snapshot(&self) -> OpenInterestObservationSnapshot {
        self.snapshot
    }

    pub fn set_history_status(&mut self, status: HistoricalOpenInterestDatasetStatus) {
        self.snapshot.history = status;
    }

    pub fn set_current_quality(&mut self, quality: CurrentOpenInterestQuality) {
        self.snapshot.current_quality = quality;
    }

    pub fn refresh(&mut self, assessed_at_us: UnixMicros) {
        if let Some(current) = self.current
            && assessed_at_us.saturating_sub(current.identity.receive_time_us)
                > self.policy.freshness_us
        {
            self.snapshot.relative_change.availability = ObservationAvailability::Stale;
            self.snapshot
                .relative_change
                .limitations
                .insert(LimitationCode::StaleInput);
        }
        self.update_marked(assessed_at_us);
    }

    pub fn apply(
        &mut self,
        observation: TypedObservation,
        assessed_at_us: UnixMicros,
    ) -> OpenInterestApplyOutcome {
        match observation.payload {
            ObservationPayload::CurrentOpenInterest {
                open_interest_base,
                requested_cadence_us,
                observed_cadence_us,
                rate_limited,
            } => self.apply_current(
                observation,
                open_interest_base,
                requested_cadence_us,
                observed_cadence_us,
                rate_limited,
                assessed_at_us,
            ),
            ObservationPayload::ReferencePrice { mark_price, .. } => {
                self.apply_mark(observation, mark_price, assessed_at_us)
            }
            _ => OpenInterestApplyOutcome::Ignored,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_current(
        &mut self,
        observation: TypedObservation,
        value: BaseQuantity,
        requested_cadence_us: u64,
        observed_cadence_us: Option<u64>,
        rate_limited: bool,
        assessed_at_us: u64,
    ) -> OpenInterestApplyOutcome {
        let header = observation.header;
        let sample = header.sample;
        if header.family != ObservationFamily::CurrentOpenInterest
            || sample.source.route != SourceRoute::CurrentOpenInterest
            || sample.receive_time_us > assessed_at_us
        {
            return OpenInterestApplyOutcome::RejectedIdentity;
        }
        if !value.is_finite()
            || value < 0.0
            || requested_cadence_us == 0
            || observed_cadence_us.is_some_and(|cadence| cadence == 0)
        {
            return OpenInterestApplyOutcome::RejectedValue;
        }
        let next = CurrentOpenInterestView {
            identity: sample,
            open_interest_base: value,
            requested_cadence_us,
            observed_cadence_us,
            rate_limited,
            limitations: header.limitations,
        };
        let Some(previous) = self.current else {
            self.store_first(next, assessed_at_us);
            return OpenInterestApplyOutcome::Applied;
        };
        if !same_source_context(previous.identity, sample) {
            return OpenInterestApplyOutcome::RejectedIdentity;
        }
        let previous_generation = previous.identity.source.source_generation;
        let next_generation = sample.source.source_generation;
        if next_generation < previous_generation {
            return OpenInterestApplyOutcome::RejectedGeneration;
        }
        if next_generation > previous_generation {
            self.store_first(next, assessed_at_us);
            return OpenInterestApplyOutcome::ResetGeneration;
        }
        if sample.provider_sequence <= previous.identity.provider_sequence
            || sample.receive_time_us <= previous.identity.receive_time_us
        {
            return OpenInterestApplyOutcome::RejectedOrder;
        }
        self.current = Some(next);
        self.snapshot.current = Some(next);
        self.update_relative(previous, next);
        self.update_marked(assessed_at_us);
        OpenInterestApplyOutcome::Applied
    }

    fn apply_mark(
        &mut self,
        observation: TypedObservation,
        price: f64,
        assessed_at_us: u64,
    ) -> OpenInterestApplyOutcome {
        let sample = observation.header.sample;
        if observation.header.family != ObservationFamily::ReferencePrice
            || sample.source.route != SourceRoute::MarkPrice
            || sample.receive_time_us > assessed_at_us
            || !price.is_finite()
            || price <= 0.0
        {
            return OpenInterestApplyOutcome::RejectedValue;
        }
        if self.mark.is_some_and(|(previous, _)| {
            previous.source == sample.source
                && (sample.provider_sequence <= previous.provider_sequence
                    || sample.receive_time_us <= previous.receive_time_us)
        }) {
            return OpenInterestApplyOutcome::RejectedOrder;
        }
        self.mark = Some((sample, price));
        self.update_marked(assessed_at_us);
        OpenInterestApplyOutcome::Applied
    }

    fn store_first(&mut self, next: CurrentOpenInterestView, assessed_at_us: u64) {
        self.current = Some(next);
        self.snapshot.current = Some(next);
        self.snapshot.relative_change.value = None;
        self.snapshot.relative_change.observed_at_us = next.identity.receive_time_us;
        self.snapshot.relative_change.availability = ObservationAvailability::Warming;
        self.snapshot.relative_change.limitations = LimitationSet::default();
        self.snapshot.relative_inputs = None;
        self.update_marked(assessed_at_us);
    }

    fn update_relative(
        &mut self,
        previous: CurrentOpenInterestView,
        current: CurrentOpenInterestView,
    ) {
        let metric = &mut self.snapshot.relative_change;
        metric.observed_at_us = current.identity.receive_time_us;
        self.snapshot.relative_inputs = Some(OpenInterestMetricInputs {
            current: current.identity,
            previous: Some(previous.identity),
            mark: None,
        });
        if previous.open_interest_base == 0.0 {
            metric.value = None;
            metric.availability = ObservationAvailability::Unavailable;
            metric.limitations = LimitationSet::from_codes([LimitationCode::ZeroDenominator]);
            return;
        }
        let value = (current.open_interest_base - previous.open_interest_base)
            / previous.open_interest_base;
        if !value.is_finite() || value < -1.0 {
            metric.value = None;
            metric.availability = ObservationAvailability::Unavailable;
            metric.limitations = LimitationSet::from_codes([LimitationCode::ArithmeticOverflow]);
            return;
        }
        metric.value = Some(value as Ratio);
        metric.availability = ObservationAvailability::Authoritative;
        metric.limitations = current.limitations;
    }

    fn update_marked(&mut self, assessed_at_us: u64) {
        let metric = &mut self.snapshot.marked_quote_amount;
        let Some(current) = self.current else {
            return;
        };
        metric.observed_at_us = assessed_at_us;
        let Some((mark, price)) = self.mark else {
            metric.value = None;
            metric.availability = ObservationAvailability::Warming;
            metric.limitations = LimitationSet::from_codes([LimitationCode::MissingReferencePrice]);
            self.snapshot.marked_inputs = None;
            return;
        };
        let compatible = same_source_context(current.identity, mark);
        let fresh = assessed_at_us.saturating_sub(current.identity.receive_time_us)
            <= self.policy.freshness_us
            && assessed_at_us.saturating_sub(mark.receive_time_us) <= self.policy.freshness_us;
        let skew = current.identity.event_time_us.abs_diff(mark.event_time_us);
        if !compatible || !fresh || skew > self.policy.max_join_skew_us {
            metric.value = None;
            metric.availability = if fresh {
                ObservationAvailability::Unavailable
            } else {
                ObservationAvailability::Stale
            };
            metric.limitations = LimitationSet::from_codes([if fresh {
                LimitationCode::ExcessiveJoinSkew
            } else {
                LimitationCode::StaleInput
            }]);
            self.snapshot.marked_inputs = None;
            return;
        }
        let value: QuoteAmount = current.open_interest_base * price;
        if !value.is_finite() || value < 0.0 {
            metric.value = None;
            metric.availability = ObservationAvailability::Unavailable;
            metric.limitations = LimitationSet::from_codes([LimitationCode::ArithmeticOverflow]);
            return;
        }
        metric.value = Some(value);
        metric.availability = ObservationAvailability::Authoritative;
        metric.limitations = current.limitations;
        self.snapshot.marked_inputs = Some(OpenInterestMetricInputs {
            current: current.identity,
            previous: None,
            mark: Some(mark),
        });
    }
}

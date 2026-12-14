use v2_market_observation::{MetricSnapshot, ObservationPayload};
use v2_runtime_core::MeasurementUnit;

pub(super) fn payload_values_are_valid(payload: ObservationPayload) -> bool {
    match payload {
        ObservationPayload::TopTraderPositionRatioDetails(v) => v.is_valid(),
        ObservationPayload::TopTraderPositionQuality(v) => v.is_valid(),
        ObservationPayload::TopTraderAccountRatioDetails(v) => v.is_valid(),
        ObservationPayload::TopTraderAccountQuality(v) => v.is_valid(),
        ObservationPayload::GlobalAccountQuality(value) => value.is_valid(),
        ObservationPayload::GlobalAccountRatioDetails(value) => value.is_valid(),
        ObservationPayload::ForcedLiquidationDetails(value) => value.is_valid(),
        ObservationPayload::LiquidationAssessment { ordinal } => ordinal > 0,
        ObservationPayload::ExecutedTrade {
            price,
            total_quantity,
            ..
        } => positive(price) && non_negative(total_quantity),
        ObservationPayload::ExecutedTradeRpi {
            price,
            total_quantity,
            non_rpi_quantity,
            ..
        } => {
            positive(price)
                && non_negative(total_quantity)
                && non_rpi_quantity
                    .is_none_or(|value| non_negative(value) && value <= total_quantity)
        }
        ObservationPayload::ReferencePrice {
            mark_price,
            index_price,
            estimated_settle_price,
            ..
        } => {
            positive(mark_price)
                && index_price.is_none_or(positive)
                && estimated_settle_price.is_none_or(positive)
        }
        ObservationPayload::CurrentOpenInterest {
            open_interest_base,
            requested_cadence_us,
            observed_cadence_us,
            ..
        } => {
            non_negative(open_interest_base)
                && requested_cadence_us > 0
                && observed_cadence_us.is_none_or(|value| value > 0)
        }
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base,
            provider_reported_value,
            request_started_us,
            request_sequence,
            ..
        } => {
            non_negative(open_interest_compatibility_base)
                && non_negative(provider_reported_value)
                && request_started_us > 0
                && request_sequence > 0
        }
        ObservationPayload::ForcedLiquidation {
            price,
            original_quantity,
            filled_quantity,
            ..
        } => {
            positive(price)
                && positive(original_quantity)
                && non_negative(filled_quantity)
                && filled_quantity <= original_quantity
        }
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap,
            adjusted_rate_floor,
            funding_interval_hours,
        } => {
            adjusted_rate_cap.is_finite()
                && adjusted_rate_floor.is_finite()
                && adjusted_rate_cap >= adjusted_rate_floor
                && funding_interval_hours > 0
        }
        ObservationPayload::ProviderBasis {
            index_price,
            futures_price,
            absolute_basis,
            basis_rate,
            annualized_basis_rate,
            provider_period_revision,
            record_kind,
            is_new_value,
            ..
        } => {
            let revision_is_valid = match record_kind {
                v2_market_observation::ProviderBasisRecordKind::ValueRevision => {
                    provider_period_revision.is_some_and(|value| value > 0) && is_new_value
                }
                v2_market_observation::ProviderBasisRecordKind::SameValueConfirmation => {
                    provider_period_revision.is_some_and(|value| value > 0) && !is_new_value
                }
                v2_market_observation::ProviderBasisRecordKind::OutsideRetentionAudit => {
                    provider_period_revision.is_none() && !is_new_value
                }
            };
            positive(index_price)
                && positive(futures_price)
                && absolute_basis.is_finite()
                && basis_rate.is_finite()
                && annualized_basis_rate.is_none_or(f64::is_finite)
                && revision_is_valid
        }
        ObservationPayload::ReferenceCheckpoint { timer_us } => timer_us > 0,
        ObservationPayload::ReferenceSourceQuality(value) => value.is_semantically_valid(),
        ObservationPayload::OpenInterestSourceQuality(value) => value.is_semantically_valid(),
    }
}

pub(super) fn metric_values_are_valid(metrics: &[MetricSnapshot]) -> bool {
    metrics.iter().all(|metric| {
        metric.value.is_none_or(|value| match metric.identity.unit {
            MeasurementUnit::Fraction => (0.0..=1.0).contains(&value),
            MeasurementUnit::BaseQuantity => non_negative(value),
            _ => value.is_finite(),
        })
    })
}

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn non_negative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

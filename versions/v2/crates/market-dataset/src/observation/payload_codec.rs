use v2_market_observation::{
    BasisContractType, LimitationSet, ObservationFamily, ObservationPayload, ProviderBasisPeriod,
    ProviderBasisRecordKind, ProviderSampleIdentity, ReferenceSourceQuality, SampledSourceReason,
    SampledSourceState, TradeSide,
};

use super::cursor::RecordCursor;
mod reference_legacy;
use reference_legacy::{decode_provider_basis, decode_source_quality};
mod global_account;
mod global_account_quality;
mod liquidation;
mod liquidation_assessment;
mod top_account;
mod top_account_quality;
mod top_position;
mod top_position_quality;

pub(super) fn encode_payload(output: &mut Vec<u8>, payload: ObservationPayload) {
    match payload {
        ObservationPayload::TopTraderPositionRatioDetails(v) => top_position::encode(output, v),
        ObservationPayload::TopTraderPositionQuality(v) => top_position_quality::encode(output, v),
        ObservationPayload::TopTraderAccountRatioDetails(v) => top_account::encode(output, v),
        ObservationPayload::TopTraderAccountQuality(v) => top_account_quality::encode(output, v),
        ObservationPayload::GlobalAccountQuality(value) => {
            global_account_quality::encode(output, value)
        }
        ObservationPayload::GlobalAccountRatioDetails(value) => {
            global_account::encode(output, value)
        }
        ObservationPayload::LiquidationAssessment { ordinal } => {
            liquidation_assessment::encode(output, ordinal)
        }
        ObservationPayload::ForcedLiquidationDetails(value) => liquidation::encode(output, value),
        ObservationPayload::ExecutedTrade {
            side,
            price,
            total_quantity,
        } => {
            output.extend([1, side_code(side)]);
            push_f64(output, price);
            push_f64(output, total_quantity);
        }
        ObservationPayload::ExecutedTradeRpi {
            side,
            buyer_is_maker,
            price,
            total_quantity,
            non_rpi_quantity,
        } => {
            output.extend([5, side_code(side), u8::from(buyer_is_maker)]);
            push_f64(output, price);
            push_f64(output, total_quantity);
            push_option_f64(output, non_rpi_quantity);
        }
        ObservationPayload::ReferencePrice {
            mark_price,
            index_price,
            estimated_settle_price,
            funding_rate,
            next_funding_time_us,
        } => {
            output.push(2);
            push_f64(output, mark_price);
            push_option_f64(output, index_price);
            push_option_f64(output, estimated_settle_price);
            push_option_f64(output, funding_rate);
            push_option_u64(output, next_funding_time_us);
        }
        ObservationPayload::CurrentOpenInterest {
            open_interest_base,
            requested_cadence_us,
            observed_cadence_us,
            rate_limited,
        } => {
            output.push(3);
            push_f64(output, open_interest_base);
            push_u64(output, requested_cadence_us);
            push_option_u64(output, observed_cadence_us);
            output.push(u8::from(rate_limited));
        }
        value @ ObservationPayload::HistoricalOpenInterest { .. } => {
            super::open_interest_payload_codec::encode(output, value)
        }
        ObservationPayload::ForcedLiquidation {
            side,
            price,
            original_quantity,
            filled_quantity,
            partial_coverage,
        } => {
            output.extend([4, side_code(side)]);
            push_f64(output, price);
            push_f64(output, original_quantity);
            push_f64(output, filled_quantity);
            output.push(u8::from(partial_coverage));
        }
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap,
            adjusted_rate_floor,
            funding_interval_hours,
        } => {
            output.push(6);
            push_f64(output, adjusted_rate_cap);
            push_f64(output, adjusted_rate_floor);
            push_u32(output, funding_interval_hours);
        }
        ObservationPayload::ProviderBasis {
            contract_type,
            period,
            period_start_us,
            index_price,
            futures_price,
            absolute_basis,
            basis_rate,
            annualized_basis_rate,
            provider_period_revision,
            record_kind,
            is_new_value,
            closed_at_confirmation,
        } => {
            output.extend([7, 1, contract_type.code(), period.code()]);
            push_u64(output, period_start_us);
            for value in [index_price, futures_price, absolute_basis, basis_rate] {
                push_f64(output, value);
            }
            push_option_f64(output, annualized_basis_rate);
            push_option_u64(output, provider_period_revision);
            output.extend([
                record_kind.code(),
                u8::from(is_new_value),
                u8::from(closed_at_confirmation),
            ]);
        }
        ObservationPayload::ReferenceCheckpoint { timer_us } => {
            output.push(8);
            push_u64(output, timer_us);
        }
        ObservationPayload::ReferenceSourceQuality(value) => {
            output.extend([9, 1, value.state.code(), value.reason.code()]);
            for field in [
                value.requests,
                value.provider_weight,
                value.rate_limits,
                u64::try_from(value.queue_depth).unwrap_or(u64::MAX),
                u64::try_from(value.queue_high_water).unwrap_or(u64::MAX),
                value.dropped_outputs,
                value.backoff_us,
            ] {
                push_u64(output, field);
            }
        }
        value @ ObservationPayload::OpenInterestSourceQuality(_) => {
            super::open_interest_payload_codec::encode(output, value)
        }
    }
}

pub(super) fn decode_payload(
    cursor: &mut RecordCursor<'_>,
    family: ObservationFamily,
    identity: ProviderSampleIdentity,
    limitations: LimitationSet,
) -> Result<ObservationPayload, String> {
    match cursor.u8()? {
        18 => top_position::decode(cursor).map(ObservationPayload::TopTraderPositionRatioDetails),
        19 => {
            top_position_quality::decode(cursor).map(ObservationPayload::TopTraderPositionQuality)
        }
        16 => top_account::decode(cursor).map(ObservationPayload::TopTraderAccountRatioDetails),
        17 => top_account_quality::decode(cursor).map(ObservationPayload::TopTraderAccountQuality),
        15 => global_account_quality::decode(cursor).map(ObservationPayload::GlobalAccountQuality),
        14 => global_account::decode(cursor).map(ObservationPayload::GlobalAccountRatioDetails),
        12 => liquidation::decode(cursor).map(ObservationPayload::ForcedLiquidationDetails),
        13 => liquidation_assessment::decode(cursor),
        1 => Ok(ObservationPayload::ExecutedTrade {
            side: cursor.side()?,
            price: cursor.f64()?,
            total_quantity: cursor.f64()?,
        }),
        2 => Ok(ObservationPayload::ReferencePrice {
            mark_price: cursor.f64()?,
            index_price: cursor.option_f64()?,
            estimated_settle_price: cursor.option_f64()?,
            funding_rate: cursor.option_f64()?,
            next_funding_time_us: cursor.option_u64()?,
        }),
        3 => Ok(ObservationPayload::CurrentOpenInterest {
            open_interest_base: cursor.f64()?,
            requested_cadence_us: cursor.u64()?,
            observed_cadence_us: cursor.option_u64()?,
            rate_limited: cursor.boolean()?,
        }),
        4 => Ok(ObservationPayload::ForcedLiquidation {
            side: cursor.side()?,
            price: cursor.f64()?,
            original_quantity: cursor.f64()?,
            filled_quantity: cursor.f64()?,
            partial_coverage: cursor.boolean()?,
        }),
        5 => Ok(ObservationPayload::ExecutedTradeRpi {
            side: cursor.side()?,
            buyer_is_maker: cursor.boolean()?,
            price: cursor.f64()?,
            total_quantity: cursor.f64()?,
            non_rpi_quantity: cursor.option_f64()?,
        }),
        6 => Ok(ObservationPayload::FundingPolicy {
            adjusted_rate_cap: cursor.f64()?,
            adjusted_rate_floor: cursor.f64()?,
            funding_interval_hours: cursor.u32()?,
        }),
        7 => decode_provider_basis(cursor),
        8 => Ok(ObservationPayload::ReferenceCheckpoint {
            timer_us: cursor.u64()?,
        }),
        9 => decode_source_quality(cursor, family, identity, limitations),
        code @ (10 | 11) => {
            super::open_interest_payload_codec::decode(code, cursor, family, identity, limitations)
        }
        _ => Err("unknown observation payload code".to_owned()),
    }
}

fn side_code(side: TradeSide) -> u8 {
    match side {
        TradeSide::Buy => 1,
        TradeSide::Sell => 2,
    }
}

fn code_error(error: v2_market_observation::IdentityError) -> String {
    format!("invalid observation identity: {error:?}")
}

fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend(value.to_le_bytes());
}

fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}

fn push_f64(output: &mut Vec<u8>, value: f64) {
    output.extend(value.to_bits().to_le_bytes());
}

fn push_option_u64(output: &mut Vec<u8>, value: Option<u64>) {
    output.push(u8::from(value.is_some()));
    push_u64(output, value.unwrap_or_default());
}

fn push_option_f64(output: &mut Vec<u8>, value: Option<f64>) {
    output.push(u8::from(value.is_some()));
    push_f64(output, value.unwrap_or_default());
}

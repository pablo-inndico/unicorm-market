//! Mechanically retained legacy reference decoders, without F2 semantics.
use super::*;

pub(super) fn decode_source_quality(
    cursor: &mut RecordCursor<'_>,
    family: ObservationFamily,
    identity: ProviderSampleIdentity,
    limitations: LimitationSet,
) -> Result<ObservationPayload, String> {
    if cursor.u8()? != 1 {
        return Err("unsupported source-quality payload schema".to_owned());
    }
    Ok(ObservationPayload::ReferenceSourceQuality(
        ReferenceSourceQuality {
            family,
            identity,
            state: SampledSourceState::from_code(cursor.u8()?).map_err(code_error)?,
            reason: SampledSourceReason::from_code(cursor.u8()?).map_err(code_error)?,
            requests: cursor.u64()?,
            provider_weight: cursor.u64()?,
            rate_limits: cursor.u64()?,
            queue_depth: usize::try_from(cursor.u64()?)
                .map_err(|_| "source-quality queue depth overflows usize")?,
            queue_high_water: usize::try_from(cursor.u64()?)
                .map_err(|_| "source-quality queue high-water overflows usize")?,
            dropped_outputs: cursor.u64()?,
            backoff_us: cursor.u64()?,
            limitations,
        },
    ))
}

pub(super) fn decode_provider_basis(
    cursor: &mut RecordCursor<'_>,
) -> Result<ObservationPayload, String> {
    if cursor.u8()? != 1 {
        return Err("unsupported provider-basis payload schema".to_owned());
    }
    Ok(ObservationPayload::ProviderBasis {
        contract_type: BasisContractType::from_code(cursor.u8()?).map_err(code_error)?,
        period: ProviderBasisPeriod::from_code(cursor.u8()?).map_err(code_error)?,
        period_start_us: cursor.u64()?,
        index_price: cursor.f64()?,
        futures_price: cursor.f64()?,
        absolute_basis: cursor.f64()?,
        basis_rate: cursor.f64()?,
        annualized_basis_rate: cursor.option_f64()?,
        provider_period_revision: cursor.option_u64()?,
        record_kind: ProviderBasisRecordKind::from_code(cursor.u8()?).map_err(code_error)?,
        is_new_value: cursor.boolean()?,
        closed_at_confirmation: cursor.boolean()?,
    })
}

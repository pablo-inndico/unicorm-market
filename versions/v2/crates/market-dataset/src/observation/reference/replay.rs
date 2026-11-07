use v2_market_observation::{
    DivergencePolicy, IdentityError, ObservationPayload, ProviderBasisPeriodError,
    ProviderBasisPolicy, ProviderBasisSample, ReferenceFact, ReferenceFactBatch,
    ReferenceObservationReducer, ReferenceObservationSnapshot, ReferenceStateError,
};

use super::{ReferenceRecordContext, ReferenceRecordContext as Context};
use crate::observation::ObservationRecord;

/// First causal row whose persisted reference context cannot be reproduced.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceReplayError {
    pub first_divergent_input: String,
    pub reason: String,
}

pub fn replay_reference_records(
    records: &[ObservationRecord],
) -> Result<Option<ReferenceObservationSnapshot>, ReferenceReplayError> {
    let Some(first) = records.first() else {
        return Ok(None);
    };
    let first_context = context(first, 0)?;
    let source = first.observation.header.sample.source;
    let divergence_policy = DivergencePolicy::new(
        first_context.stale_after_us,
        first_context.max_cross_source_skew_us,
    )
    .map_err(|error| {
        replay_error(
            0,
            first,
            format!(
                "invalid divergence policy: {}",
                identity_error_reason(error)
            ),
        )
    })?;
    let provider_policy = ProviderBasisPolicy::new(
        first_context.stale_after_us,
        first_context.max_cross_source_skew_us,
    )
    .map_err(|error| {
        replay_error(
            0,
            first,
            format!("invalid provider policy: {}", period_error_reason(error)),
        )
    })?;
    let mut reducer = ReferenceObservationReducer::new(
        source.settings_revision,
        source.settings_fingerprint,
        source.pair,
        divergence_policy,
        provider_policy,
    );
    let mut ordered = records.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|record| {
        record
            .reference
            .as_deref()
            .map_or(u64::MAX, |context| context.admission.admission_ordinal)
    });
    let mut last_published_at = 0;
    for (index, record) in ordered.into_iter().enumerate() {
        let context = context(record, index)?;
        if context.stale_after_us != first_context.stale_after_us
            || context.max_cross_source_skew_us != first_context.max_cross_source_skew_us
        {
            return Err(replay_error(
                index,
                record,
                "reference policy changed inside one replay".to_owned(),
            ));
        }
        replay_persisted_timer(&mut reducer, context, index, record)?;
        apply_record(&mut reducer, record, context).map_err(|reason| {
            replay_error(
                index,
                record,
                format!("reference reducer rejected row: {reason}"),
            )
        })?;
        let snapshot = reducer.snapshot(context.admission.admission_time_us);
        let expected = Context::from_snapshot(
            context.admission,
            context.stale_after_us,
            context.max_cross_source_skew_us,
            &snapshot,
        );
        if expected != context {
            return Err(replay_error(
                index,
                record,
                "persisted reference context diverges from causal replay".to_owned(),
            ));
        }
        last_published_at = context.admission.admission_time_us;
    }
    Ok(Some(reducer.snapshot(last_published_at)))
}

fn replay_persisted_timer(
    reducer: &mut ReferenceObservationReducer,
    context: ReferenceRecordContext,
    index: usize,
    record: &ObservationRecord,
) -> Result<(), ReferenceReplayError> {
    if matches!(
        record.observation.payload,
        ObservationPayload::ReferenceCheckpoint { .. }
    ) {
        return Ok(());
    }
    let timer_us = context.boundary.map(|boundary| boundary.period_end_us);
    let Some(timer_us) = timer_us else {
        return Ok(());
    };
    if timer_us > context.admission.admission_time_us {
        return Err(replay_error(
            index,
            record,
            "persisted checkpoint is after its admission".to_owned(),
        ));
    }
    reducer.on_timer(timer_us).map_err(|error| {
        replay_error(
            index,
            record,
            format!(
                "persisted timer rejected during replay: {}",
                reference_error_reason(error)
            ),
        )
    })
}

fn apply_record(
    reducer: &mut ReferenceObservationReducer,
    record: &ObservationRecord,
    context: ReferenceRecordContext,
) -> Result<(), String> {
    let observation = record.observation;
    if let ObservationPayload::ReferenceCheckpoint { timer_us } = observation.payload {
        return match reducer.accept_timer(timer_us, context.admission) {
            Ok(true) => Ok(()),
            Ok(false) => Err("timer checkpoint did not create persisted state".to_owned()),
            Err(error) => Err(reference_error_reason(error).to_owned()),
        };
    }
    if let ObservationPayload::ReferenceSourceQuality(quality) = observation.payload {
        return reducer
            .accept_source_quality(quality, context.admission)
            .map_err(|error| reference_error_reason(error).to_owned());
    }
    if let ObservationPayload::ProviderBasis {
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
    } = observation.payload
    {
        return reducer
            .accept_fact(
                ReferenceFact::ProviderBasis(ProviderBasisSample {
                    identity: observation.header.sample,
                    contract_type,
                    period,
                    period_start_us,
                    index_price,
                    futures_price,
                    absolute_basis,
                    basis_rate,
                    annualized_basis_rate,
                    admission: context.admission,
                    provider_period_revision,
                    record_kind,
                    is_new_value,
                    closed_at_confirmation,
                    limitations: observation.header.limitations,
                }),
                context.admission,
            )
            .map_err(|error| reference_error_reason(error).to_owned());
    }
    let batch = ReferenceFactBatch::from_observation(&observation)
        .ok_or_else(|| "observation is not a replayable reference fact".to_owned())?;
    reducer
        .accept_batch(&batch, context.admission)
        .map_err(|error| reference_error_reason(error).to_owned())
}

const fn identity_error_reason(error: IdentityError) -> &'static str {
    match error {
        IdentityError::UnknownCode => "unknown identity code",
        IdentityError::InvalidPair => "invalid pair",
        IdentityError::NonCausalTime => "non-causal time",
        IdentityError::ZeroWindow => "zero window",
    }
}

const fn reference_error_reason(error: ReferenceStateError) -> &'static str {
    match error {
        ReferenceStateError::SettingsMismatch => "settings mismatch",
        ReferenceStateError::NonCausal => "non-causal reference input",
        ReferenceStateError::InvalidFact => "invalid reference fact",
        ReferenceStateError::Period(error) => period_error_reason(error),
    }
}

const fn period_error_reason(error: ProviderBasisPeriodError) -> &'static str {
    match error {
        ProviderBasisPeriodError::InvalidIdentity => "invalid provider-period identity",
        ProviderBasisPeriodError::InvalidValue => "invalid provider-period value",
        ProviderBasisPeriodError::NonCausal => "non-causal provider-period input",
        ProviderBasisPeriodError::ArithmeticOverflow => "provider-period arithmetic overflow",
        ProviderBasisPeriodError::PersistedRecordMismatch => "persisted provider-period mismatch",
    }
}

fn context(
    record: &ObservationRecord,
    index: usize,
) -> Result<ReferenceRecordContext, ReferenceReplayError> {
    record.reference.as_deref().copied().ok_or_else(|| {
        replay_error(
            index,
            record,
            "reference row is missing its R1 context".to_owned(),
        )
    })
}

fn replay_error(index: usize, record: &ObservationRecord, reason: String) -> ReferenceReplayError {
    let header = record.observation.header;
    ReferenceReplayError {
        first_divergent_input: format!(
            "reference/row-{index}/family-{:02}/generation-{}/sequence-{}",
            header.family.code(),
            header.sample.source.source_generation,
            header.sample.provider_sequence,
        ),
        reason,
    }
}

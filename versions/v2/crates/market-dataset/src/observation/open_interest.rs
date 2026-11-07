use v2_market_observation::{
    IdentityProvenance, MarketFamily, MetricSnapshot, ObservationPayload, OpenInterestApplyOutcome,
    OpenInterestMetricInputs, PairIdentity, ProviderSampleIdentity, SourceIdentity, SourceRoute,
    VenueId,
};

use super::cursor::RecordCursor;

mod admission;
mod disposition;
pub(crate) mod replay;
pub use disposition::{
    HistoricalDispositionAdmission, HistoricalOpenInterestDisposition,
    HistoricalOpenInterestDispositionKind,
};
pub use replay::{
    OpenInterestReplayError, replay_open_interest_records, replay_open_interest_records_at,
};

const TRAILER_TAG: [u8; 2] = *b"O1";
const TRAILER_SCHEMA: u16 = 1;

/// Exact causal inputs and reducer decision attached to one current-OI row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OpenInterestRecordContext {
    pub outcome: OpenInterestApplyOutcome,
    pub freshness_us: u64,
    pub max_join_skew_us: u64,
    pub metric_window_us: u64,
    pub relative_inputs: Option<OpenInterestMetricInputs>,
    pub marked_inputs: Option<OpenInterestMetricInputs>,
}

pub(super) fn payload_requires_context(payload: ObservationPayload) -> bool {
    matches!(
        payload,
        ObservationPayload::CurrentOpenInterest { .. }
            | ObservationPayload::HistoricalOpenInterest { .. }
            | ObservationPayload::OpenInterestSourceQuality(_)
    )
}

pub(super) fn encode_context(
    output: &mut Vec<u8>,
    context: Option<OpenInterestRecordContext>,
) -> Result<(), String> {
    let Some(context) = context else {
        return Ok(());
    };
    if context.freshness_us == 0 || context.max_join_skew_us == 0 || context.metric_window_us == 0 {
        return Err("invalid open-interest context policy".to_owned());
    }
    let mut body = Vec::with_capacity(256);
    push_u16(&mut body, TRAILER_SCHEMA);
    body.push(outcome_code(context.outcome));
    for value in [
        context.freshness_us,
        context.max_join_skew_us,
        context.metric_window_us,
    ] {
        push_u64(&mut body, value);
    }
    encode_inputs(&mut body, context.relative_inputs)?;
    encode_inputs(&mut body, context.marked_inputs)?;
    output.extend(TRAILER_TAG);
    push_u32(
        output,
        u32::try_from(body.len()).map_err(|_| "open-interest context too large")?,
    );
    output.extend(body);
    Ok(())
}

pub(super) fn decode_context(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<OpenInterestRecordContext>, String> {
    if cursor.remaining() == 0 {
        return Ok(None);
    }
    if cursor.take(2)? != TRAILER_TAG {
        return Err("unknown open-interest trailer".to_owned());
    }
    let length = cursor.u32()? as usize;
    let mut body = RecordCursor::new(cursor.take(length)?);
    if body.u16()? != TRAILER_SCHEMA {
        return Err("unsupported open-interest trailer schema".to_owned());
    }
    let context = OpenInterestRecordContext {
        outcome: decode_outcome(body.u8()?)?,
        freshness_us: body.u64()?,
        max_join_skew_us: body.u64()?,
        metric_window_us: body.u64()?,
        relative_inputs: decode_inputs(&mut body)?,
        marked_inputs: decode_inputs(&mut body)?,
    };
    if body.remaining() != 0
        || context.freshness_us == 0
        || context.max_join_skew_us == 0
        || context.metric_window_us == 0
    {
        return Err("invalid open-interest trailer".to_owned());
    }
    Ok(Some(context))
}

pub(super) fn context_is_valid(
    payload: ObservationPayload,
    sample: ProviderSampleIdentity,
    metrics: &[MetricSnapshot],
    context: Option<OpenInterestRecordContext>,
) -> bool {
    if !payload_requires_context(payload) {
        return context.is_none();
    }
    let Some(context) = context else {
        return matches!(payload, ObservationPayload::CurrentOpenInterest { .. })
            && metrics.is_empty();
    };
    if !matches!(payload, ObservationPayload::CurrentOpenInterest { .. }) {
        return metrics.is_empty()
            && context.outcome == OpenInterestApplyOutcome::Ignored
            && context.relative_inputs.is_none()
            && context.marked_inputs.is_none();
    }
    if metrics
        .iter()
        .any(|metric| metric.identity.window_us != context.metric_window_us)
    {
        return false;
    }
    inputs_are_valid(context.relative_inputs, sample, false)
        && inputs_are_valid(context.marked_inputs, sample, true)
}

fn inputs_are_valid(
    inputs: Option<OpenInterestMetricInputs>,
    current: ProviderSampleIdentity,
    marked: bool,
) -> bool {
    let Some(inputs) = inputs else {
        return true;
    };
    if inputs.current != current {
        return false;
    }
    let previous_valid = inputs.previous.is_none_or(|previous| {
        previous.source == current.source
            && previous.provider_sequence < current.provider_sequence
            && previous.receive_time_us < current.receive_time_us
    });
    let mark_valid = inputs.mark.is_none_or(|mark| {
        mark.source.venue == current.source.venue
            && mark.source.market_family == current.source.market_family
            && mark.source.pair == current.source.pair
            && mark.source.settings_revision == current.source.settings_revision
            && mark.source.settings_fingerprint == current.source.settings_fingerprint
            && mark.source.route == SourceRoute::MarkPrice
            && mark.receive_time_us <= current.receive_time_us
    });
    previous_valid
        && mark_valid
        && if marked {
            inputs.previous.is_none() && inputs.mark.is_some()
        } else {
            inputs.previous.is_some() && inputs.mark.is_none()
        }
}

fn encode_inputs(
    output: &mut Vec<u8>,
    value: Option<OpenInterestMetricInputs>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        encode_identity(output, value.current)?;
        encode_optional_identity(output, value.previous)?;
        encode_optional_identity(output, value.mark)?;
    }
    Ok(())
}

fn decode_inputs(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<OpenInterestMetricInputs>, String> {
    if !cursor.boolean()? {
        return Ok(None);
    }
    Ok(Some(OpenInterestMetricInputs {
        current: decode_identity(cursor)?,
        previous: decode_optional_identity(cursor)?,
        mark: decode_optional_identity(cursor)?,
    }))
}

fn encode_optional_identity(
    output: &mut Vec<u8>,
    value: Option<ProviderSampleIdentity>,
) -> Result<(), String> {
    output.push(u8::from(value.is_some()));
    if let Some(value) = value {
        encode_identity(output, value)?;
    }
    Ok(())
}

fn decode_optional_identity(
    cursor: &mut RecordCursor<'_>,
) -> Result<Option<ProviderSampleIdentity>, String> {
    cursor
        .boolean()?
        .then(|| decode_identity(cursor))
        .transpose()
}

fn encode_identity(output: &mut Vec<u8>, value: ProviderSampleIdentity) -> Result<(), String> {
    let source = value.source;
    for code in [
        source.venue.code(),
        source.market_family.code(),
        source.route.code(),
        source.provenance.code(),
    ] {
        push_u16(output, code);
    }
    let pair = source.pair.as_str().as_bytes();
    output.push(u8::try_from(pair.len()).map_err(|_| "open-interest pair too long")?);
    output.extend(pair);
    for value in [
        source.source_generation,
        source.settings_revision,
        source.settings_fingerprint,
        value.provider_sequence,
        value.event_time_us,
        value.receive_time_us,
    ] {
        push_u64(output, value);
    }
    Ok(())
}

fn decode_identity(cursor: &mut RecordCursor<'_>) -> Result<ProviderSampleIdentity, String> {
    let venue = VenueId::from_code(cursor.u16()?).map_err(code_error)?;
    let market_family = MarketFamily::from_code(cursor.u16()?).map_err(code_error)?;
    let route = SourceRoute::from_code(cursor.u16()?).map_err(code_error)?;
    let provenance = IdentityProvenance::from_code(cursor.u16()?).map_err(code_error)?;
    let pair = PairIdentity::new(cursor.text()?).map_err(code_error)?;
    let source = SourceIdentity::new(
        venue,
        market_family,
        pair,
        route,
        provenance,
        cursor.u64()?,
        cursor.u64()?,
        cursor.u64()?,
    );
    ProviderSampleIdentity::new(source, cursor.u64()?, cursor.u64()?, cursor.u64()?)
        .map_err(code_error)
}

fn outcome_code(value: OpenInterestApplyOutcome) -> u8 {
    match value {
        OpenInterestApplyOutcome::Applied => 1,
        OpenInterestApplyOutcome::ResetGeneration => 2,
        OpenInterestApplyOutcome::RejectedIdentity => 3,
        OpenInterestApplyOutcome::RejectedOrder => 4,
        OpenInterestApplyOutcome::RejectedGeneration => 5,
        OpenInterestApplyOutcome::RejectedValue => 6,
        OpenInterestApplyOutcome::Ignored => 7,
    }
}

fn decode_outcome(value: u8) -> Result<OpenInterestApplyOutcome, String> {
    match value {
        1 => Ok(OpenInterestApplyOutcome::Applied),
        2 => Ok(OpenInterestApplyOutcome::ResetGeneration),
        3 => Ok(OpenInterestApplyOutcome::RejectedIdentity),
        4 => Ok(OpenInterestApplyOutcome::RejectedOrder),
        5 => Ok(OpenInterestApplyOutcome::RejectedGeneration),
        6 => Ok(OpenInterestApplyOutcome::RejectedValue),
        7 => Ok(OpenInterestApplyOutcome::Ignored),
        _ => Err("unknown open-interest reducer outcome".to_owned()),
    }
}

fn code_error(error: v2_market_observation::IdentityError) -> String {
    format!("invalid open-interest identity: {error:?}")
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend(value.to_le_bytes());
}
fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend(value.to_le_bytes());
}
fn push_u64(output: &mut Vec<u8>, value: u64) {
    output.extend(value.to_le_bytes());
}

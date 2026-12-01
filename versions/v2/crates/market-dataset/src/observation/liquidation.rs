//! Optional source-owned liquidation evidence; not a reconstructed state authority.
use super::ObservationRecord;
use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationCode as L, MarketFamily, ObservationPayload,
    SourceRoute, VenueId, liquidation::LiquidationWindowView,
};
pub(super) mod codec;
mod replay;
mod replay_file;
pub use replay_file::replay_liquidation_family;
mod view_codec;
pub use replay::{LiquidationReplay, LiquidationReplayError, replay_liquidation_records};

/// External source-quality read observed by the runtime, not inferred from market facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiquidationQualityRead {
    Healthy,
    Contended,
    Poisoned,
    Absent,
}
impl LiquidationQualityRead {
    pub const fn code(self) -> u8 {
        match self {
            Self::Healthy => 1,
            Self::Contended => 2,
            Self::Poisoned => 3,
            Self::Absent => 4,
        }
    }
    pub fn from_code(code: u8) -> Result<Self, String> {
        match code {
            1 => Ok(Self::Healthy),
            2 => Ok(Self::Contended),
            3 => Ok(Self::Poisoned),
            4 => Ok(Self::Absent),
            _ => Err("unknown liquidation quality read".into()),
        }
    }
}
/// Exact external quality inputs; affected times never create market contributions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiquidationQualityInputs {
    pub read: LiquidationQualityRead,
    pub loss_generation: u64,
    pub loss_receive_time_us: u64,
    pub opaque_generation: u64,
    pub missing_input_at_us: u64,
    pub invalid_input_at_us: u64,
}
/// One ordered assessment and saved output for independent semantic comparison.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidationRecordContext {
    pub ordinal: u64,
    pub pre_input_assessed_at_us: u64,
    pub refresh_at_us: u64,
    pub owner_generation: u64,
    pub quality: LiquidationQualityInputs,
    pub result: LiquidationWindowView,
}
pub(super) fn is_payload(payload: ObservationPayload) -> bool {
    matches!(
        payload,
        ObservationPayload::ForcedLiquidation { .. }
            | ObservationPayload::ForcedLiquidationDetails(_)
            | ObservationPayload::LiquidationAssessment { .. }
    )
}
pub(super) fn record_is_valid(row: &ObservationRecord) -> bool {
    let marker = matches!(
        row.observation.payload,
        ObservationPayload::LiquidationAssessment { .. }
    );
    let Some(ctx) = row.liquidation.as_deref() else {
        return !marker;
    };
    let h = row.observation.header;
    let source = h.sample.source;
    if !is_payload(row.observation.payload)
        || !row.metrics.is_empty()
        || row.reference.is_some()
        || row.open_interest.is_some()
        || !context_shape_valid(ctx)
        || !view_codec::known(h.limitations)
        || h.schema_version != v2_market_observation::OBSERVATION_SCHEMA_VERSION
        || source.venue != VenueId::Binance
        || source.market_family != MarketFamily::UsdM
        || source.route != SourceRoute::ForcedLiquidation
        || source.source_generation > ctx.owner_generation
    {
        return false;
    }
    if ctx.result.source.is_some_and(|s| {
        s.venue != source.venue
            || s.market_family != source.market_family
            || s.route != source.route
            || s.pair != source.pair
            || s.settings_revision != source.settings_revision
            || s.settings_fingerprint != source.settings_fingerprint
    }) {
        return false;
    }
    match row.observation.payload {
        ObservationPayload::LiquidationAssessment { ordinal } => {
            ordinal == ctx.ordinal
                && h.data_class == DataClass::QualityMetadata
                && source.source_generation == ctx.owner_generation
                && source.provenance == IdentityProvenance::RouteConfigured
                && h.sample.provider_sequence == 0
                && h.sample.event_time_us == 0
                && h.sample.receive_time_us == ctx.result.assessed_at_us
                && h.limitations.contains(L::PartialProviderCoverage)
                && h.limitations.contains(L::ProviderNotReported)
        }
        _ => {
            source.source_generation > 0
                && (source.source_generation < ctx.owner_generation
                    || h.sample.receive_time_us <= ctx.refresh_at_us)
        }
    }
}

pub(super) fn context_shape_valid(ctx: &LiquidationRecordContext) -> bool {
    use v2_market_observation::ObservationAvailability as A;
    if ctx.ordinal == 0
        || ctx.refresh_at_us == 0
        || ctx.result.assessed_at_us < ctx.refresh_at_us
        || !view_codec::valid_view(&ctx.result)
        || ctx
            .result
            .source
            .is_some_and(|s| s.source_generation != ctx.owner_generation)
    {
        return false;
    }
    let q = ctx.quality;
    let now = ctx.result.assessed_at_us;
    let failed =
        |code| ctx.result.availability == A::Unavailable && ctx.result.limitations.contains(code);
    if q.read != LiquidationQualityRead::Healthy {
        if q.loss_generation != 0 || q.loss_receive_time_us != 0 || q.opaque_generation != 0 {
            return false;
        }
        if !failed(if q.read == LiquidationQualityRead::Contended {
            L::SourceSaturated
        } else {
            L::SourceUnavailable
        }) {
            return false;
        }
    } else {
        if (q.loss_generation == 0) != (q.loss_receive_time_us == 0)
            || ctx.owner_generation < q.loss_generation.max(q.opaque_generation)
        {
            return false;
        }
        if q.opaque_generation != 0
            && q.opaque_generation == ctx.owner_generation
            && (!failed(L::AdmissionLoss) || !failed(L::SourceSaturated))
        {
            return false;
        }
        if q.loss_generation == ctx.owner_generation && q.loss_receive_time_us > 0 {
            if q.loss_receive_time_us > now {
                if !failed(L::InvalidProviderValue) {
                    return false;
                }
            } else if now - q.loss_receive_time_us < ctx.result.window_us
                && !failed(L::AdmissionLoss)
            {
                return false;
            }
        }
    }
    for (time, code) in [
        (q.missing_input_at_us, L::UnsupportedRoute),
        (q.invalid_input_at_us, L::InvalidProviderValue),
    ] {
        if time > 0 && (time > now || now - time >= ctx.result.window_us || !failed(code)) {
            return false;
        }
    }
    true
}
#[cfg(test)]
mod shape_spec;
#[cfg(test)]
mod spec;

/// Raw decoding is valid independently; semantic reconstruction needs full Settings.
pub(super) fn without_settings(records: &[ObservationRecord]) -> Result<(), String> {
    if records.iter().any(|row| row.liquidation.is_some()) {
        return Err("liquidation semantic replay requires full Settings".into());
    }
    Ok(())
}

pub(crate) use replay::replay_liquidation_records_located;
pub(super) use replay_file::replay_loaded_capture_located;

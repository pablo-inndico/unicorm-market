use v2_market_observation::{
    DataClass, LimitationSet, ObservationFamily, PairIdentity, ProviderSampleIdentity,
    ReferenceSourceQuality, SampledSourceReason, SampledSourceState, SourceIdentity,
};

use super::{flag, limitations, number, parse::parse_identity};
use crate::observation_view::model::{ReferenceQualityRow, ReferenceView};

pub(super) fn parse(value: &str, view: &ReferenceView) -> Result<ReferenceQualityRow, String> {
    let fields = value.split(',').collect::<Vec<_>>();
    if fields.len() != 25
        || number::<u8>(&fields, 2)? != 1
        || number::<u16>(&fields, 3)? != DataClass::QualityMetadata.code()
    {
        return Err("invalid reference quality row".to_owned());
    }
    let family = ObservationFamily::from_code(number(&fields, 1)?)
        .map_err(|_| "unknown reference quality family")?;
    match family {
        ObservationFamily::FundingPolicy | ObservationFamily::ProviderBasis => {}
        _ => return Err("unsupported reference quality family".to_owned()),
    }
    let present = flag(&fields, 4)?;
    let limitations = limitations(fields[15])?;
    let identity = parse_identity(&fields, 16, present, view)?;
    if !present {
        if fields[5..15].iter().any(|value| *value != "0") || !limitations.is_empty() {
            return Err("absent quality row carries value".to_owned());
        }
        return Ok(ReferenceQualityRow {
            family,
            state: None,
            reason: None,
            requests: 0,
            provider_weight: 0,
            rate_limits: 0,
            queue_depth: 0,
            queue_high_water: 0,
            dropped_outputs: 0,
            backoff_us: 0,
            age_us: 0,
            limitations,
            identity,
        });
    }
    let state = SampledSourceState::from_code(number(&fields, 5)?)
        .map_err(|_| "unknown sampled source state")?;
    let reason = SampledSourceReason::from_code(number(&fields, 6)?)
        .map_err(|_| "unknown sampled source reason")?;
    let requests = number(&fields, 7)?;
    let provider_weight = number(&fields, 8)?;
    let rate_limits = number(&fields, 9)?;
    let queue_depth = number(&fields, 10)?;
    let queue_high_water = number(&fields, 11)?;
    let dropped_outputs = number(&fields, 12)?;
    let backoff_us = number(&fields, 13)?;
    let row_identity = identity
        .as_ref()
        .ok_or_else(|| "present quality row lacks identity".to_owned())?;
    let pair = PairIdentity::new(&row_identity.pair).map_err(|_| "invalid reference pair")?;
    let sample = ProviderSampleIdentity::new(
        SourceIdentity::new(
            row_identity.venue,
            row_identity.market_family,
            pair,
            row_identity.route,
            row_identity.provenance,
            row_identity.generation,
            view.settings_revision,
            view.settings_fingerprint,
        ),
        row_identity.sequence,
        row_identity.event_time_us,
        row_identity.receive_time_us,
    )
    .map_err(|_| "invalid reference quality identity")?;
    let quality = ReferenceSourceQuality {
        family,
        identity: sample,
        state,
        reason,
        requests,
        provider_weight,
        rate_limits,
        queue_depth,
        queue_high_water,
        dropped_outputs,
        backoff_us,
        limitations: LimitationSet::from_codes(limitations.iter().copied()),
    };
    if !quality.is_semantically_valid() {
        return Err("incoherent reference quality row".to_owned());
    }
    Ok(ReferenceQualityRow {
        family,
        state: Some(state),
        reason: Some(reason),
        requests,
        provider_weight,
        rate_limits,
        queue_depth,
        queue_high_water,
        dropped_outputs,
        backoff_us,
        age_us: number(&fields, 14)?,
        limitations,
        identity,
    })
}

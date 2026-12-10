use v2_market_observation::{
    DataClass, FamilyRuntimeTelemetry, FamilySnapshot, LimitationCode, ObservationAvailability,
    ObservationFamily, ObservationPayload, OpenInterestSourceQuality, ReferenceSourceQuality,
    SampledSourceState,
};
use v2_runtime_core::SharedSettingsSnapshot;

pub(super) mod continuation;
mod funding_freshness;
pub(crate) use funding_freshness::refresh_freshness_for_settings;
mod funding_freshness_spec;

use super::{family_enabled, mapper::ObservationWorkItem};

pub(crate) fn apply_family_state(
    families: &mut [FamilySnapshot],
    item: &ObservationWorkItem,
    settings: &SharedSettingsSnapshot,
) -> Option<usize> {
    let header = item.observation.header;
    let family_index = usize::from(header.family.code() - 1);
    let family = &mut families[family_index];
    let generation = header.sample.source.source_generation;
    if header.data_class == DataClass::QualityMetadata {
        let quality = match item.observation.payload {
            ObservationPayload::ReferenceSourceQuality(value) => QualityUpdate::Reference(value),
            ObservationPayload::OpenInterestSourceQuality(value) => {
                QualityUpdate::OpenInterest(value)
            }
            _ => return None,
        };
        return apply_quality_state(family, family_index, header, quality);
    }
    if generation < family.generation {
        return None;
    }
    if generation > family.generation {
        let recoveries = family.telemetry.recoveries + u64::from(family.generation > 0);
        let family_id = family.family;
        *family = initial_family(family_id, settings);
        family.generation = generation;
        family.telemetry.recoveries = recoveries;
    } else if family.availability == ObservationAvailability::Stale {
        family.telemetry.recoveries = family.telemetry.recoveries.saturating_add(1);
    }
    if family
        .last_source
        .is_some_and(|source| source.source_generation != generation)
    {
        family.last_sequence = 0;
        family.last_source = None;
        family.observed = 0;
        family.last_receive_time_us = 0;
        family.telemetry.observed_cadence_us = None;
    }
    family.telemetry.observed_cadence_us = (family.last_receive_time_us > 0).then(|| {
        header
            .sample
            .receive_time_us
            .saturating_sub(family.last_receive_time_us)
    });
    family.last_sequence = header.sample.provider_sequence;
    family.last_source = Some(header.sample.source);
    family.observed = family.observed.saturating_add(1);
    family.last_receive_time_us = header.sample.receive_time_us;
    family.limitations = if header.limitations.is_empty() {
        Box::new([])
    } else {
        header.limitations.iter().collect()
    };
    family.availability = if header.limitations.is_empty() {
        ObservationAvailability::Authoritative
    } else {
        ObservationAvailability::Partial
    };
    Some(family_index)
}

enum QualityUpdate {
    Reference(ReferenceSourceQuality),
    OpenInterest(OpenInterestSourceQuality),
}

fn apply_quality_state(
    family: &mut FamilySnapshot,
    family_index: usize,
    header: v2_market_observation::ObservationHeader,
    quality: QualityUpdate,
) -> Option<usize> {
    let (valid, limitations, availability) = match quality {
        QualityUpdate::Reference(value) => (
            value.is_semantically_valid()
                && value.identity == header.sample
                && value.limitations == header.limitations,
            value.limitations,
            match value.state {
                SampledSourceState::Starting => ObservationAvailability::Warming,
                SampledSourceState::Healthy if family.observed > 0 => {
                    ObservationAvailability::Authoritative
                }
                SampledSourceState::Healthy => ObservationAvailability::Warming,
                SampledSourceState::Unavailable
                | SampledSourceState::RateLimited
                | SampledSourceState::Saturated
                | SampledSourceState::Stopped => ObservationAvailability::Unavailable,
            },
        ),
        QualityUpdate::OpenInterest(value) => (
            value.is_semantically_valid()
                && value.identity == header.sample
                && value.limitations == header.limitations,
            value.limitations,
            value.availability,
        ),
    };
    let generation = header.sample.source.source_generation;
    if !valid || generation < family.generation {
        return None;
    }
    if generation > family.generation {
        family.telemetry.recoveries = family
            .telemetry
            .recoveries
            .saturating_add(u64::from(family.generation > 0));
        family.generation = generation;
    }
    family.limitations = limitations.iter().collect();
    family.availability = availability;
    Some(family_index)
}

pub(crate) fn initial_families(settings: &SharedSettingsSnapshot) -> Vec<FamilySnapshot> {
    ObservationFamily::ALL
        .into_iter()
        .map(|family| initial_family(family, settings))
        .collect()
}

fn initial_family(family: ObservationFamily, settings: &SharedSettingsSnapshot) -> FamilySnapshot {
    FamilySnapshot {
        family,
        last_source: None,
        coverage: None,
        generation: 0,
        last_sequence: 0,
        observed: 0,
        lost: 0,
        last_receive_time_us: 0,
        availability: if family_enabled(family, settings) {
            ObservationAvailability::Warming
        } else {
            ObservationAvailability::Unavailable
        },
        limitations: Box::new([]),
        telemetry: FamilyRuntimeTelemetry::default(),
    }
}

pub(crate) fn refresh_freshness(families: &mut [FamilySnapshot], now_us: u64, stale_after_us: u64) {
    for family in families {
        if family.last_receive_time_us > 0
            && now_us.saturating_sub(family.last_receive_time_us) > stale_after_us
            && matches!(
                family.availability,
                ObservationAvailability::Authoritative | ObservationAvailability::Partial
            )
        {
            family.availability = ObservationAvailability::Stale;
            let mut limitations = family.limitations.to_vec();
            if !limitations.contains(&LimitationCode::StaleInput) {
                limitations.push(LimitationCode::StaleInput);
            }
            family.limitations = limitations.into_boxed_slice();
        }
    }
}

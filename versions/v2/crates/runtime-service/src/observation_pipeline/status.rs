use std::sync::Arc;

use std::fmt::Write;
use v2_market_dataset::ObservationRecorderSet;
use v2_market_observation::{LimitationCode, ObservationAvailability, ObservationSnapshot};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    family_enabled, ingress::ObservationIngress, linked_recorder_supervisor::LinkedRecorderState,
};

mod liquidation;
#[cfg(test)]
mod liquidation_spec;
mod losses;
mod open_interest_dataset;
mod positioning_change;
#[cfg(test)]
pub(super) use losses::persist_ingress_losses;
pub(super) use open_interest_dataset::HistoricalDatasetMetadata;

const HARD_APPENDIX_LIMIT_BYTES: usize = 65_536;

mod cache;
#[cfg(test)]
pub(super) use cache::ObservationCacheRead;
pub(super) use cache::{ObservationCache, ObservationPublicationRead};

pub(super) struct ObservationSnapshotState<'a> {
    pub(super) families: &'a [v2_market_observation::FamilySnapshot],
    pub(super) metrics: &'a [v2_market_observation::MetricSnapshot],
    pub(super) reference: Option<v2_market_observation::ReferenceObservationSnapshot>,
    pub(super) open_interest: Option<v2_market_observation::OpenInterestObservationSnapshot>,
    pub(super) liquidation:
        Option<v2_market_observation::liquidation::LiquidationObservationSnapshot>,
    pub(super) global_account:
        Option<v2_market_observation::positioning::snapshot::GlobalAccountObservationSnapshot>,
    pub(super) global_account_change: Option<v2_market_observation::positioning::change_qualification::QualifiedGlobalAccountChangeSnapshot>,
}

#[cfg(test)]
pub(super) fn encode_operator_appendix(
    snapshot: &ObservationSnapshot,
    rpi_depth: Option<&super::rpi_depth_status::RpiDepthRuntimeSnapshot>,
    configured_max_bytes: usize,
) -> Option<String> {
    encode_operator_appendix_with_dataset(snapshot, rpi_depth, None, configured_max_bytes)
}

pub(super) fn encode_operator_appendix_with_dataset(
    snapshot: &ObservationSnapshot,
    rpi_depth: Option<&super::rpi_depth_status::RpiDepthRuntimeSnapshot>,
    history_dataset: Option<&HistoricalDatasetMetadata>,
    configured_max_bytes: usize,
) -> Option<String> {
    let mut payload = String::with_capacity(512);
    write!(
        payload,
        "1,{},{},{},{}",
        snapshot.schema_version,
        snapshot.settings_revision,
        snapshot.settings_fingerprint,
        snapshot.published_at_us
    )
    .ok()?;
    for family in &snapshot.families {
        write!(
            payload,
            ";f,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            family.family.code(),
            family.generation,
            family.last_sequence,
            family.observed,
            family.lost,
            family.last_receive_time_us,
            family.availability.code(),
            family.telemetry.queue_capacity,
            family.telemetry.queue_depth,
            family.telemetry.queue_high_water,
            family.telemetry.loss_boundaries,
            family.telemetry.lineage_overflow,
            family.telemetry.coalesced,
            family.telemetry.freshness_us,
            family.telemetry.observed_cadence_us.unwrap_or_default(),
            family.telemetry.recoveries,
            family.telemetry.queue_age_us,
            family.telemetry.queue_age_max_us,
            family.telemetry.processing_latency_us,
            family.telemetry.processing_latency_max_us,
            family.telemetry.fair_service_turns,
            family.telemetry.recorder_queue_capacity,
            family.telemetry.recorder_queue_depth,
            family.telemetry.recorder_queue_high_water,
            family.telemetry.recorder_drops,
            family.telemetry.recorder_segments,
            family.telemetry.recorder_records,
            u8::from(family.telemetry.recorder_available),
        )
        .ok()?;
        for limitation in &family.limitations {
            write!(payload, ".{}", limitation.code()).ok()?;
        }
        if let Some(source) = family.last_source {
            write!(
                payload,
                ";s,{},{},{},{},{},{},{},{},{}",
                family.family.code(),
                source.venue.code(),
                source.market_family.code(),
                source.pair.as_str(),
                source.route.code(),
                source.provenance.code(),
                source.source_generation,
                source.settings_revision,
                source.settings_fingerprint,
            )
            .ok()?;
        }
        if let Some(coverage) = family.coverage {
            write!(
                payload,
                ";c,{},{},{}",
                family.family.code(),
                coverage.retained_samples,
                coverage.complete_samples,
            )
            .ok()?;
        }
    }
    for metric in &snapshot.metrics {
        write!(
            payload,
            ";m,{},{},{},{},{},{},{},{},{}",
            metric.identity.metric.code(),
            metric.identity.formula.code(),
            metric.identity.unit.code(),
            metric.identity.window_us,
            u8::from(metric.value.is_some()),
            metric.value.unwrap_or_default().to_bits(),
            metric.observed_at_us,
            snapshot
                .published_at_us
                .saturating_sub(metric.observed_at_us),
            metric.availability.code(),
        )
        .ok()?;
        for limitation in metric.limitations.iter() {
            write!(payload, ".{}", limitation.code()).ok()?;
        }
    }
    if let Some(reference) = snapshot.reference.as_ref() {
        super::reference_operator::append_section(&mut payload, reference, &snapshot.families)?;
    }
    if let Some(open_interest) = snapshot.open_interest.as_ref() {
        super::open_interest_operator::append_section(
            &mut payload,
            open_interest,
            snapshot.published_at_us,
            snapshot.settings_revision,
            snapshot.settings_fingerprint,
            history_dataset,
        )?;
    }
    if let Some(liquidation) = snapshot.liquidation.as_ref() {
        self::liquidation::append_section(
            &mut payload,
            liquidation,
            snapshot.published_at_us,
            snapshot.settings_revision,
            snapshot.settings_fingerprint,
        )?;
    }
    if let Some(rpi_depth) = rpi_depth {
        super::rpi_depth_status::append_operator_section(&mut payload, rpi_depth)?;
    }
    if let Some(global_account) = snapshot.global_account.as_ref() {
        super::positioning_operator::append_section(&mut payload, global_account)?;
    }
    let max_bytes = configured_max_bytes.min(HARD_APPENDIX_LIMIT_BYTES);
    positioning_change::append_optional(&mut payload, snapshot, max_bytes);
    if payload.len() > max_bytes {
        return None;
    }
    let mut hexadecimal = String::with_capacity(payload.len() * 2);
    for byte in payload.bytes() {
        write!(hexadecimal, "{byte:02x}").ok()?;
    }
    Some(format!("obs1:{}:{hexadecimal}", payload.len()))
}

pub(super) fn publish_snapshot(
    cache: &ObservationCache,
    ingress: &ObservationIngress,
    recorder: Option<&ObservationRecorderSet>,
    recorder_state: LinkedRecorderState,
    settings: &SharedSettingsSnapshot,
    state: ObservationSnapshotState<'_>,
) -> bool {
    let published_at_us = crate::now_us();
    let ingress = ingress.snapshot();
    let mut published = state.families.to_vec();
    let mut positioning = (state.global_account, state.global_account_change, None);
    for family in &mut published {
        let Some(telemetry) = ingress.family(family.family) else {
            continue;
        };
        apply_ingress_telemetry(family, telemetry, published_at_us);
        apply_recorder_telemetry(family, recorder, recorder_state, settings);
        positioning_change::apply_publication(&mut positioning, family, telemetry);
    }
    let history_dataset = state
        .open_interest
        .as_ref()
        .map(|_| HistoricalDatasetMetadata::observe(settings, recorder, recorder_state));
    cache.publish_with_metadata(
        Arc::new(ObservationSnapshot {
            schema_version: v2_market_observation::OBSERVATION_SCHEMA_VERSION,
            settings_revision: settings.revision(),
            settings_fingerprint: settings.fingerprint(),
            published_at_us,
            families: published.into_boxed_slice(),
            metrics: state.metrics.to_vec().into_boxed_slice(),
            reference: state.reference,
            open_interest: state.open_interest,
            liquidation: state.liquidation,
            global_account: positioning.0,
            global_account_change: positioning.1,
            global_account_publication_gate: positioning.2,
        }),
        history_dataset,
    )
}

fn apply_ingress_telemetry(
    family: &mut v2_market_observation::FamilySnapshot,
    telemetry: &super::ingress::FamilyIngressSnapshot,
    published_at_us: u64,
) {
    family.lost = telemetry.drops;
    family.telemetry.queue_capacity = telemetry.capacity;
    family.telemetry.queue_depth = telemetry.depth;
    family.telemetry.queue_high_water = telemetry.high_water;
    family.telemetry.loss_boundaries = telemetry.loss_boundaries;
    family.telemetry.lineage_overflow = telemetry.lineage_overflow;
    family.telemetry.fair_service_turns = telemetry.fair_service_turns;
    family.generation = family.generation.max(telemetry.generation);
    family.telemetry.freshness_us = if family.last_receive_time_us == 0 {
        0
    } else {
        published_at_us.saturating_sub(family.last_receive_time_us)
    };
    if !telemetry.authoritative {
        degrade(family, LimitationCode::AdmissionLoss);
    }
}

fn apply_recorder_telemetry(
    family: &mut v2_market_observation::FamilySnapshot,
    recorder: Option<&ObservationRecorderSet>,
    recorder_state: LinkedRecorderState,
    settings: &SharedSettingsSnapshot,
) {
    if !family_enabled(family.family, settings) {
        return;
    }
    let Some(recorder) = recorder else {
        if matches!(
            recorder_state,
            LinkedRecorderState::BaseCaptureUnavailable
                | LinkedRecorderState::RecorderStartFailed
                | LinkedRecorderState::RecorderUnavailable
                | LinkedRecorderState::RecorderSaturated
        ) {
            degrade(family, LimitationCode::RecorderLoss);
        }
        return;
    };
    let status = recorder.status(family.family);
    family.telemetry.recorder_queue_capacity = status.capacity;
    family.telemetry.recorder_queue_depth = status.depth;
    family.telemetry.recorder_queue_high_water = status.high_water;
    family.telemetry.recorder_drops = status.drops;
    family.telemetry.recorder_segments = status.segments;
    family.telemetry.recorder_records = status.records;
    family.telemetry.recorder_available = status.available;
    if !status.available || status.drops > 0 || status.lineage_overflow > 0 {
        degrade(family, LimitationCode::RecorderLoss);
    }
}

fn degrade(family: &mut v2_market_observation::FamilySnapshot, limitation: LimitationCode) {
    family.availability = ObservationAvailability::Partial;
    let mut limitations = family.limitations.to_vec();
    if !limitations.contains(&limitation) {
        limitations.push(limitation);
        limitations.sort_by_key(|value| value.code());
    }
    family.limitations = limitations.into_boxed_slice();
}

use super::{
    family_enabled, ingress::ObservationIngress, linked_recorder_supervisor::LinkedRecorderState,
};
use std::fmt::Write;
use std::sync::Arc;
use v2_market_dataset::ObservationRecorderSet;
use v2_market_observation::{LimitationCode, ObservationSnapshot};
use v2_runtime_core::SharedSettingsSnapshot;
mod authority;
mod point_authority;
#[cfg(test)]
pub(in crate::observation_pipeline) mod point_currency_spec;
mod publication;
#[cfg(test)]
mod reference_currency_spec;
use authority::degrade;
pub(super) use publication::publish_snapshot;
#[cfg(test)]
mod authority_spec;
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
    pub(super) public_trades: Option<&'a super::rpi_trade::facts::TradeFacts>,
    pub(super) reference_point_witness: Option<&'a super::reference_owner::ReferencePointWitness>,
    pub(super) oi_point_witness: Option<&'a super::open_interest_owner::OpenInterestPointWitness>,
    pub(super) reference_witness: Option<&'a super::reference_owner::ReferenceTradeWitness>,
    pub(super) rpi_fact: Option<v2_market_observation::TypedObservation>,
    pub(super) top_position: Option<Box<v2_market_observation::TopTraderPositionPublication>>,
    pub(super) top_account: Option<Box<v2_market_observation::TopTraderAccountPublication>>,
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
    super::top_account_status::append(&mut payload, snapshot, max_bytes);
    super::top_position_status::append(&mut payload, snapshot, max_bytes);
    if payload.len() > max_bytes {
        return None;
    }
    let mut hexadecimal = String::with_capacity(payload.len() * 2);
    for byte in payload.bytes() {
        write!(hexadecimal, "{byte:02x}").ok()?;
    }
    Some(format!("obs1:{}:{hexadecimal}", payload.len()))
}

fn apply_ingress_telemetry(
    family: &mut v2_market_observation::FamilySnapshot,
    telemetry: &super::ingress::FamilyIngressSnapshot,
    published_at_us: u64,
    trade_currency_unknown: bool,
) {
    family.lost = telemetry.drops;
    family.telemetry.queue_capacity = telemetry.capacity;
    family.telemetry.queue_depth = telemetry.depth;
    family.telemetry.queue_high_water = telemetry.high_water;
    family.telemetry.loss_boundaries = telemetry.loss_boundaries;
    family.telemetry.lineage_overflow = telemetry.lineage_overflow;
    family.telemetry.fair_service_turns = telemetry.fair_service_turns;
    family.generation = family.generation.max(telemetry.generation);
    // With no admitted input, this is loss provenance, never a producer epoch.
    if family.generation == 0 && family.observed == 0 {
        family.generation = telemetry.rejected_generation;
    }
    family.telemetry.freshness_us = if family.last_receive_time_us == 0 {
        0
    } else {
        published_at_us.saturating_sub(family.last_receive_time_us)
    };
    if !telemetry.authoritative || telemetry.rejected_count > 0 {
        let limitation = if trade_currency_unknown
            && family.family == v2_market_observation::ObservationFamily::ExecutedTrade
        {
            LimitationCode::SourceUnavailable
        } else {
            LimitationCode::AdmissionLoss
        };
        degrade(family, limitation);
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

use std::{
    fmt::Write,
    sync::{Arc, RwLock},
};

use v2_market_dataset::RpiDepthRecorderPressure;
use v2_market_observation::{
    LimitationCode, LimitationSet, RpiDepthAvailability, RpiDepthBookSnapshot, RpiDepthLossCause,
    RpiDepthLossLineage, RpiDepthQualitySnapshot,
};
use v2_runtime_core::{SharedSettingsSnapshot, coverage_bps as measurement_coverage_bps};

use super::rpi_depth_ingress::RpiDepthIngressSnapshot;

const RPI_READY_RANK_COVERAGE_BPS_V1: u16 = 9_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RpiDepthRuntimeSnapshot {
    pub(crate) settings_revision: u64,
    pub(crate) settings_fingerprint: u64,
    pub(crate) transport_failure_reason: Option<Arc<str>>,
    pub(crate) observed_cadence_us: Option<u64>,
    pub(crate) best_bid_ticks: Option<i64>,
    pub(crate) best_ask_ticks: Option<i64>,
    pub(crate) ingress_pressure: RpiDepthIngressSnapshot,
    pub(crate) recorder_enabled: bool,
    pub(crate) recorder_pressure: Option<RpiDepthRecorderPressure>,
    pub(crate) book: Option<RpiDepthBookSnapshot>,
    pub(crate) quality: RpiDepthQualitySnapshot,
}

pub(crate) enum RpiDepthStateCacheRead {
    Ready(Option<Arc<RpiDepthRuntimeSnapshot>>),
    Delayed,
}

#[derive(Clone, Default)]
pub(crate) struct RpiDepthStateCache {
    latest: Arc<RwLock<Option<Arc<RpiDepthRuntimeSnapshot>>>>,
}

impl RpiDepthStateCache {
    pub(crate) fn try_publish(&self, snapshot: RpiDepthRuntimeSnapshot) -> bool {
        let Ok(mut latest) = self.latest.try_write() else {
            return false;
        };
        *latest = Some(Arc::new(snapshot));
        true
    }

    pub(crate) fn try_read(&self) -> RpiDepthStateCacheRead {
        self.latest
            .try_read()
            .map_or(RpiDepthStateCacheRead::Delayed, |value| {
                RpiDepthStateCacheRead::Ready(value.clone())
            })
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Option<RpiDepthRuntimeSnapshot> {
        match self.try_read() {
            RpiDepthStateCacheRead::Ready(snapshot) => snapshot.map(|value| (*value).clone()),
            RpiDepthStateCacheRead::Delayed => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_write_lock<T>(
        &self,
        operation: impl FnOnce(&mut Option<Arc<RpiDepthRuntimeSnapshot>>) -> T,
    ) -> T {
        let mut guard = self.latest.write().expect("RPI depth cache test lock");
        operation(&mut guard)
    }
}

pub(super) fn append_operator_section(
    payload: &mut String,
    snapshot: &RpiDepthRuntimeSnapshot,
) -> Option<()> {
    let quality = snapshot.quality;
    write!(
        payload,
        ";r2,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        snapshot.settings_revision,
        snapshot.settings_fingerprint,
        availability_code(quality.availability),
        quality.source_generation,
        u8::from(quality.freshness_age_us.is_some()),
        quality.freshness_age_us.unwrap_or_default(),
        u8::from(quality.continuous),
        quality.retained_bid_levels,
        quality.retained_ask_levels,
        quality.bid_depth_coverage_bps,
        quality.ask_depth_coverage_bps,
        u8::from(quality.join_ready),
        u8::from(quality.join_skew_us.is_some()),
        quality.join_skew_us.unwrap_or_default(),
        quality.recovery_count,
        u8::from(snapshot.book.is_some()),
        book_fields(snapshot.book.as_ref()),
    )
    .ok()?;
    append_failure_reason(payload, snapshot.transport_failure_reason.as_deref())?;
    for limitation in quality.limitations.iter() {
        write!(payload, ".{}", limitation.code()).ok()?;
    }
    append_operational_fields(payload, snapshot)?;
    Some(())
}

fn append_operational_fields(
    payload: &mut String,
    snapshot: &RpiDepthRuntimeSnapshot,
) -> Option<()> {
    let ingress = snapshot.ingress_pressure;
    write!(
        payload,
        ",{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        u8::from(snapshot.observed_cadence_us.is_some()),
        snapshot.observed_cadence_us.unwrap_or_default(),
        u8::from(snapshot.best_bid_ticks.is_some()),
        snapshot.best_bid_ticks.unwrap_or_default(),
        u8::from(snapshot.best_ask_ticks.is_some()),
        snapshot.best_ask_ticks.unwrap_or_default(),
        ingress.item_capacity,
        ingress.depth,
        ingress.item_high_water,
        ingress.byte_capacity,
        ingress.bytes,
        ingress.byte_high_water,
        ingress.drops,
        ingress.loss_boundaries,
        ingress.lineage_overflow,
        u8::from(snapshot.recorder_enabled),
        u8::from(snapshot.recorder_pressure.is_some()),
    )
    .ok()?;
    let Some(recorder) = snapshot.recorder_pressure else {
        return write!(payload, ",0,0,0,0,0,0,0,0,0,0,0").ok();
    };
    write!(
        payload,
        ",{},{},{},{},{},{},{},{},{},{},{}",
        u8::from(recorder.available),
        recorder.item_capacity,
        recorder.depth,
        recorder.high_water,
        recorder.byte_capacity,
        recorder.retained_bytes,
        recorder.byte_high_water,
        recorder.drops,
        recorder.lineage_overflow,
        recorder.segments,
        recorder.records,
    )
    .ok()
}

fn append_failure_reason(payload: &mut String, reason: Option<&str>) -> Option<()> {
    let Some(reason) = reason else {
        return write!(payload, ",0").ok();
    };
    write!(payload, ",h").ok()?;
    for byte in reason.bytes() {
        write!(payload, "{byte:02x}").ok()?;
    }
    Some(())
}

fn book_fields(book: Option<&RpiDepthBookSnapshot>) -> String {
    book.map_or_else(
        || "0,0,,0,0,0,0,0,0,0".to_owned(),
        |book| {
            format!(
                "{},{},{},{},{},{},{},{},{},{}",
                book.identity.venue.code(),
                book.identity.market_family.code(),
                book.identity.pair.as_str(),
                book.identity.route.code(),
                book.identity.provenance.code(),
                book.identity.source_generation,
                book.last_update_id,
                book.apply_ordinal,
                u8::from(book.provider_hides_crossed_levels),
                book.checksum,
            )
        },
    )
}

const fn availability_code(value: RpiDepthAvailability) -> u8 {
    match value {
        RpiDepthAvailability::Warming => 1,
        RpiDepthAvailability::Ready => 2,
        RpiDepthAvailability::Stale => 3,
        RpiDepthAvailability::Recovering => 4,
        RpiDepthAvailability::Unavailable => 5,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn assess(
    settings: &SharedSettingsSnapshot,
    snapshot: Option<RpiDepthBookSnapshot>,
    recovering: bool,
    latest_loss: Option<RpiDepthLossLineage>,
    generation_high_water: u64,
    recovery_count: u64,
    transport_failed: bool,
    now_us: u64,
    normal_receive_time_us: Option<u64>,
) -> RpiDepthQualitySnapshot {
    let age = snapshot
        .as_ref()
        .map(|value| now_us.saturating_sub(value.transport_receive_time_us));
    let stale = age.is_some_and(|value| value > settings.candidate().stale_after_us);
    let (bids, asks) = snapshot.as_ref().map_or((0, 0), |value| {
        (value.retained_bid_levels, value.retained_ask_levels)
    });
    let bid_depth_coverage_bps = coverage_bps(bids);
    let ask_depth_coverage_bps = coverage_bps(asks);
    let rank_ready = bid_depth_coverage_bps >= RPI_READY_RANK_COVERAGE_BPS_V1
        && ask_depth_coverage_bps >= RPI_READY_RANK_COVERAGE_BPS_V1;
    let availability = if transport_failed {
        RpiDepthAvailability::Unavailable
    } else if recovering {
        RpiDepthAvailability::Recovering
    } else if snapshot.is_none() {
        RpiDepthAvailability::Warming
    } else if stale {
        RpiDepthAvailability::Stale
    } else if !rank_ready {
        RpiDepthAvailability::Warming
    } else {
        RpiDepthAvailability::Ready
    };
    let join_skew_us = snapshot.as_ref().and_then(|value| {
        normal_receive_time_us.map(|normal| normal.abs_diff(value.transport_receive_time_us))
    });
    let join_ready = availability == RpiDepthAvailability::Ready
        && join_skew_us.is_some_and(|value| value <= settings.candidate().max_cross_source_skew_us);
    let mut limitations = LimitationSet::default();
    if stale {
        limitations.insert(LimitationCode::StaleInput);
    }
    if join_skew_us.is_some_and(|value| value > settings.candidate().max_cross_source_skew_us) {
        limitations.insert(LimitationCode::ExcessiveJoinSkew);
    }
    if snapshot.is_some() && !rank_ready {
        limitations.insert(LimitationCode::PartialProviderCoverage);
    }
    if let Some(loss) = latest_loss {
        limitations.insert(limitation_for_loss(loss.cause));
    }
    RpiDepthQualitySnapshot {
        availability,
        source_generation: generation_high_water,
        freshness_age_us: age,
        continuous: snapshot.is_some() && !recovering && !transport_failed,
        retained_bid_levels: bids,
        retained_ask_levels: asks,
        bid_depth_coverage_bps,
        ask_depth_coverage_bps,
        join_skew_us,
        join_ready,
        recovery_count,
        limitations,
    }
}

fn coverage_bps(levels: usize) -> u16 {
    measurement_coverage_bps(levels.min(1_000) as u64, 1_000)
        .ok()
        .and_then(|value| u16::try_from(value).ok())
        .unwrap_or_default()
}

fn limitation_for_loss(cause: RpiDepthLossCause) -> LimitationCode {
    match cause {
        RpiDepthLossCause::SequenceGap
        | RpiDepthLossCause::DuplicateOrdinal
        | RpiDepthLossCause::ApplyOrdinalGap => LimitationCode::SequenceGap,
        RpiDepthLossCause::AdmissionItemLimit
        | RpiDepthLossCause::AdmissionByteLimit
        | RpiDepthLossCause::IngressDisconnected => LimitationCode::AdmissionLoss,
        RpiDepthLossCause::InvalidSnapshot
        | RpiDepthLossCause::GridChanged
        | RpiDepthLossCause::InvalidLevel => LimitationCode::InvalidProviderValue,
    }
}

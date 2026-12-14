use super::{ReplayLimitation as L, SemanticOutcome as O, input::Inputs, outcome::error};
use crate::observation::{
    ObservationFamily, ObservationReplayError,
    rpi_depth::{
        RpiDepthCapture, RpiDepthRecord, RpiDepthReplay, record_lineage,
        replay_rpi_depth_records_located,
    },
};
use v2_market_observation::RpiDepthObservation;

type Order = (u64, u64, u16, u8, u64, (u8, u64));

/// Exact location of a timeline entry; native records stay in source apply order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayTimelineOrigin {
    Ordinary(usize),
    HistoricalDisposition(usize),
    RpiRecord(usize),
    RpiRecorderLoss(usize),
}

/// Ordinary rows retain the frozen receive-time admission sentinel. Native RPI
/// rows carry actual source admission separately from original transport receive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplayTimelineEntry {
    pub causal_key: Order,
    pub transport_receive_time_us: u64,
    pub origin: ReplayTimelineOrigin,
}

pub(super) fn reconstruct(
    data: &RpiDepthCapture,
) -> super::origins::LocatedOutcome<RpiDepthReplay> {
    let mut record_index = None;
    let outcome = reconstruct_inner(data, &mut record_index);
    super::origins::LocatedOutcome {
        outcome,
        record_index,
    }
}

fn reconstruct_inner(
    data: &RpiDepthCapture,
    record_index: &mut Option<usize>,
) -> O<RpiDepthReplay> {
    if data.retention_truncated {
        return O::RecordedOnly(L::MissingColdPrefix);
    }
    if data.lineage_overflow != 0 || !data.losses.is_empty() {
        return O::RecordedOnly(L::UnresolvedLossScope);
    }
    if data.records.is_empty() {
        return O::Absent;
    }
    match replay_rpi_depth_records_located(&data.records, v2_runtime_core::CANONICAL_BOOK_LEVELS) {
        Ok(value) => O::Reconstructed(value),
        Err(located) => {
            *record_index = located.record_index;
            O::Diverged(error("rpi-depth/replay", located.error))
        }
    }
}

pub(super) fn native_entry(record: &RpiDepthRecord, index: usize) -> ReplayTimelineEntry {
    let lineage = record_lineage(record);
    let (event, kind) = match record {
        RpiDepthRecord::Observation(RpiDepthObservation::Snapshot(v)) => (v.event_time_us, 1),
        RpiDepthRecord::Observation(RpiDepthObservation::Delta(v)) => (v.event_time_us, 1),
        RpiDepthRecord::Generation(_) => (0, 0),
        RpiDepthRecord::Loss(_) => (0, 2),
        RpiDepthRecord::Quality(_) => (0, 4),
    };
    ReplayTimelineEntry {
        causal_key: (
            lineage.admission_time_us,
            event,
            ObservationFamily::RpiDepth.code(),
            kind,
            lineage.source_generation,
            (0, lineage.apply_ordinal),
        ),
        transport_receive_time_us: lineage.transport_receive_time_us,
        origin: ReplayTimelineOrigin::RpiRecord(index),
    }
}

fn recorder_loss_entry(data: &RpiDepthCapture, index: usize) -> ReplayTimelineEntry {
    let v = &data.losses[index];
    ReplayTimelineEntry {
        causal_key: (
            v.admission_time_us,
            0,
            ObservationFamily::RpiDepth.code(),
            3,
            v.source_generation,
            (0, v.apply_ordinal),
        ),
        transport_receive_time_us: v.transport_receive_time_us,
        origin: ReplayTimelineOrigin::RpiRecorderLoss(index),
    }
}

fn native_timeline(data: &RpiDepthCapture) -> impl Iterator<Item = ReplayTimelineEntry> + '_ {
    data.records
        .iter()
        .enumerate()
        .map(|(i, r)| native_entry(r, i))
        .chain((0..data.losses.len()).map(|i| recorder_loss_entry(data, i)))
}

pub(super) fn last_available(data: &RpiDepthCapture) -> u64 {
    native_timeline(data)
        .map(|entry| entry.causal_key.0.max(entry.transport_receive_time_us))
        .max()
        .unwrap_or(0)
}

pub(super) fn first_future(
    data: &RpiDepthCapture,
    cut: u64,
) -> Option<(Order, ObservationReplayError)> {
    native_timeline(data)
        .filter(|entry| entry.causal_key.0 > cut || entry.transport_receive_time_us > cut)
        .min_by_key(|entry| entry.causal_key)
        .map(|entry| {
            let path = match entry.origin {
                ReplayTimelineOrigin::RpiRecord(index) => format!("rpi-depth/record-{index}"),
                ReplayTimelineOrigin::RpiRecorderLoss(index) => {
                    format!("rpi-depth/recorder-loss-{index}")
                }
                _ => unreachable!("native origin"),
            };
            (
                entry.causal_key,
                error(path, "RPI evidence is after replay assessment time"),
            )
        })
}

pub(super) fn check_untimed(data: &RpiDepthCapture) -> Result<(), ObservationReplayError> {
    if data.lineage_overflow > 0 || data.losses.iter().any(|v| v.admission_time_us == 0) {
        return Err(error(
            "rpi-depth/loss-overflow",
            "untimed RPI omission cannot establish assessment time",
        ));
    }
    Ok(())
}

pub(super) fn timeline(inputs: &Inputs) -> Vec<ReplayTimelineEntry> {
    let mut entries = inputs
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| ReplayTimelineEntry {
            causal_key: item.order(),
            transport_receive_time_us: item.receive_time_us(),
            origin: ReplayTimelineOrigin::Ordinary(index),
        })
        .chain(native_timeline(&inputs.rpi_capture))
        .collect::<Vec<_>>();
    for (index, v) in inputs
        .capture(ObservationFamily::HistoricalOpenInterest)
        .historical_dispositions
        .iter()
        .enumerate()
    {
        entries.push(ReplayTimelineEntry {
            causal_key: (
                v.receive_time_us,
                v.period_end_us,
                ObservationFamily::HistoricalOpenInterest.code(),
                3,
                v.source_generation,
                (0, v.request_sequence),
            ),
            transport_receive_time_us: v.receive_time_us,
            origin: ReplayTimelineOrigin::HistoricalDisposition(index),
        });
    }
    entries.sort_by_key(|entry| entry.causal_key);
    entries
}

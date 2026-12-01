#[cfg(feature = "roadmap-5e")]
#[path = "evidence_loss_lanes.rs"]
mod lanes;
#[cfg(feature = "roadmap-5e")]
pub(crate) use lanes::{LossReceiver, LossSender, loss_channel};
#[cfg(not(feature = "roadmap-5e"))]
pub(crate) type LossSender = std::sync::mpsc::SyncSender<QueuedLossWorkItem>;
#[cfg(not(feature = "roadmap-5e"))]
pub(crate) type LossReceiver = std::sync::mpsc::Receiver<QueuedLossWorkItem>;
#[cfg(not(feature = "roadmap-5e"))]
pub(crate) use std::sync::mpsc::sync_channel as loss_channel;

use std::time::Instant;

use v2_market_dataset::{DatasetLossAttribution, DatasetRecord};

use crate::evidence_pipeline::{
    EvidenceLossWorkItem, EvidenceWorkItem, QueuedContextWorkItem, QueuedLossWorkItem,
};

pub(crate) fn loss_from_market_drop(item: EvidenceWorkItem) -> QueuedLossWorkItem {
    let record = DatasetRecord::from_attributed_market_event(&item.event, &item.settings);
    QueuedLossWorkItem {
        item: EvidenceLossWorkItem {
            attribution: DatasetLossAttribution {
                stage: "evidence-handoff".to_owned(),
                source: record.source,
                instrument: record.instrument,
                event_family: record.event_family,
                source_generation: record.source_generation,
                first_sequence: record.sequence_first,
                final_sequence: record.sequence,
                previous_sequence: record.previous_sequence,
                count: 1,
                observed_at_us: record.receive_time_us,
                source_revision: record.source_revision,
                source_fingerprint: record.source_fingerprint,
            },
            context: item.context,
            settings: item.settings,
        },
        handed_off_at: Instant::now(),
        applied: false,
    }
}

pub(crate) fn loss_from_context_drop(queued: QueuedContextWorkItem) -> QueuedLossWorkItem {
    let observed_at_us = queued.observation.observed_at_us;
    QueuedLossWorkItem {
        item: EvidenceLossWorkItem {
            attribution: DatasetLossAttribution {
                stage: "evidence-context-handoff".to_owned(),
                source: "runtime-context-cadence".to_owned(),
                instrument: queued.settings.pair().as_str().to_owned(),
                event_family: "context-cadence".to_owned(),
                source_generation: queued.observation.market.source_generation,
                first_sequence: 0,
                final_sequence: 0,
                previous_sequence: None,
                count: 1,
                observed_at_us,
                source_revision: queued.settings.revision(),
                source_fingerprint: queued.settings.fingerprint(),
            },
            context: queued.observation.context,
            settings: queued.settings,
        },
        handed_off_at: queued.handed_off_at,
        applied: false,
    }
}

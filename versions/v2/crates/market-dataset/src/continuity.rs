use std::collections::BTreeMap;

use crate::{DatasetRecord, LossRange};

#[derive(Clone, Default)]
pub(crate) struct SequenceCursor {
    last: BTreeMap<(String, String, String, u64), SequenceState>,
}

#[derive(Clone, Copy)]
struct SequenceState {
    last: u64,
    awaiting_snapshot_overlap: bool,
}

pub(crate) fn loss_ranges(rows: &[DatasetRecord], cursor: &mut SequenceCursor) -> Vec<LossRange> {
    let mut ranges = Vec::new();
    for row in rows {
        let key = (
            row.source.clone(),
            row.instrument.clone(),
            row.event_family.clone(),
            row.source_generation,
        );
        if row.loss_count > 0 {
            ranges.push(LossRange {
                source: row.source.clone(),
                instrument: row.instrument.clone(),
                event_family: row.event_family.clone(),
                source_generation: row.source_generation,
                after_sequence: row.sequence_first,
                before_sequence: row.sequence,
                stage: row
                    .loss_stage
                    .clone()
                    .unwrap_or_else(|| "unknown".to_owned()),
                count: row.loss_count,
            });
            continue;
        }
        if row.event_family == "depth" {
            if row.previous_sequence.is_none() {
                cursor.last.insert(
                    key,
                    SequenceState {
                        last: row.sequence,
                        awaiting_snapshot_overlap: true,
                    },
                );
            } else {
                if let Some(previous) = cursor.last.get(&key).copied() {
                    let admitted = if previous.awaiting_snapshot_overlap {
                        row.sequence_first <= previous.last && row.sequence >= previous.last
                    } else {
                        row.previous_sequence == Some(previous.last)
                    };
                    if !admitted {
                        let expected_previous = row.previous_sequence.unwrap_or_default();
                        ranges.push(LossRange {
                            source: row.source.clone(),
                            instrument: row.instrument.clone(),
                            event_family: row.event_family.clone(),
                            source_generation: row.source_generation,
                            after_sequence: previous.last,
                            before_sequence: row.sequence_first,
                            stage: "source-sequence".to_owned(),
                            count: expected_previous.saturating_sub(previous.last).max(1),
                        });
                    }
                }
                cursor.last.insert(
                    key,
                    SequenceState {
                        last: row.sequence,
                        awaiting_snapshot_overlap: false,
                    },
                );
            }
        }
    }
    ranges
}

use v2_market_observation::{
    RpiDepthApplyOutcome, RpiDepthBook, RpiDepthBookSnapshot, RpiDepthObservation,
};

use super::{RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthRecord};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RpiDepthReplay {
    pub book: Option<RpiDepthBookSnapshot>,
    pub generation_transitions: u64,
    pub applied_observations: u64,
    pub loss_records: u64,
    pub quality_records: u64,
    pub generation_metadata: Option<RpiDepthGenerationMetadata>,
}

pub fn replay_rpi_depth_records(
    records: &[RpiDepthRecord],
    book_capacity: usize,
) -> Result<RpiDepthReplay, String> {
    replay_rpi_depth_records_located(records, book_capacity).map_err(|located| located.error)
}

pub(in crate::observation) fn replay_rpi_depth_records_located(
    records: &[RpiDepthRecord],
    book_capacity: usize,
) -> Result<RpiDepthReplay, crate::observation::replay_origin::RecordReplayError<String>> {
    use crate::observation::replay_origin::RecordReplayError;
    let mut state = ReplayState {
        book: RpiDepthBook::new(book_capacity).map_err(|error| RecordReplayError {
            record_index: None,
            error: format!("invalid RPI replay capacity: {error:?}"),
        })?,
        current_generation: None,
        snapshot_generation: None,
        revoked_generation_floor: None,
        expected_ordinal: 0,
        transitions: 0,
        applied: 0,
        losses: 0,
        qualities: 0,
        generation_metadata: None,
    };
    for (index, record) in records.iter().enumerate() {
        state.apply(record).map_err(|reason| RecordReplayError {
            record_index: Some(index),
            error: format!("rpi record {index}: {reason}"),
        })?;
    }
    Ok(RpiDepthReplay {
        book: (state.snapshot_generation == state.current_generation)
            .then(|| state.book.snapshot())
            .flatten(),
        generation_transitions: state.transitions,
        applied_observations: state.applied,
        loss_records: state.losses,
        quality_records: state.qualities,
        generation_metadata: state.generation_metadata,
    })
}

struct ReplayState {
    book: RpiDepthBook,
    current_generation: Option<u64>,
    snapshot_generation: Option<u64>,
    revoked_generation_floor: Option<u64>,
    expected_ordinal: u64,
    transitions: u64,
    applied: u64,
    losses: u64,
    qualities: u64,
    generation_metadata: Option<RpiDepthGenerationMetadata>,
}

impl ReplayState {
    fn apply(&mut self, record: &RpiDepthRecord) -> Result<(), String> {
        match record {
            RpiDepthRecord::Generation(value) => {
                let current = value.identity.source_generation;
                if self.current_generation.is_none() {
                    if value.reason != RpiDepthGenerationReason::Started
                        || value.previous_generation.is_some()
                    {
                        return Err("first generation must start without a predecessor".to_owned());
                    }
                } else if value.reason != RpiDepthGenerationReason::Recovery
                    || value.previous_generation != self.current_generation
                    || self
                        .current_generation
                        .is_some_and(|prior| current <= prior)
                {
                    return Err("invalid recovery generation transition".to_owned());
                }
                self.current_generation = Some(current);
                self.snapshot_generation = None;
                self.expected_ordinal = 0;
                self.generation_metadata = Some(value.metadata);
                self.transitions = self.transitions.saturating_add(1);
                Ok(())
            }
            RpiDepthRecord::Observation(value) => self.apply_observation(value),
            RpiDepthRecord::Loss(value) => {
                if self.current_generation != Some(value.source_generation) {
                    return Err("loss belongs to an inactive generation".to_owned());
                }
                self.revoked_generation_floor = Some(
                    self.revoked_generation_floor
                        .map_or(value.source_generation, |floor| {
                            floor.max(value.source_generation)
                        }),
                );
                self.snapshot_generation = None;
                self.losses = self.losses.saturating_add(1);
                Ok(())
            }
            RpiDepthRecord::Quality(value) => {
                if self.current_generation != Some(value.identity.source_generation)
                    || value.apply_ordinal > self.expected_ordinal
                {
                    return Err("quality precedes its causal RPI state".to_owned());
                }
                self.qualities = self.qualities.saturating_add(1);
                Ok(())
            }
        }
    }

    fn apply_observation(&mut self, value: &RpiDepthObservation) -> Result<(), String> {
        let generation = value.identity().source_generation;
        if self.current_generation != Some(generation) {
            return Err("observation has no matching generation transition".to_owned());
        }
        if self
            .revoked_generation_floor
            .is_some_and(|floor| generation <= floor)
        {
            return Err("revoked generation requires a newer generation snapshot".to_owned());
        }
        if let Some(RpiDepthGenerationMetadata::Exact { grid, provenance }) =
            self.generation_metadata
            && value.grid_metadata() != Some((grid, provenance))
        {
            return Err("observation grid provenance differs from generation header".to_owned());
        }
        match value {
            RpiDepthObservation::Snapshot(snapshot) => {
                if self.snapshot_generation.is_some() || snapshot.apply_ordinal != 0 {
                    return Err("generation snapshot must be first at ordinal zero".to_owned());
                }
            }
            RpiDepthObservation::Delta(delta) => {
                if self.snapshot_generation != Some(generation) {
                    return Err("delta requires its generation snapshot first".to_owned());
                }
                let expected = self.expected_ordinal.saturating_add(1);
                if delta.apply_ordinal != expected {
                    return Err(format!(
                        "apply ordinal divergence: expected {expected}, observed {}",
                        delta.apply_ordinal
                    ));
                }
            }
        }
        match self.book.apply(value.clone()) {
            RpiDepthApplyOutcome::AppliedSnapshot => {
                self.snapshot_generation = Some(generation);
                self.expected_ordinal = 0;
            }
            RpiDepthApplyOutcome::AppliedDelta => {
                self.expected_ordinal = value.apply_ordinal();
            }
            RpiDepthApplyOutcome::StaleGeneration => {
                return Err("stale generation during RPI replay".to_owned());
            }
            RpiDepthApplyOutcome::Rejected(loss) => {
                return Err(format!("sequence divergence: {:?}", loss.cause));
            }
        }
        self.applied = self.applied.saturating_add(1);
        Ok(())
    }
}

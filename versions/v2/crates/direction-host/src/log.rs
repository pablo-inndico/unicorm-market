//! The decision log the direction scoreboard reads: one entry per
//! measurement with a reference price, bounded by `direction.log_capacity`.
use std::collections::VecDeque;

use v2_entry_signals::{Direction, Evidence, RecordedDecision};
use v2_operation_settings::OperationSnapshot;

use crate::{Call, Measurement};

struct Entry {
    at_us: u64,
    reference_price: f64,
    fused: Option<Direction>,
    votes: Vec<(&'static str, Option<Direction>)>,
}

/// Bounded log of what was measured, oldest first.
pub struct DecisionLog {
    capacity: usize,
    entries: VecDeque<Entry>,
}

impl DecisionLog {
    #[must_use]
    pub fn new(settings: &OperationSnapshot) -> Self {
        Self {
            capacity: settings.direction.host.log_capacity,
            entries: VecDeque::new(),
        }
    }

    /// Keeps `measurement`; `false` when it has no reference price and so
    /// cannot be scored.
    pub fn record(&mut self, measurement: &Measurement) -> bool {
        let Some(reference_price) = measurement.reference_price() else {
            return false;
        };
        let at_us = measurement.instant_us();
        let fused = match measurement.call() {
            Call::Side { direction, .. } => Some(direction),
            Call::NoTrade(_) => None,
        };
        let vote = |evidence: &Evidence| (evidence.piece(), evidence.vote_at(at_us));
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(Entry {
            at_us,
            reference_price,
            fused,
            votes: measurement.evidence().iter().map(vote).collect(),
        });
        true
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The fused calls, for the scoreboard.
    #[must_use]
    pub fn fused(&self) -> Vec<RecordedDecision> {
        self.decisions(|entry| entry.fused)
    }

    /// The votes of the piece called `name`, for the scoreboard; an
    /// abstention is a decision without a side.
    #[must_use]
    pub fn piece(&self, name: &str) -> Vec<RecordedDecision> {
        self.decisions(|entry| {
            let vote = entry.votes.iter().find(|(piece, _)| *piece == name);
            vote.and_then(|(_, side)| *side)
        })
    }

    fn decisions(&self, side: impl Fn(&Entry) -> Option<Direction>) -> Vec<RecordedDecision> {
        let decision = |entry: &Entry| RecordedDecision {
            at_us: entry.at_us,
            reference_price: entry.reference_price,
            side: side(entry),
        };
        self.entries.iter().map(decision).collect()
    }
}

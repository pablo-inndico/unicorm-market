//! The sides the slow pieces voted for at the previous decision instant.
//!
//! A slow piece reads ten minutes or more, yet its vote is read anew at
//! every instant: near its threshold it switches on and off second by
//! second. The state remembers which slow pieces voted and for which side,
//! so the next instant can hold that side while the reading keeps its sign
//! (`DirectionPiece::holding`, under `fusion.hold_slow_votes`).
use v2_entry_signals::{Direction, HorizonRole};

use crate::{Measurement, RollingState};

/// Slow pieces with the side each voted for, by piece name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeldVotes(pub(crate) Vec<(&'static str, Direction)>);

impl HeldVotes {
    /// The side `name` voted for at the previous instant.
    #[must_use]
    pub fn side(&self, name: &str) -> Option<Direction> {
        let found = self.0.iter().find(|(held, _)| *held == name);
        found.map(|(_, side)| *side)
    }
}

impl RollingState {
    /// Remembers the side every slow piece of `record` voted for, and
    /// forgets those that did not vote. Read at the next instant only.
    pub fn remember_votes(&mut self, record: &Measurement) {
        let now_us = record.instant_us();
        let slow = |role| matches!(role, HorizonRole::Thesis | HorizonRole::Context);
        self.held = HeldVotes(
            record
                .evidence()
                .iter()
                .filter(|item| slow(item.role()))
                .filter_map(|item| Some((item.piece(), item.vote_at(now_us)?)))
                .collect(),
        );
    }

    /// The sides the slow pieces voted for at the last remembered instant.
    #[must_use]
    pub const fn held(&self) -> &HeldVotes {
        &self.held
    }
}

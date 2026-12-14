//! The measurement beside the chain: each fusion proposal and the entry
//! its intention takes at the wall are followed for an hour.
use super::EntryFlow;
use crate::record::{Book, Instant};
use crate::{Direction, Origin};
use v2_execution_port::ExecutionPort;

impl<P: ExecutionPort> EntryFlow<P> {
    /// Follows the fusion proposal of `side` and opens its intention.
    pub(super) fn follow(&mut self, instant: &Instant, side: Direction, book: &Book<'_>) {
        self.followups.open(instant, side, book.mid);
        self.wall.intend(side, instant.at_us);
    }

    /// Lets the open intentions read the push of `instant`, after a
    /// contradicted thesis opened its own.
    pub(super) fn watch_wall(&mut self, instant: &Instant, book: &Book<'_>) {
        if let (None, Some(side)) = (instant.side, instant.thesis) {
            self.wall.intend_thesis(side, instant.at_us);
        }
        for entry in self.wall.observe(instant) {
            self.followups
                .open_from(instant, entry.entry, book.mid, Origin::Wall(entry));
        }
    }
}

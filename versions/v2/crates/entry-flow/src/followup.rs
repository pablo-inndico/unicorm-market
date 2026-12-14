//! What became of each fusion proposal over the next hour. MEASUREMENT ONLY.
//!
//! Definition: for a fusion candidate of side `d` (+1 long, -1 short) at
//! midpoint `p0`, every later valid midpoint `p` gives the signed return
//! `r = d * ln(p / p0) * 10^4` in bps. The follow-up keeps the first `r`
//! seen at or after 5, 15, 30 and 60 minutes, the most favorable and the
//! most adverse `r` of the hour with the time each was first reached, and
//! the readings of the instant it was proposed (`direction-host::Picture`,
//! the zones, the push and the state of the move). It ends at 60 minutes,
//! or earlier when the market is not seen for `max_gap_us`; then it is
//! cut and says so.
//! Rationale: the barrier outcome says only which barrier came first. To
//! learn why proposals fail, the operator needs the place they were made
//! in and the whole first hour after, for the fusion only: the clock
//! control is blind by design and is not followed.
//! Validation: unit tests on synthetic paths; it never feeds a decision.
use std::collections::VecDeque;

use v2_direction_host::{Picture, PressureRow};
use v2_runtime_core::UnixMicros;

use crate::Direction;
use crate::record::Instant;

const MINUTE_US: u64 = 60_000_000;
/// The marks returns are kept at, in minutes.
pub const MARKS_MIN: [u64; 4] = [5, 15, 30, 60];
/// Open follow-ups kept at once; the oldest is dropped beyond.
const CAPACITY: usize = 256;

/// What opened a follow-up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// The fusion proposal itself, entered at once.
    Proposal,
    /// The entry an intention took at the wall (`wall`).
    Wall(crate::WallEntry),
}

/// One fusion proposal, or the entry its intention took, and its first hour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Followup {
    pub at_us: UnixMicros,
    pub side: Direction,
    pub origin: Origin,
    pub mid: f64,
    /// Readings at the proposal.
    pub picture: Picture,
    pub ceiling_bps: Option<f64>,
    pub floor_bps: Option<f64>,
    pub push: Option<PressureRow>,
    pub continues: Option<Direction>,
    /// Signed return at each of `MARKS_MIN`, when reached.
    pub returns_bps: [Option<f64>; 4],
    /// Most favorable and most adverse signed return, and when first
    /// reached after the proposal.
    pub best_bps: f64,
    pub best_after_us: u64,
    pub worst_bps: f64,
    pub worst_after_us: u64,
    /// Exchange time it ended at.
    pub ended_at_us: UnixMicros,
    /// Ended before the hour because the market was not seen.
    pub cut: bool,
    last_seen_us: UnixMicros,
}

impl Followup {
    fn new(instant: &Instant, side: Direction, mid: f64, origin: Origin) -> Self {
        Self {
            at_us: instant.at_us,
            side,
            origin,
            mid,
            picture: instant.picture,
            ceiling_bps: instant.ceiling_bps,
            floor_bps: instant.floor_bps,
            push: instant.push,
            continues: instant.continues,
            returns_bps: [None; 4],
            best_bps: 0.0,
            best_after_us: 0,
            worst_bps: 0.0,
            worst_after_us: 0,
            ended_at_us: instant.at_us,
            cut: false,
            last_seen_us: instant.at_us,
        }
    }

    fn see(&mut self, now_us: UnixMicros, mid: f64) {
        let sign = if self.side == Direction::Up {
            1.0
        } else {
            -1.0
        };
        let r = sign * (mid / self.mid).ln() * 10_000.0;
        if !r.is_finite() {
            return;
        }
        let after = now_us.saturating_sub(self.at_us);
        for (slot, minutes) in self.returns_bps.iter_mut().zip(MARKS_MIN) {
            if slot.is_none() && after >= minutes * MINUTE_US {
                *slot = Some(r);
            }
        }
        if r > self.best_bps {
            (self.best_bps, self.best_after_us) = (r, after);
        }
        if r < self.worst_bps {
            (self.worst_bps, self.worst_after_us) = (r, after);
        }
        self.last_seen_us = now_us;
    }
}

/// The open follow-ups.
#[derive(Clone, Debug)]
pub struct Followups {
    open: VecDeque<Followup>,
    max_gap_us: u64,
}

impl Followups {
    #[must_use]
    pub fn new(max_gap_us: u64) -> Self {
        Self {
            open: VecDeque::new(),
            max_gap_us,
        }
    }

    /// Starts following a fusion proposal of `side` at midpoint `mid`.
    pub fn open(&mut self, instant: &Instant, side: Direction, mid: f64) {
        self.open_from(instant, side, mid, Origin::Proposal);
    }

    /// Starts following an entry of `side` at midpoint `mid` that `origin`
    /// opened.
    pub fn open_from(&mut self, instant: &Instant, side: Direction, mid: f64, origin: Origin) {
        if self.open.len() == CAPACITY {
            self.open.pop_front();
        }
        self.open
            .push_back(Followup::new(instant, side, mid, origin));
    }

    /// One observation at `now_us`; `mark` is the midpoint while the book
    /// is valid. Returns the follow-ups that ended.
    pub fn advance(&mut self, now_us: UnixMicros, mark: Option<f64>) -> Vec<Followup> {
        let horizon_us = MARKS_MIN[3] * MINUTE_US;
        let mut ended = Vec::new();
        let gap = self.max_gap_us;
        self.open.retain_mut(|followup| {
            if now_us <= followup.at_us {
                return true;
            }
            let blind = now_us.saturating_sub(followup.last_seen_us) > gap;
            if !blind && let Some(mid) = mark {
                followup.see(now_us, mid);
            }
            let done = now_us.saturating_sub(followup.at_us) >= horizon_us;
            if done || blind {
                followup.ended_at_us = now_us;
                followup.cut = blind && !done;
                ended.push(*followup);
                return false;
            }
            true
        });
        ended
    }
}

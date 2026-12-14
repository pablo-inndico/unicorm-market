//! The rejection memory: no side into a zone that just swallowed a large
//! push the same way.
//!
//! Definition: a rejection is a pressure reading whose push rate is at
//! least `rejection.min_push_rate` (quote per second) and whose refill
//! ratio is at least `rejection.min_refill`: the band put back at least
//! what the push took. It is kept for `rejection.memory_us`. Under
//! `rejection.brake` a long is refused while a remembered rejection of a
//! buyer push has its band's top at or above `p * (1 - tol)`, `p` the
//! midpoint now and `tol = rejection.tolerance_bps / 10^4`, so the price
//! has not cleared it; a short mirrors this against seller pushes and the
//! band's bottom.
//! Sources: a level that absorbs aggressive flow without moving marks a
//! large hidden or refilled limit order, and price tends to turn away from
//! it (Bouchaud, Bonart, Donier and Gould, 2018, "Trades, quotes and
//! prices", ch. 10 and 19; Hasbrouck, 2007, "Empirical market
//! microstructure", ch. 7).
//! Hypothesis: on 2026-12-13/14 the fusion candidates that followed, within
//! 180 s, such a rejection on their own way (push at least five times the
//! median rate) ended 15 minutes later at -16.1 bps on average (61 of 97);
//! the others at +1.3 bps.
//! Validation: the shadow run with the key on against the same market
//! without it. The threshold was read from that one night: in-sample.
use std::collections::VecDeque;

use v2_entry_signals::Direction;
use v2_operation_settings::OperationSnapshot;

use crate::plain::PressureRow;
use crate::{Call, NoCall};

/// One remembered rejection.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rejection {
    at_us: u64,
    from: i64,
    low: f64,
    high: f64,
}

/// The rejections of the last `rejection.memory_us`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RejectionMemory {
    recent: VecDeque<Rejection>,
}

impl RejectionMemory {
    /// Remembers `row`, read at `now_us`, when it is a rejection.
    pub fn add(&mut self, row: Option<PressureRow>, now_us: u64, settings: &OperationSnapshot) {
        let keys = &settings.direction.rejection;
        while self
            .recent
            .front()
            .is_some_and(|old| old.at_us + keys.memory_us < now_us)
        {
            self.recent.pop_front();
        }
        let Some(row) = row else { return };
        let strong = row.push_rate >= keys.min_push_rate;
        let held = row
            .refill_ratio
            .is_some_and(|ratio| ratio >= keys.min_refill);
        if strong
            && held
            && row.from != 0
            && self.recent.back().is_none_or(|last| last.at_us < now_us)
        {
            self.recent.push_back(Rejection {
                at_us: now_us,
                from: row.from,
                low: row.low_price,
                high: row.high_price,
            });
        }
    }

    /// Whether a remembered rejection still stands in the way of
    /// `direction` at `price` and `now_us`.
    #[must_use]
    pub fn blocks(
        &self,
        direction: Direction,
        price: f64,
        now_us: u64,
        settings: &OperationSnapshot,
    ) -> bool {
        let keys = &settings.direction.rejection;
        let tol = keys.tolerance_bps / 10_000.0;
        self.recent
            .iter()
            .filter(|old| old.at_us + keys.memory_us >= now_us)
            .any(|old| match direction {
                Direction::Up => old.from > 0 && old.high >= price * (1.0 - tol),
                Direction::Down => old.from < 0 && old.low <= price * (1.0 + tol),
            })
    }
}

impl crate::RollingState {
    /// Remembers the pressure `record` read. Read at the next instant only.
    pub fn remember_rejection(
        &mut self,
        record: &crate::Measurement,
        settings: &OperationSnapshot,
    ) {
        self.rejections
            .add(record.pressure(), record.instant_us(), settings);
    }

    /// The sides the rejection memory stands against at `now_us`:
    /// `(long, short)`.
    #[must_use]
    pub(crate) fn rejected(
        &self,
        price: Option<f64>,
        now_us: u64,
        settings: &OperationSnapshot,
    ) -> (bool, bool) {
        price.map_or((false, false), |price| {
            (
                self.rejections
                    .blocks(Direction::Up, price, now_us, settings),
                self.rejections
                    .blocks(Direction::Down, price, now_us, settings),
            )
        })
    }
}

/// `call`, or no side when a fresh rejection stands in its way.
#[must_use]
pub(crate) fn rejected(call: Call, blocked: (bool, bool), settings: &OperationSnapshot) -> Call {
    let Call::Side { direction, .. } = call else {
        return call;
    };
    let hit = match direction {
        Direction::Up => blocked.0,
        Direction::Down => blocked.1,
    };
    if settings.direction.rejection.brake && hit {
        Call::NoTrade(NoCall::ZoneRejected)
    } else {
        call
    }
}

#[cfg(test)]
#[path = "rejection_spec.rs"]
mod spec;

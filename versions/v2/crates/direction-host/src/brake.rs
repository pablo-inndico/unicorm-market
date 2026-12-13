//! The absorption brake: no side into a zone that puts back what it loses.
//!
//! Definition: under `zones.absorb_brake`, a side is refused while the
//! price pushes that way into a band (`direction-host::pressure`: buyers up
//! for a long, sellers down for a short) whose refill ratio is at least one.
//! Source: resilience of the book, Obizhaeva and Wang (2013).
//! Hypothesis and validation: on the shadow run of 2026-12-13, 72 decided
//! pushes into bands with refill ratio at least one turned back 3 bps
//! within five minutes 67 % of the time, against 37 % of 70 pushes into
//! bands whose orders were pulled (`v2-flow-report` ZONE TOUCHES). The
//! brake is measured by the same report on runs it did not see.
use v2_entry_signals::Direction;
use v2_operation_settings::OperationSnapshot;

use crate::plain::PressureRow;
use crate::{Call, NoCall};

/// `call`, or no side when it pushes into a band that absorbs.
#[must_use]
pub(crate) fn absorbed(
    call: Call,
    pressure: Option<PressureRow>,
    settings: &OperationSnapshot,
) -> Call {
    let Call::Side { direction, .. } = call else {
        return call;
    };
    let toward = match direction {
        Direction::Up => 1,
        Direction::Down => -1,
    };
    let absorbing = pressure.is_some_and(|row| {
        row.from == toward && row.refill_ratio.is_some_and(|ratio| ratio >= 1.0)
    });
    if settings.direction.zones.absorb_brake && absorbing {
        Call::NoTrade(NoCall::ZoneAbsorbs)
    } else {
        call
    }
}

#[cfg(test)]
#[path = "brake_spec.rs"]
mod spec;

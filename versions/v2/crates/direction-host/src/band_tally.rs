//! What one price band remembers of the day, in slots of exchange time.
//!
//! The zone memory `zones.memory_us` is cut into `SLOTS` equal slots; a
//! band keeps one `Slot` per slot and drops the oldest when the clock
//! enters a new one, so it remembers between `(SLOTS - 1) / SLOTS` of the
//! window and the whole window: 22 to 24 hours by default. A band is 576
//! bytes; with `direction.band_capacity` bands (512 by default) the whole
//! memory is at most 512 x 576 B = 288 KiB plus the keys of the map.
use v2_entry_signals::units::QuoteAmount;

/// Slots a band keeps.
pub(crate) const SLOTS: usize = 12;

/// What happened at a band inside one slot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Slot {
    pub(crate) traded: QuoteAmount,
    pub(crate) liquidated: QuoteAmount,
    /// Aggressor notional that pushed into the band on visits that held.
    pub(crate) absorbed: QuoteAmount,
    pub(crate) held: u32,
    pub(crate) broken: u32,
    /// Sum over the tested visits of the share of the hits replaced.
    pub(crate) refilled: f64,
    /// Visits whose replaced share was read.
    pub(crate) refill_visits: u32,
    /// Facing depth withdrawn near the price without trading
    /// (`direction-host::pulled`).
    pub(crate) pulled: QuoteAmount,
}

/// The slots of one band, newest first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Tally {
    slots: [Slot; SLOTS],
}

impl Tally {
    /// The slot of the present.
    pub(crate) fn now(&mut self) -> &mut Slot {
        &mut self.slots[0]
    }

    /// Enters a new slot: the oldest is forgotten.
    pub(crate) fn roll(&mut self) {
        self.slots.rotate_right(1);
        self.slots[0] = Slot::default();
    }

    /// Everything still remembered.
    pub(crate) fn sum(&self) -> Slot {
        self.slots.iter().fold(Slot::default(), |sum, slot| Slot {
            traded: sum.traded + slot.traded,
            liquidated: sum.liquidated + slot.liquidated,
            absorbed: sum.absorbed + slot.absorbed,
            held: sum.held.saturating_add(slot.held),
            broken: sum.broken.saturating_add(slot.broken),
            refilled: sum.refilled + slot.refilled,
            refill_visits: sum.refill_visits.saturating_add(slot.refill_visits),
            pulled: sum.pulled + slot.pulled,
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

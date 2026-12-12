//! Bounded reordering of several event lanes onto the exchange event clock.
use std::collections::BTreeMap;

use crate::{DurationMicros, MarketEvent, UnixMicros};

/// Why a merge could not be configured.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MergeConfigError {
    NoLanes,
    ZeroHold,
    ZeroCapacity,
}

/// One event leaving the merge.
#[derive(Clone, Debug, PartialEq)]
pub struct MergedEvent<T = ()> {
    /// Context frozen with this accepted event.
    pub context: T,
    pub event: MarketEvent,
    /// The event is older than one already released.
    pub late: bool,
}

/// Releases events of several lanes in exchange-time order.
///
/// An event is ready when every lane has already delivered an event at least
/// as recent (the watermark), or when the newest event seen is `max_hold_us`
/// ahead of it, so a quiet lane delays the others by a bounded time only.
/// Order inside one lane is never changed: an event is keyed by the later of
/// its own exchange time and the key of its lane predecessor. Nothing is
/// dropped; an event older than one already released leaves flagged `late`.
pub struct EventTimeMerge<T = ()> {
    held: BTreeMap<(UnixMicros, u64), (MarketEvent, T)>,
    lane_keys: Vec<UnixMicros>,
    max_hold_us: DurationMicros,
    capacity: usize,
    next_arrival: u64,
    last_released_us: UnixMicros,
    late_events: u64,
    forced_releases: u64,
}

impl EventTimeMerge {
    /// Construct a merge for events without additional context.
    pub fn new(
        lanes: usize,
        max_hold_us: DurationMicros,
        capacity: usize,
    ) -> Result<Self, MergeConfigError> {
        Self::with_context(lanes, max_hold_us, capacity)
    }
    /// Offer an event without an attached context.
    pub fn push(&mut self, lane: usize, event: MarketEvent) {
        self.push_with(lane, event, ());
    }
}

impl<T> EventTimeMerge<T> {
    /// `lanes` independent sources, each already in its own order.
    pub fn with_context(
        lanes: usize,
        max_hold_us: DurationMicros,
        capacity: usize,
    ) -> Result<Self, MergeConfigError> {
        if lanes == 0 {
            return Err(MergeConfigError::NoLanes);
        }
        if max_hold_us == 0 {
            return Err(MergeConfigError::ZeroHold);
        }
        if capacity == 0 {
            return Err(MergeConfigError::ZeroCapacity);
        }
        Ok(Self {
            held: BTreeMap::new(),
            lane_keys: vec![0; lanes],
            max_hold_us,
            capacity,
            next_arrival: 0,
            last_released_us: 0,
            late_events: 0,
            forced_releases: 0,
        })
    }

    /// Accepts the next event of `lane`. Panics on a lane that was not configured.
    pub fn push_with(&mut self, lane: usize, event: MarketEvent, context: T) {
        assert!(lane < self.lane_keys.len(), "unknown merge lane {lane}");
        let key = event.exchange_time_us().max(self.lane_keys[lane]);
        self.lane_keys[lane] = key;
        self.held.insert((key, self.next_arrival), (event, context));
        self.next_arrival += 1;
    }

    /// The earliest held event, if it is ready or the buffer is over capacity.
    pub fn pop_ready(&mut self) -> Option<MergedEvent<T>> {
        let (&(key, _), _) = self.held.first_key_value()?;
        let watermark = self.lane_keys.iter().copied().min().unwrap_or(0);
        let newest = self.lane_keys.iter().copied().max().unwrap_or(0);
        let ready = key <= watermark || newest.saturating_sub(key) >= self.max_hold_us;
        if !ready {
            if self.held.len() <= self.capacity {
                return None;
            }
            self.forced_releases += 1;
        }
        self.pop_oldest()
    }

    /// The earliest held event, ready or not: for an idle flush or shutdown.
    pub fn pop_oldest(&mut self) -> Option<MergedEvent<T>> {
        let ((key, _), (event, context)) = self.held.pop_first()?;
        let late = key < self.last_released_us;
        if late {
            self.late_events += 1;
        } else {
            self.last_released_us = key;
        }
        Some(MergedEvent {
            event,
            late,
            context,
        })
    }

    /// Events waiting for release.
    #[must_use]
    pub fn held(&self) -> usize {
        self.held.len()
    }

    /// Events released after a later one.
    #[must_use]
    pub fn late_events(&self) -> u64 {
        self.late_events
    }

    /// Events released before they were ready because the buffer was full.
    #[must_use]
    pub fn forced_releases(&self) -> u64 {
        self.forced_releases
    }
}

#[cfg(test)]
#[path = "event_time_merge_spec.rs"]
mod spec;

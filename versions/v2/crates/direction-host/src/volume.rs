//! The volume of the thesis window against the running level of the day.
//!
//! Definition: with `V(t)` the aggressor notional traded up to `t`, in
//! quote units, the rate of the thesis window is
//! `(V(now) - V(now - thesis)) / thesis` and the level is the rate since
//! the oldest mark still inside `volume.level_window_us`:
//! `(V(now) - V(oldest)) / (now - oldest)`. `ratio = window rate / level`.
//! No ratio is stated until the marks span `volume.min_level_us`.
//! Units: quote and microseconds in, a ratio out (1 is a usual window).
//! Rationale: a side read while almost nothing trades is read on too
//! little; the filter refuses it and never names a side, so it is neutral
//! between up and down by construction. The level is the day's own:
//! nothing older than the window is remembered. Thresholds are
//! hypotheses. Memory: one mark a minute, so at most `window / minute + 1`.
use std::collections::VecDeque;

use v2_entry_signals::units::{DurationMicros, QuoteAmount, Ratio, UnixMicros};
use v2_operation_settings::{OperationSnapshot, VolumeSettings};

use crate::{Call, NoCall};

const MARK_US: DurationMicros = 60_000_000;

/// Marks of the cumulative traded notional, one a minute.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VolumeLevel {
    keys: VolumeSettings,
    marks: VecDeque<(UnixMicros, QuoteAmount)>,
}

impl VolumeLevel {
    pub(crate) fn new(settings: &OperationSnapshot) -> Self {
        Self {
            keys: settings.direction.volume,
            marks: VecDeque::new(),
        }
    }

    /// Offers the cumulative notional at `at_us`.
    pub(crate) fn mark(&mut self, at_us: UnixMicros, cumulative: QuoteAmount) {
        let early = |(last, _): &(u64, f64)| at_us < last.saturating_add(MARK_US);
        if !cumulative.is_finite() || self.marks.back().is_some_and(early) {
            return;
        }
        self.marks.push_back((at_us, cumulative));
        let oldest = at_us.saturating_sub(self.keys.level_window_us);
        while self.marks.front().is_some_and(|(at, _)| *at < oldest) {
            self.marks.pop_front();
        }
    }

    /// The ratio at `now_us`, with `cumulative` traded so far and
    /// `window_quote` of it inside a thesis window of `thesis_us`.
    pub(crate) fn ratio(
        &self,
        now_us: UnixMicros,
        cumulative: QuoteAmount,
        window_quote: QuoteAmount,
        thesis_us: DurationMicros,
    ) -> Option<Ratio> {
        let oldest_kept = now_us.saturating_sub(self.keys.level_window_us);
        let (since_us, then) = *self.marks.iter().find(|(at, _)| *at >= oldest_kept)?;
        let span_us = now_us.saturating_sub(since_us);
        if span_us < self.keys.min_level_us || span_us == 0 || thesis_us == 0 {
            return None;
        }
        let level = (cumulative - then) / span_us as f64;
        let ratio = (window_quote / thesis_us as f64) / level;
        (level > 0.0 && ratio.is_finite() && ratio >= 0.0).then_some(ratio)
    }

    /// The marks, oldest first.
    pub(crate) fn all_marks(&self) -> impl Iterator<Item = &(UnixMicros, QuoteAmount)> {
        self.marks.iter()
    }

    #[cfg(test)]
    pub(crate) fn marks(&self) -> usize {
        self.marks.len()
    }
}

impl crate::RollingState {
    /// Traded volume of the last `thesis_us` over the level of the day;
    /// `None` until the grid covers the window and the level its history.
    pub(crate) fn volume_ratio(
        &self,
        now_us: UnixMicros,
        thesis_us: DurationMicros,
    ) -> Option<Ratio> {
        let (before, after) = self.grid.span(now_us, thesis_us)?;
        let total = |sample: &crate::grid::Sample| sample.flow.buy_quote + sample.flow.sell_quote;
        let window = total(&after) - total(&before);
        self.volume.ratio(now_us, total(&after), window, thesis_us)
    }
}

/// The call after the volume filter: a named side is refused when the
/// ratio is known and below `volume.min_ratio`. It never names a side.
pub(crate) fn quiet(call: Call, ratio: Option<Ratio>, settings: &OperationSnapshot) -> Call {
    let low = ratio.is_some_and(|ratio| ratio < settings.direction.volume.min_ratio);
    if low && matches!(call, Call::Side { .. }) {
        Call::NoTrade(NoCall::VolumeTooLow)
    } else {
        call
    }
}

#[cfg(test)]
#[path = "volume_spec.rs"]
mod spec;

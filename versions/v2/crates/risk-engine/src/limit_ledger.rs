//! Limit ledger: realized result per UTC day and ISO week, and breaker latches.
//! A breaker blocks entries only; it never acts on an open position.
use crate::entry_rules::QUOTE_EPSILON;
use v2_risk_contracts::{BreakerPolicy, LimitLedgerSnapshot};
use v2_runtime_core::{QuoteAmount, UnixMicros};

/// The weekly breaker can only be reset with the session closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResetRefused;

/// Bounded engine-owned state, updated on every position close.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitLedger {
    restored: bool,
    day: u64,
    week: u64,
    day_stops: u32,
    day_realized_quote: QuoteAmount,
    week_realized_quote: QuoteAmount,
    reference_margin_quote: QuoteAmount,
    weekly_latched: bool,
    reconciliation_open: bool,
}

const DAY_US: u64 = 86_400_000_000;

/// UTC natural day index.
fn day_of(now_us: UnixMicros) -> u64 {
    now_us / DAY_US
}
/// ISO week index: weeks start on Monday (1970-01-01 was a Thursday).
fn week_of(now_us: UnixMicros) -> u64 {
    (day_of(now_us) + 3) / 7
}

impl LimitLedger {
    fn start(restored: bool, reference_margin_quote: QuoteAmount, now_us: UnixMicros) -> Self {
        Self {
            restored,
            day: day_of(now_us),
            week: week_of(now_us),
            day_stops: 0,
            day_realized_quote: 0.0,
            week_realized_quote: 0.0,
            reference_margin_quote,
            weekly_latched: false,
            reconciliation_open: false,
        }
    }
    /// Ledger restored with certainty for the current period.
    pub fn restored(reference_margin_quote: QuoteAmount, now_us: UnixMicros) -> Self {
        Self::start(true, reference_margin_quote, now_us)
    }
    /// Ledger that could not be restored: daily and weekly breakers start open.
    pub fn unrestored(reference_margin_quote: QuoteAmount, now_us: UnixMicros) -> Self {
        Self::start(false, reference_margin_quote, now_us)
    }
    fn roll(&mut self, now_us: UnixMicros) {
        if day_of(now_us) > self.day {
            self.day = day_of(now_us);
            self.day_stops = 0;
            self.day_realized_quote = 0.0;
        }
        if week_of(now_us) > self.week {
            self.week = week_of(now_us);
            self.week_realized_quote = 0.0;
        }
    }
    /// Records one closed position from its fill, not from its intent.
    /// Unrealized results never count: the open loss is bounded by the stop.
    pub fn record_close(
        &mut self,
        now_us: UnixMicros,
        realized_quote: QuoteAmount,
        closed_by_stop: bool,
        policy: &BreakerPolicy,
    ) {
        self.roll(now_us);
        self.day_stops += u32::from(closed_by_stop);
        self.day_realized_quote += realized_quote;
        self.week_realized_quote += realized_quote;
        let limit = policy.weekly_loss_fraction * self.reference_margin_quote;
        if self.week_realized_quote <= -limit + QUOTE_EPSILON {
            self.weekly_latched = true;
        }
    }
    pub fn record_reconciliation_divergence(&mut self) {
        self.reconciliation_open = true;
    }
    pub fn operator_confirm_restored(&mut self) {
        self.restored = true;
    }
    pub fn operator_clear_reconciliation(&mut self) {
        self.reconciliation_open = false;
    }
    /// Explicit operator action, accepted only with the session closed.
    pub fn operator_reset_weekly(&mut self, session_open: bool) -> Result<(), ResetRefused> {
        if session_open {
            return Err(ResetRefused);
        }
        self.weekly_latched = false;
        Ok(())
    }
    /// View for the rules at `now_us`, after day and week rollover.
    pub fn snapshot(&mut self, now_us: UnixMicros) -> LimitLedgerSnapshot {
        self.roll(now_us);
        LimitLedgerSnapshot {
            restored: self.restored,
            day_stops: self.day_stops,
            day_realized_quote: self.day_realized_quote,
            week_realized_quote: self.week_realized_quote,
            reference_margin_quote: self.reference_margin_quote,
            weekly_latched: self.weekly_latched,
            reconciliation_open: self.reconciliation_open,
        }
    }
}

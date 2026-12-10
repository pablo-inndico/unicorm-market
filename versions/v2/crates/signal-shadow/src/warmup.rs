//! Warm-up: no entry is offered to Risk, real or measured, until the
//! process has the history the decision rests on.
//!
//! Rule: a candidate is only recorded and tracked while any of these is
//! missing: `live_secs` of continuous live observation by this process
//! (never less than the volatility window, so the barriers are complete),
//! the hourly range position, the hourly trend. A restart starts the live
//! count again: restored history describes the past, not the feed's
//! present health. The requirements are `WarmupSettings`.
use v2_operation_settings::WarmupSettings;
use v2_runtime_core::UnixMicros;

/// What the process knows at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarmupFacts {
    /// Continuous live observation so far.
    pub live_us: u64,
    pub range_known: bool,
    pub trend_known: bool,
}

/// The first history still missing, or `None` when the system may operate.
pub fn warming(settings: &WarmupSettings, facts: &WarmupFacts) -> Option<&'static str> {
    if facts.live_us < settings.live_secs * 1_000_000 {
        Some("live-observation")
    } else if settings.require_range && !facts.range_known {
        Some("hourly-range")
    } else if settings.require_trend && !facts.trend_known {
        Some("hourly-trend")
    } else {
        None
    }
}

/// Detects a feed that went silent without failing: alive, reconnecting,
/// delivering nothing. The limit is `CadenceSettings::feed_stall_secs`.
#[derive(Clone, Copy, Debug)]
pub struct StallWatch {
    limit_us: u64,
    last_us: UnixMicros,
}

impl StallWatch {
    pub fn new(limit_us: u64, now_us: UnixMicros) -> Self {
        Self {
            limit_us,
            last_us: now_us,
        }
    }
    /// The feed delivered something at `now_us`.
    pub fn heard(&mut self, now_us: UnixMicros) {
        self.last_us = now_us;
    }
    pub fn stalled(&self, now_us: UnixMicros) -> bool {
        now_us.saturating_sub(self.last_us) > self.limit_us
    }
}

/// Measures continuous live observation of a fresh, valid book.
#[derive(Clone, Copy, Debug)]
pub struct LiveClock {
    max_gap_us: u64,
    since_us: Option<UnixMicros>,
    last_us: UnixMicros,
}

impl LiveClock {
    /// `max_gap_us`: longest blind interval that does not restart the count.
    pub fn new(max_gap_us: u64) -> Self {
        Self {
            max_gap_us,
            since_us: None,
            last_us: 0,
        }
    }
    fn blind(&self, now_us: UnixMicros) -> bool {
        now_us.saturating_sub(self.last_us) > self.max_gap_us
    }
    /// A fresh, valid book was seen at `now_us`.
    pub fn observe(&mut self, now_us: UnixMicros) {
        if self.since_us.is_none() || self.blind(now_us) {
            self.since_us = Some(now_us);
        }
        self.last_us = now_us;
    }
    /// Zero until the first observation and after a long blind interval.
    pub fn live_us(&self, now_us: UnixMicros) -> u64 {
        match self.since_us {
            Some(since) if !self.blind(now_us) => now_us.saturating_sub(since),
            _ => 0,
        }
    }
}

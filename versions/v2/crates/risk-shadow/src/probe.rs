//! Test entry trigger for the shadow. It is NOT a signal: it alternates
//! sides on a fixed cooldown so the Risk pipeline sees both directions.
use v2_risk_contracts::TradeSide;
use v2_runtime_core::{DurationMicros, UnixMicros};

/// Alternating-side probe with a cooldown between attempts.
#[derive(Clone, Copy, Debug)]
pub struct EntryProbe {
    cooldown_us: DurationMicros,
    next_side: TradeSide,
    ready_at_us: Option<UnixMicros>,
}

impl EntryProbe {
    pub fn new(cooldown_us: DurationMicros, first_at_us: UnixMicros) -> Self {
        Self {
            cooldown_us,
            next_side: TradeSide::Long,
            ready_at_us: Some(first_at_us),
        }
    }
    /// The side to attempt now, if the probe is armed and due. Disarms until
    /// `rearm` is called with the outcome time.
    pub fn poll(&mut self, now_us: UnixMicros) -> Option<TradeSide> {
        if now_us < self.ready_at_us? {
            return None;
        }
        self.ready_at_us = None;
        let side = self.next_side;
        self.next_side = match side {
            TradeSide::Long => TradeSide::Short,
            TradeSide::Short => TradeSide::Long,
        };
        Some(side)
    }
    /// Arms the next attempt one cooldown after a close, veto or failure.
    pub fn rearm(&mut self, now_us: UnixMicros) {
        self.ready_at_us = Some(now_us.saturating_add(self.cooldown_us));
    }
}

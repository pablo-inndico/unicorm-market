//! One shadow position whose size follows the conviction. MEASUREMENT
//! ONLY: nothing is offered to the venue.
//!
//! Definition, with `r` the rank of the conviction's size in its day and
//! `c` its signed value (`entry-flow::conviction`), and
//! `f(r) = clamp((r - enter_quantile) / (full_quantile - enter_quantile), 0, 1)`:
//! - flat, after `exposure.cooldown_us` since the last close and once the
//!   conviction has `exposure.min_history_us` of day: when
//!   `r >= exposure.enter_quantile`, open on the side of `c` with
//!   `max(step, floor_step(cap * f(r)))`;
//! - open on side `d`, with `m` the median of the day's `|c|`: when
//!   `d * c <= -exposure.exit_multiple * m`, close it all; else the target
//!   is `floor_step(cap * f(r))` when `c` leans `d`, one step otherwise,
//!   never under one step. The size moves to the target only when the
//!   target is at least `exposure.band_share * cap` away (a no-trade band)
//!   and `exposure.min_change_us` passed; a reduction never waits for Risk.
//! - an open or an increase needs Risk's leave (`RiskGate`): the risk role
//!   does not lean against the side, and Entry Risk's market rules pass
//!   (book not stale, spread not wider than its limit), and the expected
//!   move pays `exposure.room_cost_multiple` taker round trips.
//! - every change pays the taker fee on the notional it changes; a
//!   reduction realises `d * (mid / average entry - 1)` on what it sells.
//!
//! Source: size in proportion to the forecast edge and resize as the
//! information changes (Grinold and Kahn (2000), "Active Portfolio
//! Management", ch. 14 and 16); cut exposure as the evidence weakens, not
//! at a fixed stop (two-layer-edge plan E2/E3). The no-trade band: with
//! costs on every change, the best policy trades toward the target only
//! when it is far enough from the position held (Davis and Norman (1990),
//! Mathematics of Operations Research 15(4); Gârleanu and Pedersen
//! (2013), Journal of Finance 68(6)). The first run without it paid 2.18
//! USDT of fees for 0.60 USDT of gross loss in 16 changes (2026-12-14).
//! Hypothesis: following the conviction loses less on the wrong side and
//! keeps the right side longer than the supervisor's rules. Validation:
//! the journal's net USDT per day against the supervisor on later days.
use v2_operation_settings::ExposureSettings;
use v2_runtime_core::UnixMicros;

use crate::{ConvictionReading, Direction};

/// What Risk says of an increase at one instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RiskGate {
    /// Net of the risk role; positive leans up.
    pub role_net: Option<f64>,
    /// Entry Risk's market rules block any increase now.
    pub market_blocked: bool,
    /// The expected move does not pay `exposure.room_cost_multiple`
    /// round trips (`entry-flow::activity`), or is unknown.
    pub no_room: bool,
}

impl RiskGate {
    fn blocks(self, side: Direction) -> bool {
        self.market_blocked
            || self.no_room
            || self.role_net.is_some_and(|net| net * way(side) < 0.0)
    }
}

/// What a change did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    Opened,
    Added,
    Reduced,
    Closed,
}

/// One change of the shadow position, with the position after it.
#[derive(Clone, Debug, PartialEq)]
pub struct ExposureChange {
    pub kind: ChangeKind,
    pub side: Direction,
    pub at_us: UnixMicros,
    pub mid: f64,
    pub opened_at_us: UnixMicros,
    /// Notional before and after, quote currency.
    pub before_quote: f64,
    pub after_quote: f64,
    /// Largest notional the position reached.
    pub peak_quote: f64,
    pub average_entry: f64,
    /// Since the open: realised gross, fees paid, and their net.
    pub realised_quote: f64,
    pub fees_quote: f64,
    /// Gross of what is still open, at `mid`.
    pub unrealised_quote: f64,
    pub conviction: f64,
    pub rank: Option<f64>,
    /// The readings that weighed most, largest `|z|` first.
    pub scores: Vec<(&'static str, f64)>,
    /// How much the price moved at the change (`entry-flow::activity`).
    pub activity: Option<crate::ActivityReading>,
}

#[derive(Clone, Copy, Debug)]
struct Open {
    side: Direction,
    opened_at_us: UnixMicros,
    notional: f64,
    peak: f64,
    average_entry: f64,
    realised: f64,
    fees: f64,
    changed_at_us: UnixMicros,
}

const fn way(side: Direction) -> f64 {
    match side {
        Direction::Up => 1.0,
        Direction::Down => -1.0,
    }
}

/// The exposure manager.
#[derive(Clone, Debug)]
pub struct Exposure {
    keys: ExposureSettings,
    taker_fee_bps: f64,
    open: Option<Open>,
    closed_at_us: Option<UnixMicros>,
}

impl Exposure {
    #[must_use]
    pub const fn new(keys: ExposureSettings, taker_fee_bps: f64) -> Self {
        Self {
            keys,
            taker_fee_bps,
            open: None,
            closed_at_us: None,
        }
    }

    fn steps(&self, notional: f64) -> f64 {
        let step = self.keys.step_quote;
        (notional / step).floor() * step
    }

    fn fraction(&self, rank: f64) -> f64 {
        let span = (self.keys.full_quantile - self.keys.enter_quantile).max(1e-9);
        ((rank - self.keys.enter_quantile) / span).clamp(0.0, 1.0)
    }

    fn fee(&self, notional: f64) -> f64 {
        self.taker_fee_bps / 10_000.0 * notional.abs()
    }

    /// One instant at `mid` with its `reading` and the risk role's net.
    pub fn observe(
        &mut self,
        at_us: UnixMicros,
        mid: f64,
        reading: &ConvictionReading,
        risk: RiskGate,
    ) -> Option<ExposureChange> {
        if !self.keys.enabled || !mid.is_finite() || mid <= 0.0 {
            return None;
        }
        let (c, rank) = (reading.value, reading.rank?);
        let grown = reading.history_us >= self.keys.min_history_us;
        let Some(mut open) = self.open else {
            let cooled = self
                .closed_at_us
                .is_none_or(|closed| at_us >= closed.saturating_add(self.keys.cooldown_us));
            if !cooled || !grown || rank < self.keys.enter_quantile || c == 0.0 {
                return None;
            }
            let side = if c > 0.0 {
                Direction::Up
            } else {
                Direction::Down
            };
            if risk.blocks(side) {
                return None;
            }
            let notional = self
                .steps(self.keys.cap_quote * self.fraction(rank))
                .max(self.keys.step_quote);
            let open = Open {
                side,
                opened_at_us: at_us,
                notional,
                peak: notional,
                average_entry: mid,
                realised: 0.0,
                fees: self.fee(notional),
                changed_at_us: at_us,
            };
            self.open = Some(open);
            return Some(self.change(ChangeKind::Opened, &open, 0.0, at_us, mid, reading));
        };
        let d = way(open.side);
        let before = open.notional;
        let exit = reading.typical? * self.keys.exit_multiple;
        let target = if d * c <= -exit {
            0.0
        } else if d * c > 0.0 {
            self.steps(self.keys.cap_quote * self.fraction(rank))
                .max(self.keys.step_quote)
        } else {
            self.keys.step_quote
        };
        let closing = target == 0.0;
        let due = at_us >= open.changed_at_us.saturating_add(self.keys.min_change_us);
        let against = risk.blocks(open.side) || !grown;
        let band = self.keys.band_share * self.keys.cap_quote;
        let kind = if closing {
            ChangeKind::Closed
        } else if target >= before + band && due && !against {
            ChangeKind::Added
        } else if target <= before - band && due {
            ChangeKind::Reduced
        } else {
            return None;
        };
        let delta = target - before;
        if delta < 0.0 {
            open.realised += -delta * d * (mid / open.average_entry - 1.0);
        } else {
            open.average_entry = (open.average_entry * before + mid * delta) / target;
        }
        open.fees += self.fee(delta);
        open.notional = target;
        open.peak = open.peak.max(target);
        open.changed_at_us = at_us;
        let change = self.change(kind, &open, before, at_us, mid, reading);
        if closing {
            self.open = None;
            self.closed_at_us = Some(at_us);
        } else {
            self.open = Some(open);
        }
        Some(change)
    }

    fn change(
        &self,
        kind: ChangeKind,
        open: &Open,
        before: f64,
        at_us: UnixMicros,
        mid: f64,
        reading: &ConvictionReading,
    ) -> ExposureChange {
        let d = way(open.side);
        ExposureChange {
            kind,
            side: open.side,
            at_us,
            mid,
            opened_at_us: open.opened_at_us,
            before_quote: before,
            after_quote: open.notional,
            peak_quote: open.peak,
            average_entry: open.average_entry,
            realised_quote: open.realised,
            fees_quote: open.fees,
            unrealised_quote: open.notional * d * (mid / open.average_entry - 1.0),
            conviction: reading.value,
            rank: reading.rank,
            scores: reading.scores.iter().take(6).copied().collect(),
            activity: None,
        }
    }
}

#[cfg(test)]
#[path = "exposure_spec.rs"]
mod spec;

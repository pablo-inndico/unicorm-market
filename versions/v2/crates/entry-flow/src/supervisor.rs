//! One shadow position at a time, managed until it closes. MEASUREMENT ONLY.
//!
//! Definition: while flat, the first fusion side opens a shadow position
//! of side `d` (+1 long, -1 short) at midpoint `p0`, whatever Risk said.
//! At every later instant with midpoint `p` its result is
//! `r = d * ln(p / p0) * 10^4` bps. A push is strong at
//! `push_multiple` times the median push rate of the last
//! `rate_window_us`. The position closes, first rule that holds:
//! 1. `Absorbed`: a strong push from `d` meets a band that refills at
//!    least `absorb_refill` and `r >= take_cost_multiple * c`, where `c`
//!    is the taker round trip: the move in favor is spent;
//! 2. `BehindGave`: a strong push against `d` meets a band that pulls
//!    (refill below zero) and `r <= -protect_cost_multiple * c`;
//! 3. `Stop`: `r <= -stop_sigmas * sigma`, the volatility at the entry;
//! 4. `Deadline`: `max_hold_us` after the entry.
//!
//! A fusion side while it is open does not open another: the same side
//! counts as a reinforcement, the other side as a contradiction.
//! Hypothesis: on 2026-12-14 the fusion shorts of 17:23 and 17:24 Madrid
//! closed by rule 1 at 17:26:12 for +31.6 bps gross, before the price
//! came back to the entry; the shorts proposed after the first one were
//! the same idea entered worse.
//! Source: refill under aggressive flow as the sign a level holds
//! (Bouchaud, Bonart, Donier and Gould, 2018, "Trades, quotes and
//! prices", ch. 18).
//! Validation: unit tests on synthetic paths; the shadow runs compare it
//! with the static barriers. Rule 2's loss floor was set after seeing the
//! 17:23 case, so only later cases judge it.
use std::collections::VecDeque;

use v2_operation_settings::SupervisorSettings;
use v2_runtime_core::UnixMicros;

use crate::Direction;
use crate::record::Instant;

/// Why a shadow position closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitReason {
    Absorbed,
    BehindGave,
    Stop,
    Deadline,
}

/// The open shadow position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowPosition {
    pub side: Direction,
    pub opened_at_us: UnixMicros,
    pub entry_mid: f64,
    /// Emergency stop distance, bps.
    pub stop_bps: f64,
    pub best_bps: f64,
    pub worst_bps: f64,
    /// Fusion sides seen while open: the same and the other.
    pub reinforced: u32,
    pub contradicted: u32,
    /// Notional the shadow position stands for, quote currency.
    pub notional_quote: f64,
    /// Taker round trip charged at the close, bps.
    pub cost_bps: f64,
    /// Why it opened, when the caller told.
    pub cause: Option<crate::Cause>,
}

/// A shadow position that closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowClose {
    pub position: ShadowPosition,
    pub closed_at_us: UnixMicros,
    pub exit_mid: f64,
    /// Result before costs, bps: positive is a gain.
    pub result_bps: f64,
    pub reason: ExitReason,
    /// The readings of the instant it closed at.
    pub exit: crate::Readings,
}

impl ShadowClose {
    /// The result after the taker round trip, bps: positive is a gain.
    #[must_use]
    pub fn net_bps(&self) -> f64 {
        self.result_bps - self.position.cost_bps
    }

    /// The result before costs on the position's notional, quote currency.
    #[must_use]
    pub fn gross_quote(&self) -> f64 {
        self.result_bps / 10_000.0 * self.position.notional_quote
    }

    /// The taker round trip on the position's notional, quote currency.
    #[must_use]
    pub fn cost_quote(&self) -> f64 {
        self.position.cost_bps / 10_000.0 * self.position.notional_quote
    }

    /// The net result on the position's notional, quote currency.
    #[must_use]
    pub fn net_quote(&self) -> f64 {
        self.net_bps() / 10_000.0 * self.position.notional_quote
    }
}

/// What the supervisor tells the log. Both variants carry the readings
/// of their instant, so neither is small; it stays `Copy`.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Supervised {
    Opened(ShadowPosition),
    Closed(ShadowClose),
}

const fn way(direction: Direction) -> i64 {
    match direction {
        Direction::Up => 1,
        Direction::Down => -1,
    }
}

/// The supervisor of one shadow position.
#[derive(Clone, Debug)]
pub struct Supervisor {
    keys: SupervisorSettings,
    round_trip_bps: f64,
    open: Option<ShadowPosition>,
    notional_quote: f64,
    rates: VecDeque<(UnixMicros, f64)>,
    /// When the last position closed, for the cooldown.
    closed_at_us: Option<UnixMicros>,
}

impl Supervisor {
    /// A supervisor whose taker round trip costs `round_trip_bps`.
    #[must_use]
    pub const fn new(keys: SupervisorSettings, round_trip_bps: f64) -> Self {
        Self {
            keys,
            round_trip_bps,
            open: None,
            notional_quote: 0.0,
            rates: VecDeque::new(),
            closed_at_us: None,
        }
    }

    /// The same supervisor, its positions standing for `notional_quote`.
    #[must_use]
    pub const fn with_notional(mut self, notional_quote: f64) -> Self {
        self.notional_quote = notional_quote;
        self
    }

    /// Whether an absorbed pullback may open the position.
    #[must_use]
    pub const fn from_pullback(&self) -> bool {
        self.keys.from_pullback
    }

    /// The open position, if any.
    #[must_use]
    pub const fn open(&self) -> Option<&ShadowPosition> {
        self.open.as_ref()
    }

    /// A fusion side at `at_us` and midpoint `mid`, with `sigma_bps` of
    /// volatility: opens a position while flat, else is counted.
    pub fn propose(
        &mut self,
        side: Direction,
        at_us: UnixMicros,
        mid: f64,
        sigma_bps: Option<f64>,
    ) -> Option<Supervised> {
        self.propose_because(side, at_us, mid, sigma_bps, None)
    }

    /// As `propose`, keeping `cause` with the position it opens.
    pub fn propose_because(
        &mut self,
        side: Direction,
        at_us: UnixMicros,
        mid: f64,
        sigma_bps: Option<f64>,
        cause: Option<crate::Cause>,
    ) -> Option<Supervised> {
        if !self.keys.enabled || !mid.is_finite() || mid <= 0.0 {
            return None;
        }
        if let Some(open) = self.open.as_mut() {
            if open.side == side {
                open.reinforced += 1;
            } else {
                open.contradicted += 1;
            }
            return None;
        }
        if self
            .closed_at_us
            .is_some_and(|closed| at_us < closed.saturating_add(self.keys.cooldown_us))
        {
            return None;
        }
        let stop_bps = sigma_bps.filter(|s| s.is_finite() && *s > 0.0)? * self.keys.stop_sigmas;
        let position = ShadowPosition {
            side,
            opened_at_us: at_us,
            entry_mid: mid,
            stop_bps,
            best_bps: 0.0,
            worst_bps: 0.0,
            reinforced: 0,
            contradicted: 0,
            notional_quote: self.notional_quote,
            cost_bps: self.round_trip_bps,
            cause,
        };
        self.open = Some(position);
        Some(Supervised::Opened(position))
    }

    fn strong(&mut self, instant: &Instant) -> Option<v2_direction_host::PressureRow> {
        let now = instant.at_us;
        let horizon = now.saturating_sub(self.keys.rate_window_us);
        while self.rates.front().is_some_and(|(at, _)| *at < horizon) {
            self.rates.pop_front();
        }
        let push = instant.push.filter(|push| push.push_rate.is_finite())?;
        let mut rates: Vec<f64> = self.rates.iter().map(|(_, rate)| *rate).collect();
        self.rates.push_back((now, push.push_rate));
        rates.sort_by(f64::total_cmp);
        let median = *rates.get(rates.len() / 2)?;
        (push.push_rate >= self.keys.push_multiple * median).then_some(push)
    }

    /// One instant at midpoint `mid`: reads its push and closes the
    /// position on the first rule that holds.
    pub fn observe(&mut self, instant: &Instant, mid: f64) -> Option<Supervised> {
        let strong = self.strong(instant);
        let open = self.open.as_mut()?;
        if instant.at_us <= open.opened_at_us || !mid.is_finite() || mid <= 0.0 {
            return None;
        }
        let from = way(open.side);
        let r = from as f64 * (mid / open.entry_mid).ln() * 10_000.0;
        open.best_bps = open.best_bps.max(r);
        open.worst_bps = open.worst_bps.min(r);
        let cost = self.round_trip_bps;
        let refill = strong.map(|push| (push.from == from, push.refill_ratio));
        let reason = match refill {
            Some((true, Some(refill)))
                if refill >= self.keys.absorb_refill
                    && r >= self.keys.take_cost_multiple * cost =>
            {
                Some(ExitReason::Absorbed)
            }
            Some((false, refill))
                if refill.is_none_or(|refill| refill < 0.0)
                    && r <= -self.keys.protect_cost_multiple * cost =>
            {
                Some(ExitReason::BehindGave)
            }
            _ if r <= -open.stop_bps => Some(ExitReason::Stop),
            _ if instant.at_us >= open.opened_at_us.saturating_add(self.keys.max_hold_us) => {
                Some(ExitReason::Deadline)
            }
            _ => None,
        }?;
        let position = self.open.take()?;
        self.closed_at_us = Some(instant.at_us);
        Some(Supervised::Closed(ShadowClose {
            position,
            closed_at_us: instant.at_us,
            exit_mid: mid,
            result_bps: r,
            reason,
            exit: crate::Readings::of(instant),
        }))
    }
}

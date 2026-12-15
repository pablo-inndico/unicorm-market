//! A shadow position as the exposure manager's changes describe it, and
//! its forced close at a gap in the records or at their end.
use v2_entry_flow::{ChangeKind, Direction, ExposureChange};

/// One closed position.
#[derive(Clone, Debug, PartialEq)]
pub struct Closed {
    pub side: Direction,
    pub opened_us: u64,
    pub closed_us: u64,
    pub entry_mid: f64,
    pub exit_mid: f64,
    pub changes: usize,
    pub peak_quote: f64,
    pub gross: f64,
    pub fees: f64,
    /// `"signal"`, or `"gap"`/`"end"` when forced.
    pub how: &'static str,
}

impl Closed {
    #[must_use]
    pub fn net(&self) -> f64 {
        self.gross - self.fees
    }
}

/// The open position, from its last change.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    last: Option<(ExposureChange, f64, usize)>,
    pub closed: Vec<Closed>,
}

impl Tracker {
    /// Takes one change of the manager.
    pub fn take(&mut self, change: ExposureChange) {
        let entry = self.last.as_ref().map_or(change.mid, |(_, e, _)| *e);
        let count = self.last.as_ref().map_or(0, |(_, _, n)| *n) + 1;
        if change.kind == ChangeKind::Closed {
            self.closed.push(Closed {
                side: change.side,
                opened_us: change.opened_at_us,
                closed_us: change.at_us,
                entry_mid: entry,
                exit_mid: change.mid,
                changes: count,
                peak_quote: change.peak_quote,
                gross: change.realised_quote,
                fees: change.fees_quote,
                how: "signal",
            });
            self.last = None;
        } else {
            self.last = Some((change, entry, count));
        }
    }

    /// The net of closing what is open at `mid` now, after paying the
    /// exit at `fee_bps`, and its notional.
    #[must_use]
    pub fn net_if_closed(&self, mid: f64, fee_bps: f64) -> Option<(f64, f64)> {
        let (last, _, _) = self.last.as_ref()?;
        let d = if last.side == Direction::Up {
            1.0
        } else {
            -1.0
        };
        let held = last.after_quote;
        let gross = last.realised_quote + held * d * (mid / last.average_entry - 1.0);
        Some((gross - last.fees_quote - held * fee_bps / 10_000.0, held))
    }

    /// The side and opening instant of what is open.
    #[must_use]
    pub fn open(&self) -> Option<(Direction, u64)> {
        self.last.as_ref().map(|(c, _, _)| (c.side, c.opened_at_us))
    }

    /// The side of what is open.
    #[must_use]
    pub fn side(&self) -> Option<Direction> {
        self.open().map(|(side, _)| side)
    }

    /// Closes what is open at `mid` and `at_us` paying `fee_bps`; `true`
    /// when something was open.
    pub fn force(&mut self, at_us: u64, mid: f64, fee_bps: f64, how: &'static str) -> bool {
        let Some((last, entry, count)) = self.last.take() else {
            return false;
        };
        let d = if last.side == Direction::Up {
            1.0
        } else {
            -1.0
        };
        let held = last.after_quote;
        self.closed.push(Closed {
            side: last.side,
            opened_us: last.opened_at_us,
            closed_us: at_us,
            entry_mid: entry,
            exit_mid: mid,
            changes: count + 1,
            peak_quote: last.peak_quote,
            gross: last.realised_quote + held * d * (mid / last.average_entry - 1.0),
            fees: last.fees_quote + held * fee_bps / 10_000.0,
            how,
        });
        true
    }
}

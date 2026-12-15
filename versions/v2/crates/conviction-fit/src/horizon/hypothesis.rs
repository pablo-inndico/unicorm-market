//! A position taken on the channel that pays its risk best, and asked
//! again every minute.
//!
//! Definition, at each closed minute, for a side and each range whose
//! channel holds the price: reward and risk are the distances to its two
//! edges, `v` the stated payoff in bps (`channel::stated`), `c` the round
//! trip (0 once open). The range chosen has the largest `(v - c) / risk`
//! (`Score::Risk`, the risk at least half a deviation) or `(v - c) /
//! sqrt(time)` (`Score::Time`).
//! - flat: the better side opens at the next open when `v >= enter c`;
//! - open: the stop edge, then the target edge, each moving with its
//!   slope, if the minute touched them; then, with `replan`, the range is
//!   chosen again for the side held: its edge is the new target and, with
//!   `stops`, its other edge the new stop; the position closes when even
//!   the best range states `-patience` usual moves or less. With no
//!   channel holding the price the plan in force stays;
//! - without `replan`, the control: the first bet runs until its time.
//!
//! Costs, source and hypothesis as `plan` and `channel`.
use super::Minute;
use super::channel::{Channel, RANGES, stated};
use super::forecast::Forecast;
use super::live::Lived;
use super::plan::Trade;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Score {
    Risk,
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BetKeys {
    pub enter: f64,
    pub score: Score,
    pub replan: bool,
    pub stops: bool,
    pub patience: f64,
}

/// One bet as stated at a minute, distances and payoff in bps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bet {
    pub index: usize,
    pub side: f64,
    pub reward: f64,
    pub risk: f64,
    pub chance: f64,
    pub value: f64,
    pub usual: f64,
}

pub struct Board<'a> {
    pub minutes: &'a [Minute],
    pub volatility: &'a [f64],
    pub funding: &'a [f64],
    pub channels: &'a [[Channel; RANGES.len()]],
    pub bets: &'a Forecast,
    pub fee_bps: f64,
}

impl Board<'_> {
    /// Every bet of `side` at minute `t`, its result stated at `read`.
    pub fn bets(&self, t: usize, read: usize, side: f64) -> impl Iterator<Item = Bet> + '_ {
        let here = self.channels[t];
        (0..RANGES.len()).filter_map(move |index| {
            let c = here[index];
            let (chance, payoff) = stated(self.bets, read, index, side)?;
            let usual = self.volatility[t] * (RANGES[index] as f64 / 2.0).sqrt() * 10_000.0;
            c.holds().then(|| Bet {
                index,
                side,
                reward: side * c.edge(side, 0) * 10_000.0,
                risk: (-side * c.edge(-side, 0)).max(f64::from(c.sd) / 2.0) * 10_000.0,
                chance,
                value: payoff * usual,
                usual,
            })
        })
    }

    /// The bet of `side` with the best `score` at minute `t`, if any.
    #[must_use]
    pub fn best(&self, t: usize, read: usize, side: f64, cost: f64, score: Score) -> Option<Bet> {
        let rate = |b: &Bet| {
            (b.value - cost)
                / match score {
                    Score::Risk => b.risk,
                    Score::Time => (RANGES[b.index] as f64).sqrt(),
                }
        };
        self.bets(t, read, side)
            .max_by(|a, b| rate(a).total_cmp(&rate(b)))
    }
}

/// An edge drawn at a minute, going on with its slope.
#[derive(Clone, Copy)]
struct Line {
    from: usize,
    close: f64,
    channel: Channel,
    side: f64,
}

impl Line {
    fn price(&self, t: usize) -> f64 {
        self.close * self.channel.edge(self.side, t - self.from).exp()
    }
}

struct Open {
    lived: Lived,
    target: Line,
    stop: Line,
}

/// Runs `from..to`; the bets are read `shift` minutes late, wrapping
/// inside the run, for the chance control.
#[must_use]
pub fn bet(
    board: &Board<'_>,
    (from, to): (usize, usize),
    keys: BetKeys,
    shift: usize,
) -> Vec<Lived> {
    let minutes = board.minutes;
    let round = 2.0 * board.fee_bps;
    let from = from.max(board.bets.first);
    let to = to.min(minutes.len()).min(board.bets.end());
    let mut out = Vec::new();
    let mut open: Option<Open> = None;
    let finish = |mut held: Open, at: usize, price: f64, how: &'static str| {
        let trade = &mut held.lived.trade;
        trade.closed = at;
        trade.exit = price;
        trade.gross_bps = trade.side * (price / trade.entry - 1.0) * 10_000.0;
        trade.how = how;
        held.lived
    };
    for t in from..to.saturating_sub(1) {
        let m = &minutes[t];
        let read = from + (t - from + shift) % (to - from);
        let next = minutes[t + 1].open;
        let line = |index: usize, side: f64| Line {
            from: t,
            close: m.close,
            channel: board.channels[t][index],
            side,
        };
        let Some(mut held) = open.take() else {
            let rated = |side| board.best(t, read, side, round, keys.score);
            let chosen = [rated(1.0), rated(-1.0)]
                .into_iter()
                .flatten()
                .filter(|b| b.value >= keys.enter * round)
                .max_by(|a, b| a.value.total_cmp(&b.value));
            if let Some(b) = chosen {
                open = Some(Open {
                    target: line(b.index, b.side),
                    stop: line(b.index, -b.side),
                    lived: Lived {
                        plans: vec![(t, RANGES[b.index] / 2, b.chance)],
                        trade: Trade {
                            side: b.side,
                            opened: t + 1,
                            closed: t + 1,
                            horizon: RANGES[b.index] / 2,
                            expected_bps: b.value,
                            entry: next,
                            exit: next,
                            gross_bps: 0.0,
                            cost_bps: round,
                            how: "open",
                        },
                    },
                });
            }
            continue;
        };
        let side = held.lived.trade.side;
        if t > held.lived.trade.opened {
            held.lived.trade.cost_bps += side * board.funding[t] * 10_000.0;
        }
        let (worst, top) = if side > 0.0 {
            (m.low, m.high)
        } else {
            (m.high, m.low)
        };
        let (stop, target) = (held.stop.price(t), held.target.price(t));
        if side * (worst - stop) <= 0.0 {
            let gapped = side * (m.open - stop) < 0.0;
            out.push(finish(held, t, if gapped { m.open } else { stop }, "stop"));
            continue;
        }
        if side * (top - target) >= 0.0 {
            // A line that fell behind the open fills at the open.
            let gapped = side * (m.open - target) > 0.0;
            out.push(finish(
                held,
                t,
                if gapped { m.open } else { target },
                "target",
            ));
            continue;
        }
        if !keys.replan {
            if t + 1 >= held.lived.trade.opened + held.lived.trade.horizon {
                out.push(finish(held, t + 1, next, "time"));
            } else {
                open = Some(held);
            }
            continue;
        }
        if let Some(b) = board.best(t, read, side, 0.0, keys.score) {
            if b.value <= -keys.patience * b.usual {
                out.push(finish(held, t + 1, next, "turned"));
                continue;
            }
            held.target = line(b.index, side);
            if keys.stops {
                held.stop = line(b.index, -side);
            }
            let span = RANGES[b.index] / 2;
            if held.lived.plans.last().is_none_or(|p| p.1 != span) {
                held.lived.plans.push((t, span, b.chance));
            }
        }
        open = Some(held);
    }
    if let Some(held) = open {
        out.push(finish(held, to - 1, minutes[to - 1].close, "end"));
    }
    out
}

#[cfg(test)]
#[path = "hypothesis_spec.rs"]
mod spec;

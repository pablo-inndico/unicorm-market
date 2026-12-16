//! Depth resting on each side of the midpoint, and how much of it was
//! added or withdrawn, at fixed distances. MEASUREMENT ONLY: it goes to
//! `evidence.log` and to nothing that decides.
//!
//! Why: the level map only knows bands where the price already traded, so
//! at a new low it has no floor and at a new high no ceiling, exactly
//! where a wall matters most. The displayed book reaches both.
//!
//! Definition, with `q(p)` the displayed notional at price `p`, `m` the
//! midpoint and `d` one of `REACH_BPS`:
//! - `rest_below_d = sum q(p)` over the bids with `p >= m * (1 - d / 10 000)`,
//!   `rest_above_d` the same over the asks with `p <= m * (1 + d / 10 000)`,
//!   read from the last book;
//! - between two consecutive books, for each fixed band of `BAND_BPS` that
//!   both books show on that side:
//!   `change = after - before + traded_between`, where `traded_between` is
//!   what aggressors took from that side in the band. `added_d` sums the
//!   positive changes and `gone_d` the size of the negative ones, over the
//!   bands whose near edge is within `d`, since the last `take`.
//!
//! Bands are absolute, so a moving midpoint neither adds nor withdraws.
//! A distance the displayed levels do not reach is left out, never zero.
//!
//! `known_below` and `known_above` are the bps from the midpoint to the price
//! up to which the side has been shown without a break since the book was
//! built. The book keeps a limited number of levels, so an order resting
//! beyond them is unknown until it changes: past `known` the sums are a
//! lower bound. It falls to zero once the price leaves that stretch.
//!
//! Sources: Cont, Kukanov and Stoikov (2014), "The price impact of order
//! book events", Journal of Financial Econometrics 12(1) (depth changes net
//! of trades); Lee, Eom and Park (2013), Journal of Financial Markets 16(2)
//! (displayed size that leaves without trading).
//! Honest status: the changes are net per band between two books, so an
//! order added and cancelled in between is not seen, and an ordinary
//! cancel is not told from spoofing. Trades and books are two streams: a
//! trade that arrives after the book that shows it counts once as gone and
//! once as added.
//! Hypothesis: a side that rests more and loses less holds the price more
//! often. Validation: collisions of later days, against the level map.
use std::collections::BTreeMap;

use v2_runtime_core::{BookLevel, MarketStateSnapshot};

use crate::Reading;

/// Distances from the midpoint, in basis points.
pub const REACH_BPS: [f64; 3] = [10.0, 25.0, 50.0];
/// Width of one fixed price band, in basis points.
const BAND_BPS: f64 = 5.0;

const BELOW: [[&str; 3]; 3] = [
    ["rest_below_10", "rest_below_25", "rest_below_50"],
    ["added_below_10", "added_below_25", "added_below_50"],
    ["gone_below_10", "gone_below_25", "gone_below_50"],
];
const KNOWN: [&str; 2] = ["known_below", "known_above"];
const ABOVE: [[&str; 3]; 3] = [
    ["rest_above_10", "rest_above_25", "rest_above_50"],
    ["added_above_10", "added_above_25", "added_above_50"],
    ["gone_above_10", "gone_above_25", "gone_above_50"],
];

/// One side of the book since the last `take`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Side {
    /// Depth per whole band of the last book.
    bands: Option<BTreeMap<i64, f64>>,
    /// Notional aggressors took per band since that book.
    traded: BTreeMap<i64, f64>,
    /// Depth within each reach in the last book.
    rest: [Option<f64>; 3],
    /// Farthest price shown by every book since the side was built.
    edge: Option<f64>,
    /// Bps from the midpoint to `edge`, zero once the price is past it.
    known: Option<f64>,
    added: [f64; 3],
    gone: [f64; 3],
}

/// Depth at rest on both sides and its changes since the last `take`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestingDepth {
    below: Side,
    above: Side,
}

fn band(price: f64) -> Option<i64> {
    let position = (price.ln() / (BAND_BPS / 10_000.0).ln_1p()).floor();
    (price.is_finite() && price > 0.0 && position.is_finite()).then_some(position as i64)
}

fn quote(level: &BookLevel) -> f64 {
    let amount = level.price * level.quantity;
    if amount.is_finite() {
        amount.max(0.0)
    } else {
        0.0
    }
}

impl Side {
    fn book(&mut self, levels: &[BookLevel], mid: f64, below: bool) {
        let Some(last) = levels.last() else {
            return self.interrupt();
        };
        let distance = |price: f64| (price / mid - 1.0).abs() * 10_000.0;
        let shown = distance(last.price);
        let edge = self.edge.map_or(last.price, |edge| {
            if below {
                edge.max(last.price)
            } else {
                edge.min(last.price)
            }
        });
        self.edge = Some(edge);
        let inside = (edge < mid) == below;
        self.known = Some(if inside { distance(edge) } else { 0.0 });
        // The band of the farthest level may be cut by the display.
        let cut = band(last.price);
        let mut now: BTreeMap<i64, f64> = BTreeMap::new();
        let mut rest = [0.0; 3];
        for level in levels {
            let amount = quote(level);
            for (sum, reach) in rest.iter_mut().zip(REACH_BPS) {
                *sum += if distance(level.price) <= reach {
                    amount
                } else {
                    0.0
                };
            }
            if let Some(at) = band(level.price).filter(|at| Some(*at) != cut) {
                *now.entry(at).or_insert(0.0) += amount;
            }
        }
        for ((kept, sum), reach) in self.rest.iter_mut().zip(rest).zip(REACH_BPS) {
            *kept = (shown >= reach).then_some(sum);
        }
        if let Some(before) = &self.bands {
            self.changes(before.clone(), &now, distance);
        }
        self.bands = Some(now);
        self.traded.clear();
    }

    fn changes(
        &mut self,
        before: BTreeMap<i64, f64>,
        now: &BTreeMap<i64, f64>,
        distance: impl Fn(f64) -> f64,
    ) {
        let width = (BAND_BPS / 10_000.0).ln_1p();
        for (at, after) in now {
            let Some(then) = before.get(at) else { continue };
            let change = after - then + self.traded.get(at).copied().unwrap_or(0.0);
            let edges = [(*at as f64 * width).exp(), ((*at + 1) as f64 * width).exp()];
            let near = distance(edges[0]).min(distance(edges[1]));
            for (slot, reach) in REACH_BPS.iter().enumerate() {
                if near <= *reach {
                    self.added[slot] += change.max(0.0);
                    self.gone[slot] += (-change).max(0.0);
                }
            }
        }
    }

    fn interrupt(&mut self) {
        self.bands = None;
        self.traded.clear();
        self.rest = [None; 3];
        self.edge = None;
        self.known = None;
    }

    fn take(
        &mut self,
        names: &[[&'static str; 3]; 3],
        known: &'static str,
        out: &mut Vec<Reading>,
    ) {
        if let Some(bps) = self.known {
            out.push((known, (bps * 10.0).round() / 10.0));
        }
        for slot in 0..REACH_BPS.len() {
            if let Some(rest) = self.rest[slot] {
                out.push((names[0][slot], rest.round()));
                out.push((names[1][slot], self.added[slot].round()));
                out.push((names[2][slot], self.gone[slot].round()));
            }
        }
        self.added = [0.0; 3];
        self.gone = [0.0; 3];
    }
}

impl RestingDepth {
    /// A new valid book; levels of each side ordered from the touch out.
    pub fn book(&mut self, market: &MarketStateSnapshot) {
        let (Some(bid), Some(ask)) = (market.bids.first(), market.asks.first()) else {
            return self.interrupt();
        };
        let mid = (bid.price + ask.price) / 2.0;
        if !mid.is_finite() || mid <= 0.0 {
            return self.interrupt();
        }
        self.below.book(&market.bids, mid, true);
        self.above.book(&market.asks, mid, false);
    }

    /// A trade of `amount` quote at `price`; a buyer takes from above.
    pub fn traded(&mut self, price: f64, amount: f64, buyer: bool) {
        let side = if buyer {
            &mut self.above
        } else {
            &mut self.below
        };
        if let Some(at) = band(price).filter(|_| amount.is_finite() && amount > 0.0) {
            *side.traded.entry(at).or_insert(0.0) += amount;
        }
    }

    /// The book was lost: nothing before it compares.
    pub fn interrupt(&mut self) {
        self.below.interrupt();
        self.above.interrupt();
    }

    /// The readings since the last call; the sums start again at zero.
    pub fn take(&mut self) -> Vec<Reading> {
        let mut out = Vec::with_capacity(20);
        self.below.take(&BELOW, KNOWN[0], &mut out);
        self.above.take(&ABOVE, KNOWN[1], &mut out);
        out
    }
}

#[cfg(test)]
#[path = "resting_depth_spec.rs"]
mod spec;

//! Pressure on a band while the price visits it: how fast aggressors push
//! into it and how much of what they take is put back.
//!
//! Definition: a visit starts when a trade prints in a band other than the
//! last one and lasts until a trade prints in another band, as in
//! `visits`. The visit is entered from below (`from = +1`, buyers push
//! into the asks of the band) or from above (`from = -1`, sellers push
//! into its bids). During the visit:
//! - `pushed` is the aggressor notional that pushed into the band, in
//!   quote units, and `push rate = pushed / elapsed` in quote per second;
//! - `depth_open` is the displayed depth of the band on the side being
//!   hit, in quote units, at the first book of the visit, and `depth_now`
//!   at the latest one;
//! - `refill ratio = (depth_now - depth_open + pushed) / pushed`.
//!   Without new orders the displayed depth would fall by what was taken,
//!   so the ratio is the share of the taken notional that was put back:
//!   1 when every lot taken was replaced, above 1 when the band grew while
//!   being hit, 0 when it drained by what was taken, below 0 when orders
//!   were also pulled. It is read once `pushed` reaches
//!   `zones.min_hold_quote`, the threshold that makes a visit a test.
//!
//! When a tested visit ends, the band keeps `min(max(ratio, 0), 1)`: the
//! share of the hits it replaced, in `[0, 1]`.
//!
//! Rationale: a limit order book recovers from a trade at a finite speed,
//! its resilience (Obizhaeva and Wang (2013), "Optimal trading strategy
//! and supply/demand dynamics", Journal of Financial Markets 16(1)). A
//! level replenished as fast as it is hit hides liquidity behind the
//! displayed size (Bouchaud, Bonart, Donier and Gould (2018), "Trades,
//! Quotes and Prices", ch. 18 on hidden and latent liquidity), so the push
//! is absorbed; a level that drains is about to be traded through.
//! Honest status: cancellations and new orders are not told apart from
//! the displayed depth, so the ratio is a net reading. Nothing here is
//! validated: the hypothesis that a high ratio under a high push rate
//! precedes a turn is what the touch report measures.
use v2_entry_signals::units::{QuoteAmount, UnixMicros};

/// What a visit left at a band when it ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ended {
    pub(crate) band: i64,
    /// Share of the hits replaced, in `[0, 1]`; `None` for an untested visit.
    pub(crate) replaced: Option<f64>,
}

/// The visit in course, read at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressure {
    pub band: i64,
    /// +1 when buyers push up into the band, -1 when sellers push down.
    pub from: i64,
    pub elapsed_us: u64,
    pub pushed_quote: QuoteAmount,
    /// Quote per second since the visit started.
    pub push_rate: f64,
    /// Displayed depth of the side being hit, at the latest book.
    pub depth_quote: Option<QuoteAmount>,
    /// `None` until the visit is a test and its depth is known.
    pub refill_ratio: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Visit {
    band: i64,
    from: i64,
    started_at_us: UnixMicros,
    pushed: QuoteAmount,
    depth_open: Option<QuoteAmount>,
    depth_now: Option<QuoteAmount>,
}

/// The pressure of the visit in course.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pressures {
    min_test_quote: QuoteAmount,
    visit: Option<Visit>,
}

impl Visit {
    fn ratio(&self, min_test_quote: QuoteAmount) -> Option<f64> {
        let (open, now) = (self.depth_open?, self.depth_now?);
        (self.from != 0 && self.pushed >= min_test_quote && self.pushed > 0.0)
            .then(|| (now - open + self.pushed) / self.pushed)
    }
}

impl Pressures {
    pub(crate) const fn new(min_test_quote: QuoteAmount) -> Self {
        Self {
            min_test_quote,
            visit: None,
        }
    }

    /// One aggressor trade of `quote` in `band`. Gives the visit it ended.
    pub(crate) fn trade(
        &mut self,
        now_us: UnixMicros,
        band: i64,
        buyer: bool,
        quote: QuoteAmount,
    ) -> Option<Ended> {
        let push = if buyer { 1 } else { -1 };
        let quote = if quote.is_finite() {
            quote.max(0.0)
        } else {
            0.0
        };
        match &mut self.visit {
            Some(visit) if visit.band == band => {
                if visit.from == push {
                    visit.pushed += quote;
                }
                None
            }
            previous => {
                let from = previous.map_or(0, |visit| (band - visit.band).signum());
                let ended = previous.map(|visit| Ended {
                    band: visit.band,
                    replaced: visit.ratio(self.min_test_quote).map(|r| r.clamp(0.0, 1.0)),
                });
                *previous = Some(Visit {
                    band,
                    from,
                    started_at_us: now_us,
                    pushed: if from == push { quote } else { 0.0 },
                    depth_open: None,
                    depth_now: None,
                });
                ended
            }
        }
    }

    /// The band and side whose depth the visit needs, if any.
    pub(crate) fn wanted(&self) -> Option<(i64, i64)> {
        self.visit
            .filter(|visit| visit.from != 0)
            .map(|visit| (visit.band, visit.from))
    }

    /// The displayed depth of the side being hit, from a new book.
    pub(crate) fn depth(&mut self, quote: QuoteAmount) {
        if let Some(visit) = self.visit.as_mut().filter(|_| quote.is_finite()) {
            visit.depth_open.get_or_insert(quote);
            visit.depth_now = Some(quote);
        }
    }

    /// A gap in the book: the depth seen so far no longer counts.
    pub(crate) fn interrupt(&mut self) {
        if let Some(visit) = self.visit.as_mut() {
            visit.depth_open = None;
            visit.depth_now = None;
        }
    }

    /// The visit in course at `now_us`.
    pub(crate) fn reading(&self, now_us: UnixMicros) -> Option<Pressure> {
        let visit = self.visit.filter(|visit| visit.from != 0)?;
        let elapsed_us = now_us.saturating_sub(visit.started_at_us);
        let seconds = elapsed_us as f64 / 1_000_000.0;
        Some(Pressure {
            band: visit.band,
            from: visit.from,
            elapsed_us,
            pushed_quote: visit.pushed,
            push_rate: if seconds > 0.0 {
                visit.pushed / seconds
            } else {
                0.0
            },
            depth_quote: visit.depth_now,
            refill_ratio: visit.ratio(self.min_test_quote),
        })
    }
}

#[cfg(test)]
#[path = "pressure_spec.rs"]
mod spec;

//! Exhaustion of the best-level queue.
//!
//! Definition: how much of the largest size seen at the current best price
//! is gone, per side, together with the best-level queue imbalance.
//! Formula: `depletion = 1 - q_now / max(q since this price became best)`;
//! `imbalance = (q_bid - q_ask) / (q_bid + q_ask)`.
//! Sources: Cont and de Larrard (2013), "Price Dynamics in a Markovian
//! Limit Order Market", SIAM J. Financial Mathematics 4(1): the price moves
//! when a best queue is depleted; Gould and Bonart (2016), "Queue Imbalance
//! as a One-Tick-Ahead Price Predictor", Market Microstructure and Liquidity.
//! Hypothesis: an ask queue that lost at least 85 % of its peak while the
//! bid kept at least 70 % of its own and holds at least 80 % of the best
//! depth (imbalance >= 0.6) precedes an upward move; mirrored for the bid.
//! The published effect is one tick ahead; persistence to the trade horizon
//! is measured by first-passage frequencies, never assumed.
//! Parameters: the figures above are the defaults of `DepletionSettings`;
//! the values in force come from the operation settings snapshot.
//! Limitation: cancellations and executions both shrink a queue and are not
//! told apart here.
use crate::{BestQuote, Direction};
use v2_operation_settings::DepletionSettings;

#[derive(Clone, Copy, Debug)]
struct Queue {
    price: f64,
    peak: f64,
    quantity: f64,
}

impl Queue {
    fn update(queue: &mut Option<Self>, price: f64, quantity: f64) {
        match queue {
            Some(known) if known.price == price => {
                known.peak = known.peak.max(quantity);
                known.quantity = quantity;
            }
            _ => {
                *queue = Some(Self {
                    price,
                    peak: quantity,
                    quantity,
                });
            }
        }
    }
    fn depletion(&self) -> f64 {
        if self.peak > 0.0 {
            1.0 - self.quantity / self.peak
        } else {
            0.0
        }
    }
}

/// Depletion of both best queues and their imbalance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepletionReading {
    pub bid_depletion: f64,
    pub ask_depletion: f64,
    pub imbalance: f64,
}

impl DepletionReading {
    /// The proposed direction, if exactly one side is exhausted.
    pub fn direction(&self, settings: &DepletionSettings) -> Option<Direction> {
        let exhausted = |gone: f64, other: f64, lean: f64| {
            gone >= settings.exhausted && other <= settings.intact && lean >= settings.min_imbalance
        };
        if exhausted(self.ask_depletion, self.bid_depletion, self.imbalance) {
            Some(Direction::Up)
        } else if exhausted(self.bid_depletion, self.ask_depletion, -self.imbalance) {
            Some(Direction::Down)
        } else {
            None
        }
    }
}

/// Tracks the peak size of each best queue while its price stays best.
#[derive(Clone, Debug, Default)]
pub struct QueueDepletion {
    bid: Option<Queue>,
    ask: Option<Queue>,
}

impl QueueDepletion {
    pub fn push(&mut self, quote: BestQuote) {
        Queue::update(&mut self.bid, quote.bid_price, quote.bid_quantity);
        Queue::update(&mut self.ask, quote.ask_price, quote.ask_quantity);
    }
    /// Forgets both episodes after a loss of book continuity.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn reading(&self) -> Option<DepletionReading> {
        let (bid, ask) = (self.bid?, self.ask?);
        let total = bid.quantity + ask.quantity;
        if !(total.is_finite() && total > 0.0) {
            return None;
        }
        Some(DepletionReading {
            bid_depletion: bid.depletion(),
            ask_depletion: ask.depletion(),
            imbalance: (bid.quantity - ask.quantity) / total,
        })
    }
}

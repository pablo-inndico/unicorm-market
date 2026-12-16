//! Forced closes the venue published, summed by the side they closed.
//! MEASUREMENT ONLY: it goes to `evidence.log` and to nothing that decides.
//!
//! Why: the readings of the rungs hold a liquidation balance between -1 and
//! 1, which forgets the size. A map of where positions are forced out needs
//! how much was closed on each side and when.
//!
//! Definition, since the last `take`, over the liquidation orders received:
//! - `liq_longs = sum price * filled_quantity` of the SELL orders (a forced
//!   sale closes a long) and `liq_longs_n` how many they were;
//! - `liq_shorts` and `liq_shorts_n` the same of the BUY orders.
//!
//! An order not filled yet counts with its original quantity. The same
//! order received twice in a row counts once.
//!
//! Source: Brunnermeier and Pedersen (2009), "Market liquidity and funding
//! liquidity", Review of Financial Studies 22(6) (forced sales feed the move
//! that caused them).
//! Honest status: the venue publishes at most the latest order of each
//! second, so the sums are a lower bound and zero means none was published,
//! never that none happened. The price is the one of the order.
//! Hypothesis: a side that has just been forced out leaves less to push the
//! price further. Validation: the moves after it on later days, blind.
use v2_runtime_core::{AggressorSide, LiquidationEvent};

use crate::Reading;

/// Forced closes of each side since the last `take`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ForcedCloses {
    longs: (f64, u32),
    shorts: (f64, u32),
    /// Venue time, price and quantity of the last order counted.
    last: Option<(u64, f64, f64)>,
}

impl ForcedCloses {
    /// One liquidation order as the venue published it.
    pub fn observed(&mut self, order: &LiquidationEvent) {
        let quantity = if order.filled_quantity > 0.0 {
            order.filled_quantity
        } else {
            order.original_quantity
        };
        let amount = order.price * quantity;
        let seen = Some((order.source.event_time_us, order.price, quantity));
        if !amount.is_finite() || amount <= 0.0 || self.last == seen {
            return;
        }
        self.last = seen;
        let side = if order.side == AggressorSide::Sell {
            &mut self.longs
        } else {
            &mut self.shorts
        };
        side.0 += amount;
        side.1 = side.1.saturating_add(1);
    }

    /// The readings since the last call; the sums start again at zero.
    pub fn take(&mut self) -> [Reading; 4] {
        let longs = std::mem::take(&mut self.longs);
        let shorts = std::mem::take(&mut self.shorts);
        [
            ("liq_longs", longs.0.round()),
            ("liq_longs_n", f64::from(longs.1)),
            ("liq_shorts", shorts.0.round()),
            ("liq_shorts_n", f64::from(shorts.1)),
        ]
    }
}

#[cfg(test)]
#[path = "forced_closes_spec.rs"]
mod spec;

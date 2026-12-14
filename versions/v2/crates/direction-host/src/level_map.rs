//! The level map: the nearest floor and ceiling that mattered today, how
//! each was tested, and the channel they bound. MEASUREMENT ONLY.
//!
//! Definition: from the bands of the day memory (`direction-host::bands`),
//! a band is significant when its absorbed notional is at or above the
//! `level_map.significant_quantile` of the absorbed notional of the bands
//! that absorbed any. The floor is the nearest significant band wholly
//! below the midpoint, the ceiling the nearest wholly above. For each:
//! - `distance_bps`: from the midpoint to its near edge;
//! - `hold = (held + 1) / (held + broken + 2)`, Laplace's rule of
//!   succession over the visits that held or broke it;
//! - `refill = (refilled + 1) / (refill_visits + 2)`, the same over the
//!   share of the hits it put back (`direction-host::pressure`);
//! - `pulled_share = pulled / (pulled + traded)`, the depth withdrawn near
//!   the price against the notional that traded there
//!   (`direction-host::pulled`);
//! - `strength = hold * refill * (1 - pulled_share)`, in `[0, 1]`.
//!
//! The channel width is the floor's distance plus the ceiling's.
//! Sources: zones that absorbed more flow are revisited and defended
//! (Bouchaud, Bonart, Donier and Gould (2018), "Trades, quotes and prices",
//! ch. 18); spoofed depth does not defend (Lee, Eom and Park (2013)).
//! Hypothesis: a strong near floor (ceiling) precedes rebounds (rejections)
//! more often than a weak one. Validation: the follow-ups and the exposure
//! journal by strength of the level ahead and behind.
use v2_entry_signals::PriceBand;
use v2_operation_settings::LevelMapSettings;

/// One significant level as read from the day memory.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    pub distance_bps: f64,
    pub strength: f64,
    pub hold: f64,
    pub refill: f64,
    pub pulled_share: f64,
    pub absorbed_quote: f64,
    pub liquidated_quote: f64,
}

/// The nearest significant floor and ceiling.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LevelMap {
    pub floor: Option<Level>,
    pub ceiling: Option<Level>,
}

impl LevelMap {
    /// The map of `bands` around `mid`.
    #[must_use]
    pub fn of(bands: &[PriceBand], mid: f64, keys: &LevelMapSettings) -> Self {
        if !mid.is_finite() || mid <= 0.0 {
            return Self::default();
        }
        let mut absorbed: Vec<f64> = bands
            .iter()
            .map(|band| band.absorbed_quote)
            .filter(|quote| quote.is_finite() && *quote > 0.0)
            .collect();
        if absorbed.is_empty() {
            return Self::default();
        }
        absorbed.sort_by(f64::total_cmp);
        let rank = (keys.significant_quantile * (absorbed.len() - 1) as f64).floor() as usize;
        let bar = absorbed[rank.min(absorbed.len() - 1)];
        let significant = bands
            .iter()
            .filter(move |band| band.absorbed_quote >= bar && band.absorbed_quote > 0.0);
        let bps = |price: f64| (price / mid).ln().abs() * 10_000.0;
        let floor = significant
            .clone()
            .filter(|band| band.high_price <= mid)
            .max_by(|a, b| a.high_price.total_cmp(&b.high_price))
            .map(|band| level(band, bps(band.high_price)));
        let ceiling = significant
            .filter(|band| band.low_price >= mid)
            .min_by(|a, b| a.low_price.total_cmp(&b.low_price))
            .map(|band| level(band, bps(band.low_price)));
        Self { floor, ceiling }
    }

    /// The floor's distance plus the ceiling's, bps.
    #[must_use]
    pub fn channel_width_bps(&self) -> Option<f64> {
        Some(self.floor?.distance_bps + self.ceiling?.distance_bps)
    }
}

fn level(band: &PriceBand, distance_bps: f64) -> Level {
    let hold = (f64::from(band.held) + 1.0) / (f64::from(band.held + band.broken) + 2.0);
    let refill = (band.refilled + 1.0) / (f64::from(band.refill_visits) + 2.0);
    let touched = band.pulled_quote + band.traded_quote;
    let pulled_share = if touched > 0.0 {
        band.pulled_quote / touched
    } else {
        0.0
    };
    Level {
        distance_bps,
        strength: hold * refill * (1.0 - pulled_share),
        hold,
        refill,
        pulled_share,
        absorbed_quote: band.absorbed_quote,
        liquidated_quote: band.liquidated_quote,
    }
}

#[cfg(test)]
#[path = "level_map_spec.rs"]
mod spec;

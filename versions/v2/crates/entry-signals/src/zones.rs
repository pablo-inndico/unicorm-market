//! The zone map: hot price bands that act as ceilings and floors.
use crate::units::{Fraction, PriceQuotePerBase, QuoteAmount, Ratio};
use v2_operation_settings::OperationSnapshot;

use crate::pieces::change_bps;

/// Why a zone map could not be built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ZoneError {
    InvalidPrice,
    InvalidBand,
    /// The validity window overflows the clock.
    ValidityOverflow,
}

/// What V2 already measures inside one price band.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PriceBand {
    pub low_price: PriceQuotePerBase,
    pub high_price: PriceQuotePerBase,
    /// Depth resting in the band, in quote units.
    pub resting_quote: QuoteAmount,
    /// Share of that depth that persisted, a fraction in `[0, 1]`.
    pub persistence: Fraction,
    /// Notional traded inside the band, in quote units.
    pub traded_quote: QuoteAmount,
    /// Notional liquidated inside the band, in quote units.
    pub liquidated_quote: QuoteAmount,
    /// Visits that left by the side they came from after absorbing flow.
    pub held: u32,
    /// Visits that left by the far side: the price traded through.
    pub broken: u32,
    /// Aggressor notional that pushed into the band on visits that held.
    pub absorbed_quote: QuoteAmount,
    /// Sum over the tested visits of the share of the hits the band
    /// replaced, each in `[0, 1]`.
    pub refilled: Fraction,
    /// Tested visits whose replaced share was read.
    pub refill_visits: u32,
    /// Facing depth withdrawn near the price without trading, in quote
    /// units (`direction-host::pulled`).
    pub pulled_quote: QuoteAmount,
}

/// One hot band: how far it is and how hot against the hottest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    distance_bps: f64,
    strength: f64,
    stats: ZoneStats,
}

/// What the day did at a zone. Counts and notional of the zone memory.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ZoneStats {
    pub held: u32,
    pub broken: u32,
    pub absorbed_quote: QuoteAmount,
    /// Depth resting in the band over the mean of the reachable bands.
    pub depth_ratio: Ratio,
    /// Mean share of the hits the band replaced on its tested visits, in
    /// `[0, 1]`; `None` before one was read.
    pub refill_share: Option<Fraction>,
}

impl Zone {
    /// Distance from the price to the near edge of the band, never negative.
    #[must_use]
    pub const fn distance_bps(&self) -> f64 {
        self.distance_bps
    }
    #[must_use]
    pub const fn stats(&self) -> ZoneStats {
        self.stats
    }
    /// Heat of the band over the heat of the hottest band, in `(0, 1]`.
    #[must_use]
    pub const fn strength(&self) -> f64 {
        self.strength
    }
}

/// Nearest ceiling and floor at one exchange time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneMap {
    ceiling: Option<Zone>,
    floor: Option<Zone>,
    observed_at_us: u64,
    expires_at_us: u64,
    settings_fingerprint: u64,
}

impl ZoneMap {
    #[must_use]
    pub const fn ceiling(&self) -> Option<Zone> {
        self.ceiling
    }
    #[must_use]
    pub const fn floor(&self) -> Option<Zone> {
        self.floor
    }
    #[must_use]
    pub const fn observed_at_us(&self) -> u64 {
        self.observed_at_us
    }
    #[must_use]
    pub const fn expires_at_us(&self) -> u64 {
        self.expires_at_us
    }
    #[must_use]
    pub const fn settings_fingerprint(&self) -> u64 {
        self.settings_fingerprint
    }
    /// Whether the map may be read at `now_us`.
    #[must_use]
    pub const fn is_valid_at(&self, now_us: u64) -> bool {
        now_us >= self.observed_at_us && now_us <= self.expires_at_us
    }
}

impl PriceBand {
    fn is_valid(&self) -> bool {
        let amounts = [self.resting_quote, self.traded_quote, self.liquidated_quote];
        self.low_price > 0.0
            && self.high_price.is_finite()
            && self.high_price > self.low_price
            && amounts
                .iter()
                .all(|amount| amount.is_finite() && *amount >= 0.0)
            && (0.0..=1.0).contains(&self.persistence)
    }

    /// Heat in quote units: depth that persisted plus what traded and what
    /// was liquidated inside the band.
    fn heat_quote(&self) -> f64 {
        self.resting_quote * self.persistence + self.traded_quote + self.liquidated_quote
    }

    /// Share of the hits the band replaced on its tested visits, by the
    /// rule of succession: `(refilled + 1) / (refill_visits + 2)`; one
    /// half for a band never tested.
    fn refill_weight(&self) -> f64 {
        (self.refilled + 1.0) / (f64::from(self.refill_visits) + 2.0)
    }

    /// Share of the visits that held, by the rule of succession:
    /// `(held + 1) / (held + broken + 2)`; one half for an untouched band.
    fn hold_share(&self) -> f64 {
        (f64::from(self.held) + 1.0) / (f64::from(self.held) + f64::from(self.broken) + 2.0)
    }

    fn stats(&self, mean_resting: f64) -> ZoneStats {
        ZoneStats {
            held: self.held,
            broken: self.broken,
            absorbed_quote: self.absorbed_quote,
            refill_share: (self.refill_visits > 0)
                .then(|| self.refilled / f64::from(self.refill_visits)),
            depth_ratio: if mean_resting > 0.0 {
                self.resting_quote / mean_resting
            } else {
                0.0
            },
        }
    }

    /// Signed distance from `mid` to the near edge: positive above, negative
    /// below, `None` when the band holds the price.
    fn offset_bps(&self, mid: f64) -> Option<f64> {
        if self.low_price > mid {
            change_bps(mid, self.low_price)
        } else if self.high_price < mid {
            change_bps(mid, self.high_price)
        } else {
            None
        }
    }
}

/// Builds the zone map of `bands` around `mid`.
///
/// Definition: a band is a zone when its heat is at least `min_strength`
/// of the hottest band within `max_distance_bps` of the price; the band
/// that holds the price is neither. The ceiling is the nearest zone above
/// and the floor the nearest below.
/// Formula: `heat = (resting x persistence + traded + liquidated) x hold
/// share`, notionals in quote units, with `hold share = (held + 1) /
/// (held + broken + 2)` (Laplace's rule of succession on the visits the
/// zone memory counted: one half untouched, above it when holds outnumber
/// breaks, below it otherwise). Under `zones.refill_strength` the hold
/// share is replaced by the refill weight `(refilled + 1) / (refill_visits
/// + 2)`, the same rule on the share of the hits the band put back
/// (`direction-host::pressure`). `strength = heat / max(heat)`; distance in
/// basis points to the near edge of the band. The rule has no weight of
/// its own and reads ceilings and floors alike. Flow absorbed on a hold
/// is part of `traded` already and is stated apart only as a reading.
/// Rationale: resting depth that persists, volume at price and liquidation
/// clusters are the three places where price has to do work, see Osler
/// (2003), "Currency Orders and Exchange Rate Dynamics", Journal of
/// Finance 58(5), on order clusters as support and resistance.
/// Honest status: adding the three notionals one to one is a hypothesis,
/// as are the keys of `zones`. The map has no side and is not validated.
pub fn zone_map(
    bands: &[PriceBand],
    mid: f64,
    observed_at_us: u64,
    settings: &OperationSnapshot,
) -> Result<ZoneMap, ZoneError> {
    let keys = &settings.direction.zones;
    if !(mid.is_finite() && mid > 0.0) {
        return Err(ZoneError::InvalidPrice);
    }
    if !bands.iter().all(PriceBand::is_valid) {
        return Err(ZoneError::InvalidBand);
    }
    let reachable = || {
        bands.iter().filter_map(|band| {
            let offset_bps = band.offset_bps(mid)?;
            let weight = if keys.refill_strength {
                band.refill_weight()
            } else {
                band.hold_share()
            };
            let heat = band.heat_quote() * weight;
            (offset_bps.abs() <= keys.max_distance_bps).then_some((offset_bps, heat, band))
        })
    };
    let (count, resting) = reachable().fold((0.0, 0.0), |(count, sum), (_, _, band)| {
        (count + 1.0, sum + band.resting_quote)
    });
    let mean_resting = if count > 0.0 { resting / count } else { 0.0 };
    let hottest = reachable().map(|(_, heat, _)| heat).fold(0.0, f64::max);
    let nearest = |above: bool| {
        reachable()
            .filter(|(offset_bps, heat, _)| {
                (*offset_bps > 0.0) == above && hottest > 0.0 && heat / hottest >= keys.min_strength
            })
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
            .map(|(offset_bps, heat, band)| Zone {
                distance_bps: offset_bps.abs(),
                strength: heat / hottest,
                stats: band.stats(mean_resting),
            })
    };
    Ok(ZoneMap {
        ceiling: nearest(true),
        floor: nearest(false),
        observed_at_us,
        expires_at_us: observed_at_us
            .checked_add(keys.valid_for_us)
            .ok_or(ZoneError::ValidityOverflow)?,
        settings_fingerprint: settings.fingerprint(),
    })
}

#[cfg(test)]
#[path = "zones_spec.rs"]
mod spec;
#[cfg(test)]
#[path = "zone_strength_spec.rs"]
mod strength_spec;

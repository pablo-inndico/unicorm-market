//! The zone map: hot price bands that act as ceilings and floors.
use crate::units::{Fraction, PriceQuotePerBase, QuoteAmount};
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
#[derive(Clone, Copy, Debug, PartialEq)]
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
}

/// One hot band: how far it is and how hot against the hottest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    distance_bps: f64,
    strength: f64,
}

impl Zone {
    /// Distance from the price to the near edge of the band, never negative.
    #[must_use]
    pub const fn distance_bps(&self) -> f64 {
        self.distance_bps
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
/// Formula: `heat = resting x persistence + traded + liquidated`, all in
/// quote units; `strength = heat / max(heat)`; distance in basis points to
/// the near edge of the band.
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
            (offset_bps.abs() <= keys.max_distance_bps).then(|| (offset_bps, band.heat_quote()))
        })
    };
    let hottest = reachable().map(|(_, heat)| heat).fold(0.0, f64::max);
    let nearest = |above: bool| {
        reachable()
            .filter(|(offset_bps, heat)| {
                (*offset_bps > 0.0) == above && hottest > 0.0 && heat / hottest >= keys.min_strength
            })
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
            .map(|(offset_bps, heat)| Zone {
                distance_bps: offset_bps.abs(),
                strength: heat / hottest,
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

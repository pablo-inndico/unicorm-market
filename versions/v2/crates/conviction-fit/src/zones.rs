//! Zones at several time scales from one-minute candles, causal: a candle
//! counts only once it closed. RESEARCH ONLY (`level-map-conviction`,
//! multi-scale proposal of 2026-12-15).
//!
//! Definitions:
//! - bands are absolute, 5 bps wide: band `i` holds `[r^i, r^(i+1))`,
//!   `r = 1.0005`, as `direction-host::bands`;
//! - each candle spreads its quote volume evenly over the bands between
//!   its low and high (volume profile; Steidlmayer's market profile);
//! - for each scale `tau` in `SCALES`, the profile decays by
//!   `exp(-dt / tau)` before a candle is added, so recent volume weighs
//!   more inside the scale;
//! - a zone is a run of bands at or above the `ZONE_QUANTILE` of the
//!   scale's non-empty bands, adjacent bands joined; its share is its
//!   volume over the scale's total;
//! - readings at `mid`, per scale: `floor@zS = share / (1 + d / 10)` for
//!   the nearest zone whose middle is below `mid`, `ceiling@zS =
//!   -share / (1 + d / 10)` for the nearest whose middle is above, `d` the bps from `mid` to the zone's
//!   near edge (0 inside); and `push@arrival`, the taker imbalance
//!   `(2 buy - volume) / volume` of the last two candles while `mid` is
//!   inside a zone of any scale.
//!
//! Hypothesis: zones that held volume over longer scales repel or attract
//! the price more than short ones, and what the takers do on arrival says
//! which. Validation: the active replay, chosen and judged on separate
//! days, against the same rules without zones.
use std::collections::BTreeMap;

/// The scales, minutes, with their reading suffix.
pub const SCALES: [(u64, &str); 5] = [
    (5, "z5m"),
    (30, "z30m"),
    (120, "z2h"),
    (480, "z8h"),
    (1_440, "z24h"),
];
pub const ZONE_QUANTILE: f64 = 0.8;
const LOG_R: f64 = 0.000_499_875_041_651_0; // ln(1.0005)

/// One closed candle: open time, low, high, close, quote volume, taker buy
/// share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candle {
    pub open_us: u64,
    pub low: f64,
    pub high: f64,
    pub close: f64,
    pub quote: f64,
    pub buy_share: f64,
}

fn band(price: f64) -> i64 {
    (price.ln() / LOG_R).floor() as i64
}

fn price(band: i64) -> f64 {
    (band as f64 * LOG_R).exp()
}

/// A run of strong bands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub low: f64,
    pub high: f64,
    pub share: f64,
}

/// The zones of every scale as the closed candles leave them.
#[derive(Clone, Debug, Default)]
pub struct Zones {
    candles: Vec<Candle>,
    next: usize,
    profiles: Vec<BTreeMap<i64, f64>>,
    pub zones: Vec<Vec<Zone>>,
    last_us: Option<u64>,
}

fn zones_of(profile: &BTreeMap<i64, f64>) -> Vec<Zone> {
    let mut sizes: Vec<f64> = profile.values().copied().filter(|v| *v > 0.0).collect();
    if sizes.len() < 5 {
        return Vec::new();
    }
    sizes.sort_by(f64::total_cmp);
    let cut = sizes[((sizes.len() - 1) as f64 * ZONE_QUANTILE) as usize];
    let total: f64 = sizes.iter().sum();
    let mut out: Vec<(i64, i64, f64)> = Vec::new();
    for (&b, &v) in profile.iter().filter(|(_, v)| **v >= cut) {
        match out.last_mut() {
            Some(run) if b - run.1 <= 1 => {
                run.1 = b;
                run.2 += v;
            }
            _ => out.push((b, b, v)),
        }
    }
    out.into_iter()
        .map(|(lo, hi, v)| Zone {
            low: price(lo),
            high: price(hi + 1),
            share: v / total,
        })
        .collect()
}

impl Zones {
    /// Zones over `candles`, oldest first.
    #[must_use]
    pub fn new(candles: Vec<Candle>) -> Self {
        Self {
            candles,
            profiles: vec![BTreeMap::new(); SCALES.len()],
            zones: vec![Vec::new(); SCALES.len()],
            ..Self::default()
        }
    }

    fn add(&mut self, candle: Candle) {
        let dt_min = self
            .last_us
            .map_or(0.0, |t| (candle.open_us.saturating_sub(t)) as f64 / 6e7);
        self.last_us = Some(candle.open_us);
        let (lo, hi) = (band(candle.low), band(candle.high));
        let each = candle.quote / (hi - lo + 1) as f64;
        for ((minutes, _), profile) in SCALES.iter().zip(self.profiles.iter_mut()) {
            let keep = (-dt_min / *minutes as f64).exp();
            profile.retain(|_, v| {
                *v *= keep;
                *v > 1.0
            });
            for b in lo..=hi {
                *profile.entry(b).or_insert(0.0) += each;
            }
        }
        self.zones = self.profiles.iter().map(zones_of).collect();
    }

    /// Takes every candle closed by `at_us`.
    pub fn advance(&mut self, at_us: u64) {
        while let Some(&c) = self.candles.get(self.next)
            && c.open_us + 60_000_000 <= at_us
        {
            self.add(c);
            self.next += 1;
        }
    }

    /// The readings at `mid`.
    #[must_use]
    pub fn readings(&self, mid: f64) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        let mut inside = false;
        for ((_, suffix), zones) in SCALES.iter().zip(&self.zones) {
            let gap = |z: &Zone| {
                if mid < z.low {
                    (z.low / mid - 1.0) * 1e4
                } else if mid > z.high {
                    (mid / z.high - 1.0) * 1e4
                } else {
                    0.0
                }
            };
            inside |= zones.iter().any(|z| gap(z) == 0.0);
            let below = zones
                .iter()
                .filter(|z| (z.low * z.high).sqrt() <= mid)
                .map(|z| (gap(z), z.share))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let above = zones
                .iter()
                .filter(|z| (z.low * z.high).sqrt() > mid)
                .map(|z| (gap(z), z.share))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, s)) = below {
                out.push((format!("floor@{suffix}"), s / (1.0 + d / 10.0)));
            }
            if let Some((d, s)) = above {
                out.push((format!("ceiling@{suffix}"), -s / (1.0 + d / 10.0)));
            }
        }
        let recent = &self.candles[self.next.saturating_sub(2)..self.next];
        let volume: f64 = recent.iter().map(|c| c.quote).sum();
        if inside && volume > 0.0 {
            let buy: f64 = recent.iter().map(|c| c.quote * c.buy_share).sum();
            out.push(("push@arrival".to_owned(), (2.0 * buy - volume) / volume));
        }
        out
    }
}

#[cfg(test)]
mod spec {
    use super::{Candle, Zones};

    fn candle(minute: u64, low: f64, high: f64, quote: f64) -> Candle {
        Candle {
            open_us: minute * 60_000_000,
            low,
            high,
            close: high,
            quote,
            buy_share: 0.75,
        }
    }

    #[test]
    fn heavy_prices_make_zones_and_only_closed_candles_count() {
        let mut list: Vec<Candle> = (0..20)
            .map(|m| candle(m, 100.0 + m as f64 * 0.2, 100.1 + m as f64 * 0.2, 1e3))
            .collect();
        list.push(candle(20, 100.0, 100.1, 1e6));
        let mut zones = Zones::new(list);
        zones.advance(20 * 60_000_000);
        assert_eq!(zones.next, 20, "the heavy candle has not closed");
        zones.advance(21 * 60_000_000);
        let heavy = zones.zones[0]
            .iter()
            .find(|z| z.low <= 100.05 && z.high >= 100.05)
            .unwrap();
        assert!(heavy.share > 0.9);
        let read = zones.readings(103.0);
        let floor = read.iter().find(|(n, _)| n == "floor@z5m").unwrap().1;
        assert!(floor > 0.0 && floor < heavy.share);
        let inside = zones.readings(100.05);
        let push = inside.iter().find(|(n, _)| n == "push@arrival").unwrap().1;
        assert!((push - 0.5).abs() < 1e-9);
    }
}

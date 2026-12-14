//! Market context of a candidate: where the price sits in its recent range,
//! against the day's VWAP and in which trend regime.
//!
//! Range position. Definition: location of the midpoint between the lowest
//! and highest midpoint of the last 1 h, 4 h and 24 h. Formula:
//! `position = (mid - low) / (high - low)`; distances to both extremes in
//! basis points of the mid. Sources: Donchian channel; Osler (2000),
//! "Support for Resistance: Technical Analysis and Intraday Exchange
//! Rates", FRBNY Economic Policy Review 6(2).
//! VWAP deviation. Formula: `(mid / VWAP - 1) x 10^4` with
//! `VWAP = sum p q / sum q` over aggressor trades since UTC midnight.
//! Source: Berkowitz, Logue and Noser (1988), "The Total Cost of
//! Transactions on the NYSE", Journal of Finance 43(1). Limitation: only
//! trades observed by this process (and its persisted bars) are included.
//! Trend. Formula over the last 60 one-minute closes, `r_i` log returns:
//! `z = ln(c_n / c_0) / sqrt(sum r_i^2)` (the move in units of its own
//! realized volatility; about N(0, 1) for a driftless random walk) and
//! `efficiency = |ln(c_n / c_0)| / sum |r_i|`. Sources: Kaufman (1995),
//! "Smarter Trading" (efficiency ratio); Lo and MacKinlay (1988), "Stock
//! Market Prices Do Not Follow Random Walks", Review of Financial Studies
//! 1(1) (random-walk null); Andersen and Bollerslev (1998) (realized
//! variance).
//! Hypothesis: a candidate entered near the extreme of the last hour in
//! its own direction, or against a clear hourly trend, reaches its target
//! less often than one with room and no opposing trend. Validation:
//! first-passage frequencies per bucket against the clock baseline in the
//! same bucket. The bucket limits and the trend length are hypothesis
//! parameters: defaults of `ContextSettings`, in force through the
//! operation settings snapshot.
use crate::{Direction, MinuteBars};
use v2_operation_settings::ContextSettings;

/// Location of the mid inside a high-low range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangePosition {
    /// 0 at the low, 1 at the high.
    pub position: f64,
    pub to_high_bps: f64,
    pub to_low_bps: f64,
}

/// `None` for a flat or invalid range.
pub fn range_position(mid: f64, high: f64, low: f64) -> Option<RangePosition> {
    let width = high - low;
    if !(width.is_finite() && width > 0.0 && mid.is_finite() && mid > 0.0) {
        return None;
    }
    Some(RangePosition {
        position: (mid - low) / width,
        to_high_bps: (high - mid) / mid * 10_000.0,
        to_low_bps: (mid - low) / mid * 10_000.0,
    })
}

/// Direction and cleanliness of the recent move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trend {
    /// Net move over the sum of absolute moves, 0 to 1.
    pub efficiency: f64,
    /// Net move in units of its realized volatility; signed.
    pub z: f64,
    pub change_bps: f64,
}

/// `None` with fewer than two closes or without any movement.
pub fn trend(closes: &[f64]) -> Option<Trend> {
    let (first, last) = (*closes.first()?, *closes.last()?);
    let returns = closes.windows(2).map(|pair| (pair[1] / pair[0]).ln());
    let (mut squares, mut absolute) = (0.0, 0.0);
    for r in returns {
        squares += r * r;
        absolute += r.abs();
    }
    let net = (last / first).ln();
    if !(squares.is_finite() && squares > 0.0 && net.is_finite()) {
        return None;
    }
    Some(Trend {
        efficiency: net.abs() / absolute,
        z: net / squares.sqrt(),
        change_bps: (last / first - 1.0) * 10_000.0,
    })
}

/// Coarse context of a candidate in its own direction.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ContextBucket {
    /// The hourly range or trend is not known yet.
    Unknown,
    /// Within the last fifth of the hourly range in the trade direction.
    NearExtreme,
    /// The hourly trend opposes the trade by at least one sigma.
    AgainstTrend,
    /// Room in the range and no opposing trend.
    Open,
}

impl ContextBucket {
    pub const ALL: [Self; 4] = [
        Self::Unknown,
        Self::NearExtreme,
        Self::AgainstTrend,
        Self::Open,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::NearExtreme => "near-extreme",
            Self::AgainstTrend => "against-trend",
            Self::Open => "open",
        }
    }
    /// An unrecognized text is `Unknown`.
    pub fn parse(text: &str) -> Self {
        let found = Self::ALL.into_iter().find(|bucket| bucket.name() == text);
        found.unwrap_or(Self::Unknown)
    }
}

/// Context features at one instant. A feature is `None` until its window
/// has been observed: unknown is never replaced by a guess.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarketContext {
    pub range_1h: Option<RangePosition>,
    pub range_4h: Option<RangePosition>,
    pub range_24h: Option<RangePosition>,
    pub vwap_deviation_bps: Option<f64>,
    pub trend_1h: Option<Trend>,
    /// Hour of the day, UTC, 0 to 23.
    pub utc_hour: u8,
}

impl MarketContext {
    /// The bucket of a candidate in `direction`; the extreme outranks the
    /// trend.
    pub fn bucket(&self, direction: Direction, settings: &ContextSettings) -> ContextBucket {
        let (Some(range), Some(trend)) = (self.range_1h, self.trend_1h) else {
            return ContextBucket::Unknown;
        };
        let room = match direction {
            Direction::Up => 1.0 - range.position,
            Direction::Down => range.position,
        };
        if room <= settings.extreme_fraction {
            ContextBucket::NearExtreme
        } else if direction.sign() * trend.z <= -settings.opposing_z {
            ContextBucket::AgainstTrend
        } else {
            ContextBucket::Open
        }
    }
}

impl MinuteBars {
    fn range(&self, now_us: u64, minutes: u64, mid: f64, coverage: f64) -> Option<RangePosition> {
        let bars = self.window(now_us, minutes, coverage)?;
        let high = bars.iter().map(|bar| bar.high).fold(mid, f64::max);
        let low = bars.iter().map(|bar| bar.low).fold(mid, f64::min);
        range_position(mid, high, low)
    }
    /// The context of `mid` at `now_us` from the bars held.
    pub fn context(&self, now_us: u64, mid: f64, settings: &ContextSettings) -> MarketContext {
        let (mut quote, mut base) = (0.0, 0.0);
        for bar in self.today(now_us) {
            quote += bar.traded_quote;
            base += bar.traded_base;
        }
        let vwap = (base > 0.0).then(|| quote / base);
        let closes = self.window(now_us, settings.trend_minutes + 1, settings.min_coverage);
        let closes = closes.map(|bars| bars.iter().map(|bar| bar.close).collect::<Vec<f64>>());
        MarketContext {
            range_1h: self.range(now_us, 60, mid, settings.min_coverage),
            range_4h: self.range(now_us, 240, mid, settings.min_coverage),
            range_24h: self.range(now_us, 1_440, mid, settings.min_coverage),
            vwap_deviation_bps: vwap.map(|vwap| (mid / vwap - 1.0) * 10_000.0),
            trend_1h: closes.and_then(|closes| trend(&closes)),
            utc_hour: ((now_us / 3_600_000_000) % 24) as u8,
        }
    }
}

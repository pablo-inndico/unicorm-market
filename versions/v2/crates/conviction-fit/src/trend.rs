//! The larger trend, and how it limits a lane. RESEARCH ONLY.
//!
//! Definition: for each time constant `tau` of `SCALES`, over closed
//! one-minute candles, `m` is the exponential mean of `ln(close)` and `v`
//! that of the squared one-minute log return. The price against its mean
//! is `z = (ln(mid) - m) / sqrt(v tau / 2)`, `tau` in minutes: for a
//! random walk that distance has variance `v tau / 2`, so `z` is in units
//! of the volatility at every scale. The trend is
//! `T = sum(sqrt(tau) clamp(z, -2, 2)) / sum(sqrt(tau))`: a larger scale
//! weighs more. `bounce` is the same `z` at `BOUNCE_MIN`, outside `T`.
//!
//! Source: time-series momentum (Moskowitz, Ooi and Pedersen (2012),
//! Journal of Financial Economics 104(2)); the exponential mean as trend
//! filter (Bruder et al. (2011), "Trend Filtering Methods for Momentum
//! Strategies"). The `sqrt(tau)` weights are a declared choice.
//! Hypothesis (operator, 2026-12-15): the short signal only times an
//! entry; its side, and whether a small bounce closes a position, belong
//! to the larger trend. Validation: rules chosen on the first days and
//! judged on the later ones by the active replay.
use crate::zones::Candle;

/// Time constants of the trend, minutes.
pub const SCALES: [f64; 4] = [30.0, 120.0, 480.0, 1_440.0];
/// Time constant of the bounce, minutes.
pub const BOUNCE_MIN: f64 = 5.0;
const MINUTE_US: u64 = 60_000_000;

/// The trend of one instant, positive up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrendReading {
    pub trend: f64,
    pub bounce: f64,
}

#[derive(Clone, Copy, Debug)]
struct Scale {
    tau: f64,
    mean: f64,
    variance: f64,
}

impl Scale {
    fn z(&self, log_price: f64) -> f64 {
        let spread = (self.variance * self.tau / 2.0).sqrt();
        if spread > 0.0 {
            (log_price - self.mean) / spread
        } else {
            0.0
        }
    }
}

/// The trend over closed candles.
#[derive(Clone, Debug)]
pub struct Trend {
    candles: Vec<Candle>,
    next: usize,
    last: Option<f64>,
    scales: Vec<Scale>,
}

impl Trend {
    #[must_use]
    pub fn new(candles: Vec<Candle>) -> Self {
        Self {
            candles,
            next: 0,
            last: None,
            scales: Vec::new(),
        }
    }

    /// The reading at `mid`, from the candles closed by `at_us`; `None`
    /// before a day of them.
    pub fn read(&mut self, at_us: u64, mid: f64) -> Option<TrendReading> {
        while let Some(candle) = self.candles.get(self.next)
            && candle.open_us + MINUTE_US <= at_us
        {
            let log = candle.close.ln();
            let square = self.last.map_or(0.0, |was| (log - was).powi(2));
            if self.last.is_none() {
                self.scales = SCALES
                    .iter()
                    .chain([&BOUNCE_MIN])
                    .map(|tau| Scale {
                        tau: *tau,
                        mean: log,
                        variance: 0.0,
                    })
                    .collect();
            }
            for scale in &mut self.scales {
                let w = (-1.0 / scale.tau).exp();
                scale.mean = w * scale.mean + (1.0 - w) * log;
                scale.variance = w * scale.variance + (1.0 - w) * square;
            }
            self.last = Some(log);
            self.next += 1;
        }
        if self.next < 1_440 || mid <= 0.0 {
            return None;
        }
        let log = mid.ln();
        let (bounce, scales) = self.scales.split_last()?;
        let (sum, weight) = scales.iter().fold((0.0, 0.0), |(sum, weight), s| {
            let w = s.tau.sqrt();
            (sum + w * s.z(log).clamp(-2.0, 2.0), weight + w)
        });
        Some(TrendReading {
            trend: sum / weight,
            bounce: bounce.z(log),
        })
    }
}

/// What the trend decides for a lane.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gate {
    /// Nothing, as live.
    None,
    /// The side of an open.
    Side,
    /// The side, and the close: the signal alone does not close while the
    /// trend holds, and a trend that turns closes.
    Hold,
    /// As `Hold`, opening only while the price bounces against the trend.
    Bounce,
}

impl Gate {
    /// A short name for the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Side => " + trend side",
            Self::Hold => " + trend side and hold",
            Self::Bounce => " + trend hold, entry on bounce",
        }
    }

    /// Whether the manager may act: `side` is the open side, `leans` the
    /// signal's, both `1` or `-1`.
    #[must_use]
    pub fn lets(self, side: Option<f64>, leans: f64, trend: Option<TrendReading>) -> bool {
        if self == Self::None {
            return true;
        }
        let Some(trend) = trend else {
            return side.is_some();
        };
        match side {
            None => {
                leans * trend.trend > 0.0 && (self != Self::Bounce || leans * trend.bounce < 0.0)
            }
            Some(side) => self == Self::Side || leans * side > 0.0,
        }
    }

    /// Whether the trend closes the position on `side`.
    #[must_use]
    pub fn ends(self, side: Option<f64>, trend: Option<TrendReading>) -> bool {
        matches!(self, Self::Hold | Self::Bounce)
            && side
                .zip(trend)
                .is_some_and(|(side, t)| side * t.trend <= 0.0)
    }
}

#[cfg(test)]
#[path = "trend_spec.rs"]
mod spec;

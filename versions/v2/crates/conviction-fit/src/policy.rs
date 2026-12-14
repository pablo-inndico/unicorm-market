//! How a lane turns the instant's conviction into what the exposure
//! manager sees: as is (live), averaged over a fixed span, or averaged
//! over the time the current volatility needs to pay the round trip,
//! holding the position at least that long.
//!
//! Definition (diffusion scaling, Bachelier; Bouchaud and Potters (2003),
//! *Theory of Financial Risk*, ch. 2): with `s` the realised move over the
//! barrier horizon `H` (`ActivityReading::fast_bps`, else `sigma_bps`),
//! the typical move over `T` is `s sqrt(T / H)`; it equals `m` round
//! trips `R` at `T = H (m R / s)^2`, clamped to `[T_MIN, T_MAX]`.
//! Hypothesis: a decision held for less than `T` is paid in fees, not in
//! moves. Validation: `m` chosen on the first days, judged on the rest by
//! the active replay.
use v2_entry_flow::ActivityReading;

pub const T_MIN_US: u64 = 30_000_000;
pub const T_MAX_US: u64 = 3_600_000_000;

/// The averaging and the minimum hold of a lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    /// The instant's conviction, as live.
    Raw,
    /// Exponential average with a fixed time constant; no hold.
    Fixed { tau_us: u64 },
    /// Time constant and minimum hold `T(m)` from the volatility.
    Volatility { m: f64 },
}

impl Policy {
    /// A short name for the report.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Raw => "live (instant)".to_owned(),
            Self::Fixed { tau_us } => format!("average {} s", tau_us / 1_000_000),
            Self::Volatility { m } => format!("volatility m={m}"),
        }
    }

    /// The time constant and the hold at this instant.
    #[must_use]
    pub fn span_us(
        self,
        activity: Option<ActivityReading>,
        horizon_us: u64,
        round_trip_bps: f64,
    ) -> (u64, u64) {
        match self {
            Self::Raw => (0, 0),
            Self::Fixed { tau_us } => (tau_us, 0),
            Self::Volatility { m } => {
                let t = activity
                    .map(|a| a.fast_bps.filter(|f| *f > 0.0).unwrap_or(a.sigma_bps))
                    .filter(|s| *s > 0.0)
                    .map_or(T_MAX_US, |s| {
                        (horizon_us as f64 * (m * round_trip_bps / s).powi(2)) as u64
                    });
                let t = t.clamp(T_MIN_US, T_MAX_US);
                (t, t)
            }
        }
    }
}

/// An exponential average over irregular instants.
#[derive(Clone, Copy, Debug, Default)]
pub struct Average {
    last: Option<(u64, f64)>,
}

impl Average {
    /// Folds `value` at `at` with time constant `tau_us`; `0` passes it.
    pub fn push(&mut self, at: u64, value: f64, tau_us: u64) -> f64 {
        let next = match self.last {
            Some((then, mean)) if tau_us > 0 => {
                let w = (-((at.saturating_sub(then)) as f64) / tau_us as f64).exp();
                w * mean + (1.0 - w) * value
            }
            _ => value,
        };
        self.last = Some((at, next));
        next
    }
}

#[cfg(test)]
mod spec {
    use super::{Average, Policy, T_MIN_US};
    use v2_entry_flow::ActivityReading;

    #[test]
    fn calm_markets_wait_longer_and_averages_follow_slowly() {
        let read = |fast| ActivityReading {
            sigma_bps: 20.0,
            fast_bps: Some(fast),
            expansion: None,
            rank: None,
            room: 2.0,
        };
        let p = Policy::Volatility { m: 1.0 };
        // s = 20 bps over 600 s, R = 10: T = 600 (10/20)^2 = 150 s.
        assert_eq!(
            p.span_us(Some(read(20.0)), 600_000_000, 10.0).0,
            150_000_000
        );
        assert_eq!(
            p.span_us(Some(read(10.0)), 600_000_000, 10.0).0,
            600_000_000
        );
        assert_eq!(p.span_us(Some(read(500.0)), 600_000_000, 10.0).0, T_MIN_US);
        let mut a = Average::default();
        assert_eq!(a.push(0, 1.0, 10), 1.0);
        let next = a.push(10, -1.0, 10);
        assert!((next - (2.0 * (-1.0f64).exp() - 1.0)).abs() < 1e-12);
    }
}

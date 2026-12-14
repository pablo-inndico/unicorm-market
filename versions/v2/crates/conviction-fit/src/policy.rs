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

/// When a lane takes what it is winning, before the manager closes.
///
/// `Vol(q)`: the net after the exit fee reaches `q` times the current
/// move over the barrier horizon, in bps of the held notional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Take {
    /// Never: the manager alone closes.
    Never,
    /// As soon as the net after the exit is above one cent.
    Any,
    Vol(f64),
}

impl Take {
    /// A short name for the report.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Never => String::new(),
            Self::Any => " + take any profit".to_owned(),
            Self::Vol(q) => format!(" + take at {q} x volatility"),
        }
    }

    /// Whether `net` on `held` notional is enough now.
    #[must_use]
    pub fn reached(self, net: f64, held: f64, activity: Option<ActivityReading>) -> bool {
        match self {
            Self::Never => false,
            Self::Any => net > 0.01,
            Self::Vol(q) => activity.is_some_and(|a| {
                let s = a.fast_bps.filter(|f| *f > 0.0).unwrap_or(a.sigma_bps);
                net > 0.0 && net / held * 10_000.0 >= q * s
            }),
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
        // 0.25 x 20 bps = 5 bps: 0.30 $ on 500 is 6 bps.
        assert!(super::Take::Vol(0.25).reached(0.30, 500.0, Some(read(20.0))));
        assert!(!super::Take::Vol(0.25).reached(0.20, 500.0, Some(read(20.0))));
        assert!(super::Take::Any.reached(0.02, 500.0, None));
        assert!(!super::Take::Never.reached(9.0, 500.0, None));
        let next = a.push(10, -1.0, 10);
        assert!((next - (2.0 * (-1.0f64).exp() - 1.0)).abs() < 1e-12);
    }
}

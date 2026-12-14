//! How much the price is moving, against its own day and against the
//! cost of a round trip. MEASUREMENT: it carries no side.
//!
//! Definitions, with one midpoint per second:
//! - `sigma` is the realized volatility over the barrier horizon `H`
//!   (`entry-flow::barriers`), in bps per `H`;
//! - `fast` is the same estimator over the last `exposure.fast_us`,
//!   scaled to `H`: `sqrt(sum r_i^2 x H / span) x 10^4`;
//! - `expansion = fast / sigma`: above 1 the range is opening, below 1
//!   it is closing;
//! - `rank` is the share of the day's `sigma` samples (one every
//!   `conviction.sample_us` over `conviction.window_us`) below the
//!   current one: low ranks are a compressed market;
//! - `room = max(sigma, fast) / round_trip_cost_bps`: how many round
//!   trips the expected move over `H` pays.
//!
//! Source: volatility clusters and mean-reverts, so quiet stretches are
//! followed by active ones without a side (Mandelbrot (1963); Engle
//! (1982), Econometrica 50(4)); realized variance from high-frequency
//! returns, Andersen and Bollerslev (1998). Hypothesis: a small edge only
//! pays when the expected move covers its costs, and the opening of a
//! compressed range is the moment such a move starts. Validation: net
//! result of exposure changes by `room` and `expansion` buckets.
use std::collections::VecDeque;

use v2_runtime_core::UnixMicros;

const SAMPLE_US: u64 = 1_000_000;

/// The activity of one instant.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActivityReading {
    pub sigma_bps: f64,
    pub fast_bps: Option<f64>,
    pub expansion: Option<f64>,
    pub rank: Option<f64>,
    pub room: f64,
}

/// Fast window, day reservoir and the latest reading.
#[derive(Clone, Debug)]
pub struct Activity {
    horizon_us: u64,
    fast_us: u64,
    sample_us: u64,
    window_us: u64,
    min_samples: usize,
    fast: VecDeque<(UnixMicros, f64)>,
    day: VecDeque<(UnixMicros, f64)>,
    rank: Option<f64>,
}

impl Activity {
    /// `horizon_us` of the barrier window, the fast span, and the day
    /// reservoir's cadence, length and minimum count.
    #[must_use]
    pub const fn new(
        horizon_us: u64,
        fast_us: u64,
        (sample_us, window_us, min_samples): (u64, u64, usize),
    ) -> Self {
        Self {
            horizon_us,
            fast_us,
            sample_us,
            window_us,
            min_samples,
            fast: VecDeque::new(),
            day: VecDeque::new(),
            rank: None,
        }
    }

    /// The day's sigma samples, oldest first.
    #[must_use]
    pub fn day(&self) -> crate::Samples {
        self.day.iter().copied().collect()
    }

    /// Resumes the day's sigma samples a previous process kept.
    pub fn resume(&mut self, sigma: crate::Samples) {
        self.day = sigma.into_iter().collect();
    }

    fn fast_bps(&self) -> Option<f64> {
        let (first, last) = (self.fast.front()?.0, self.fast.back()?.0);
        let span = last.saturating_sub(first);
        if span < self.fast_us / 2 || self.fast.len() < 10 {
            return None;
        }
        let squares: f64 = self
            .fast
            .iter()
            .zip(self.fast.iter().skip(1))
            .map(|((_, a), (_, b))| (b / a).ln().powi(2))
            .sum();
        Some((squares * self.horizon_us as f64 / span as f64).sqrt() * 10_000.0)
    }

    /// One instant at `mid`, with the barrier window's `sigma_bps` and the
    /// round trip it must pay; `None` while `sigma` is unknown.
    pub fn observe(
        &mut self,
        at_us: UnixMicros,
        mid: f64,
        sigma_bps: Option<f64>,
        round_trip_bps: f64,
    ) -> Option<ActivityReading> {
        if mid.is_finite()
            && mid > 0.0
            && self
                .fast
                .back()
                .is_none_or(|(at, _)| at_us >= at + SAMPLE_US)
        {
            self.fast.push_back((at_us, mid));
        }
        while self
            .fast
            .front()
            .is_some_and(|(at, _)| at + self.fast_us < at_us)
        {
            self.fast.pop_front();
        }
        let sigma = sigma_bps.filter(|s| s.is_finite() && *s > 0.0)?;
        if self
            .day
            .back()
            .is_none_or(|(at, _)| at_us >= at + self.sample_us)
        {
            self.day.push_back((at_us, sigma));
            while self
                .day
                .front()
                .is_some_and(|(at, _)| at + self.window_us < at_us)
            {
                self.day.pop_front();
            }
            self.rank = (self.day.len() >= self.min_samples).then(|| {
                let below = self.day.iter().filter(|(_, s)| *s < sigma).count();
                below as f64 / self.day.len() as f64
            });
        }
        let fast = self.fast_bps();
        let move_bps = fast.map_or(sigma, |fast| fast.max(sigma));
        Some(ActivityReading {
            sigma_bps: sigma,
            fast_bps: fast,
            expansion: fast.map(|fast| fast / sigma),
            rank: self.rank,
            room: move_bps / round_trip_bps.max(f64::MIN_POSITIVE),
        })
    }
}

#[cfg(test)]
mod spec {
    use super::Activity;

    const S: u64 = 1_000_000;

    #[test]
    fn a_range_that_opens_shows_expansion_and_more_room() {
        let mut activity = Activity::new(600 * S, 120 * S, (10 * S, 86_400 * S, 3));
        let mut reading = None;
        // Two minutes of a calm tick, then two of a wide one.
        for i in 0..240u64 {
            let step = if i < 120 { 0.0001 } else { 0.0010 };
            let mid = 100.0 * (1.0 + if i % 2 == 0 { step } else { -step });
            reading = activity.observe(i * S, mid, Some(20.0), 10.0);
        }
        let reading = reading.expect("sigma known");
        let fast = reading.fast_bps.expect("fast window covered");
        // Returns of about 20 bps each second, scaled to ten minutes.
        assert!(fast > 400.0, "{fast}");
        assert!(reading.expansion.unwrap() > 10.0);
        assert!((reading.room - fast / 10.0).abs() < 1e-9);
    }

    #[test]
    fn the_rank_places_sigma_in_its_day() {
        let mut activity = Activity::new(600 * S, 120 * S, (10 * S, 86_400 * S, 3));
        for (i, sigma) in [30.0, 20.0, 10.0, 15.0].into_iter().enumerate() {
            let reading = activity
                .observe(i as u64 * 10 * S, 100.0, Some(sigma), 10.0)
                .unwrap();
            if i == 3 {
                // 15 is above one of the four samples: 10.
                assert_eq!(reading.rank, Some(0.25));
            }
        }
        assert!(activity.observe(50 * S, 100.0, None, 10.0).is_none());
    }
}

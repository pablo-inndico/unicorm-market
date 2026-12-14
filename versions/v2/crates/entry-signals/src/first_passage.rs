//! Empirical first-passage outcomes of signal candidates.
//!
//! Definition: for a candidate with a target and a stop distance and a
//! deadline, which of the three is reached first by the midpoint.
//! Formula: `r_t = sign x (mid_t / mid_0 - 1) x 10^4`; Stop if
//! `r_t <= -stop`, else Target if `r_t >= target`, else Timeout at the
//! deadline with `r_T`. Probabilities are the Dirichlet(1, 1, 1) posterior
//! mean `(n_k + 1) / (n + 3)` over the most recent resolved candidates.
//! Sources: triple-barrier labelling, Lopez de Prado (2018), "Advances in
//! Financial Machine Learning", ch. 3; rule of succession (Laplace) as the
//! Dirichlet-multinomial posterior mean.
//! Hypothesis: the frequencies of earlier candidates of one signal and side
//! estimate the probabilities of the next one. Validation: walk-forward by
//! construction (only resolved, earlier outcomes are counted); reliability
//! is checked per run by comparing predicted and realized frequencies.
//! Limitations: the stop is checked first when both barriers are crossed
//! between two observations; overlapping candidates are not independent, so
//! the effective sample is smaller than the count; this is a provisional
//! empirical estimate, not an admitted V2-6 model.
use crate::Direction;
use std::collections::VecDeque;

/// How a virtual path ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathOutcome {
    Target,
    Stop,
    /// Deadline reached; signed return in basis points (favourable > 0).
    Timeout {
        return_bps: f64,
    },
    /// Unobserved for too long: excluded from every estimate.
    Censored,
}

/// One candidate followed on the midpoint, without any fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualPath {
    direction: Direction,
    origin_mid: f64,
    target_bps: f64,
    stop_bps: f64,
    deadline_at_us: u64,
    last_seen_us: u64,
    /// Longest time the path may go unobserved and still be labelled.
    max_gap_us: u64,
}

impl VirtualPath {
    pub fn open(
        direction: Direction,
        origin_mid: f64,
        target_bps: f64,
        stop_bps: f64,
        opened_at_us: u64,
        horizon_us: u64,
        max_gap_us: u64,
    ) -> Self {
        Self {
            direction,
            origin_mid,
            target_bps,
            stop_bps,
            deadline_at_us: opened_at_us.saturating_add(horizon_us),
            last_seen_us: opened_at_us,
            max_gap_us,
        }
    }
    /// Signed return of `mid` against the origin, in basis points.
    pub fn return_bps(&self, mid: f64) -> f64 {
        self.direction.sign() * (mid / self.origin_mid - 1.0) * 10_000.0
    }
    /// Missing observations cannot resolve a price barrier. A missed deadline or
    /// a gap beyond the sampling contract censors the outstanding path.
    pub fn blind_at(&self, now_us: u64) -> Option<PathOutcome> {
        (now_us >= self.deadline_at_us
            || now_us.saturating_sub(self.last_seen_us) > self.max_gap_us)
            .then_some(PathOutcome::Censored)
    }
    /// Offers a midpoint; returns the outcome when the path ends on it.
    pub fn observe(&mut self, now_us: u64, mid: f64) -> Option<PathOutcome> {
        let gap = now_us.saturating_sub(self.last_seen_us);
        self.last_seen_us = now_us;
        if gap > self.max_gap_us {
            return Some(PathOutcome::Censored);
        }
        let return_bps = self.return_bps(mid);
        if return_bps <= -self.stop_bps {
            Some(PathOutcome::Stop)
        } else if return_bps >= self.target_bps {
            Some(PathOutcome::Target)
        } else if now_us >= self.deadline_at_us {
            Some(PathOutcome::Timeout { return_bps })
        } else {
            None
        }
    }
}

/// Smoothed first-passage frequencies of one signal and side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstPassageEstimate {
    pub target: f64,
    pub stop: f64,
    pub timeout: f64,
    /// Mean signed return of the timeouts, in basis points; 0 without any.
    pub mean_timeout_return_bps: f64,
    /// Population variance of the timeout returns, in basis points squared.
    pub timeout_return_variance: f64,
    /// Resolved outcomes behind the estimate.
    pub samples: usize,
}

/// The most recent resolved outcomes of one signal and side.
#[derive(Clone, Debug)]
pub struct FirstPassageSample {
    capacity: usize,
    outcomes: VecDeque<PathOutcome>,
}

impl FirstPassageSample {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            outcomes: VecDeque::with_capacity(capacity),
        }
    }
    /// Adds a resolved outcome. Censored paths carry no information.
    pub fn record(&mut self, outcome: PathOutcome) {
        if outcome == PathOutcome::Censored {
            return;
        }
        if self.outcomes.len() == self.capacity {
            self.outcomes.pop_front();
        }
        self.outcomes.push_back(outcome);
    }
    pub fn len(&self) -> usize {
        self.outcomes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.outcomes.is_empty()
    }
    /// `None` below `minimum` outcomes: no probability is stated on a
    /// sample too small to mean anything.
    pub fn estimate(&self, minimum: usize) -> Option<FirstPassageEstimate> {
        let samples = self.outcomes.len();
        if samples < minimum.max(1) {
            return None;
        }
        let (mut targets, mut stops) = (0usize, 0usize);
        let mut returns = Vec::new();
        for outcome in &self.outcomes {
            match *outcome {
                PathOutcome::Target => targets += 1,
                PathOutcome::Stop => stops += 1,
                PathOutcome::Timeout { return_bps } => returns.push(return_bps),
                PathOutcome::Censored => {}
            }
        }
        let smoothed = |count: usize| (count as f64 + 1.0) / (samples as f64 + 3.0);
        let timeouts = returns.len();
        let mean = match timeouts {
            0 => 0.0,
            n => returns.iter().sum::<f64>() / n as f64,
        };
        let variance = match timeouts {
            0 => 0.0,
            n => returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / n as f64,
        };
        Some(FirstPassageEstimate {
            target: smoothed(targets),
            stop: smoothed(stops),
            timeout: smoothed(timeouts),
            mean_timeout_return_bps: mean,
            timeout_return_variance: variance,
            samples,
        })
    }
}

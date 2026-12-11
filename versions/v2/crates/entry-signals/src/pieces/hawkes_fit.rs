//! Fitted self-exciting intensity. EXPERIMENTAL.
//!
//! Definition: the intensity of one stream of events is modelled as
//! `lambda(t) = mu + n x beta x sum(exp(-beta x (t - t_i)))` over the
//! earlier events `t_i`: a baseline `mu` plus an exponential kernel whose
//! integral is the branching ratio `n`, the average number of events each
//! event triggers.
//! Formula: `mu`, `n` and `beta` are fitted by expectation-maximisation.
//! With `A_i = sum(exp(-beta x (t_i - t_j)))` and `B_i = sum((t_i - t_j)
//! x exp(-beta x (t_i - t_j)))`, both carried by recursion,
//! `mu <- sum(mu / lambda_i) / T`,
//! `n <- sum(n beta A_i / lambda_i) / sum(1 - exp(-beta (T - t_i)))`,
//! `beta <- sum(n beta A_i / lambda_i) / sum(n beta B_i / lambda_i)`.
//! Stationarity is enforced: `n` never exceeds `max_branching`, itself
//! bounded below one by the settings.
//! Units: exchange event times in microseconds in; the baseline and the
//! decay per second and a dimensionless ratio out.
//! Source: Hawkes (1971), Biometrika 58(1); the EM steps follow Lewis and
//! Mohler (2011), "A nonparametric EM algorithm for multiscale Hawkes
//! processes", restricted to one exponential kernel.
//! Honest status: a fixed number of EM steps from a fixed start, so the
//! result is deterministic but not guaranteed converged; events sharing a
//! timestamp are treated as distinct. Nothing is validated on market data.
use crate::units::{EventsPerSecond, Fraction};
use v2_operation_settings::HawkesPieceSettings;

use super::units;

/// Exchange event times of one stream inside one window.
#[derive(Clone, Debug, PartialEq)]
pub struct EventWindow {
    pub start_us: u64,
    pub end_us: u64,
    /// Ascending, each inside the window.
    pub times_us: Vec<u64>,
}

/// One fitted intensity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HawkesFit {
    pub baseline_per_s: EventsPerSecond,
    /// Average events triggered by one event; below one by construction.
    pub branching: Fraction,
    pub decay_per_s: EventsPerSecond,
    pub events: usize,
}

/// Why a window could not be fitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FitError {
    /// Fewer events than `min_events`.
    TooFewEvents,
    /// Empty window, or times unordered or outside it.
    InvalidWindow,
    /// The fit left the finite numbers.
    NotFinite,
}

/// Fits the intensity of `window`.
pub fn fit_hawkes(window: &EventWindow, keys: &HawkesPieceSettings) -> Result<HawkesFit, FitError> {
    if window.times_us.len() < keys.min_events {
        return Err(FitError::TooFewEvents);
    }
    let ordered = window.times_us.windows(2).all(|pair| pair[0] <= pair[1]);
    let inside = window
        .times_us
        .first()
        .is_some_and(|first| *first >= window.start_us)
        && window
            .times_us
            .last()
            .is_some_and(|last| *last <= window.end_us);
    if !(ordered && inside && window.end_us > window.start_us) {
        return Err(FitError::InvalidWindow);
    }
    let seconds = |us: u64| units::seconds_from_micros(us.saturating_sub(window.start_us));
    let span = seconds(window.end_us);
    let times: Vec<f64> = window.times_us.iter().map(|at| seconds(*at)).collect();
    let count = times.len() as f64;
    let mut fit = HawkesFit {
        baseline_per_s: count / span / 2.0,
        branching: 0.5,
        decay_per_s: count / span,
        events: times.len(),
    };
    for _ in 0..keys.em_iterations {
        fit = step(fit, &times, span, keys.max_branching);
    }
    let finite = fit.baseline_per_s.is_finite() && fit.branching.is_finite();
    if finite && fit.decay_per_s.is_finite() {
        Ok(fit)
    } else {
        Err(FitError::NotFinite)
    }
}

/// One EM step over `times`, in seconds from the window start.
fn step(fit: HawkesFit, times: &[f64], span: f64, max_branching: f64) -> HawkesFit {
    let (mu, gain, beta) = (
        fit.baseline_per_s,
        fit.branching * fit.decay_per_s,
        fit.decay_per_s,
    );
    let (mut echo, mut echo_age) = (0.0, 0.0);
    let (mut immigrants, mut triggered, mut triggered_age, mut exposure) = (0.0, 0.0, 0.0, 0.0);
    let mut earlier: Option<f64> = None;
    for at in times {
        if let Some(earlier) = earlier {
            let gap = at - earlier;
            let fade = (-beta * gap).exp();
            echo_age = fade * (echo_age + gap * (1.0 + echo));
            echo = fade * (1.0 + echo);
        }
        let intensity = mu + gain * echo;
        immigrants += mu / intensity;
        triggered += gain * echo / intensity;
        triggered_age += gain * echo_age / intensity;
        exposure += 1.0 - (-beta * (span - at)).exp();
        earlier = Some(*at);
    }
    let decay_per_s = if triggered > 0.0 && triggered_age > 0.0 {
        triggered / triggered_age
    } else {
        beta
    };
    HawkesFit {
        baseline_per_s: immigrants / span,
        branching: (triggered / exposure).min(max_branching),
        decay_per_s,
        events: fit.events,
    }
}

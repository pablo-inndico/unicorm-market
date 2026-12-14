//! Sections of the in-trade supervision: the conditional first-passage
//! grid, the continue-versus-exit rule (Position Risk tier 1), the profit
//! ratchet, the extension limits, the response curve and the volatility
//! forecast. Defaults are hypothesis parameters to be frozen from measured
//! distributions before any acceptance run; every dynamic action is off by
//! default.
use std::fmt;
use std::str::FromStr;

/// The eight horizons of the response curve, in seconds, ascending.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Horizons(pub [u64; 8]);

impl FromStr for Horizons {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        let mut values = [0u64; 8];
        let mut parts = text.split(',');
        for value in &mut values {
            *value = parts.next().ok_or(())?.trim().parse().map_err(|_| ())?;
        }
        match parts.next() {
            None => Ok(Self(values)),
            Some(_) => Err(()),
        }
    }
}

impl fmt::Debug for Horizons {
    /// Canonical text form: the same one `from_str` reads.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, value) in self.0.iter().enumerate() {
            let separator = if index == 0 { "" } else { "," };
            write!(f, "{separator}{value}")?;
        }
        Ok(())
    }
}

section! {
    /// Continue-versus-exit rule (`risk-engine::tier1`).
    SupervisionSettings, "supervision" {
        /// Period of the in-trade re-evaluation and of the path samples.
        cadence_secs: u64 = 5,
        /// Shortest holding time before an economic exit or reduction.
        min_hold_secs: u64 = 30,
        /// Advantage of leaving, beyond its error, that exits.
        materiality_exit_bps: f64 = 2.0,
        /// Advantage of leaving, beyond its error, that reduces.
        materiality_reduce_bps: f64 = 0.5,
        /// Standard errors of the advantage that are discounted.
        uncertainty_multiple: f64 = 1.0,
        /// Price of one basis point of remaining standard deviation.
        risk_aversion: f64 = 0.05,
        /// Consecutive evaluations that must agree before acting.
        persistence_evals: u8 = 3,
        reduce_fraction: f64 = 0.5,
        /// Oldest outlook a decision may rest on.
        outlook_max_age_ms: u64 = 10_000,
    }
}

section! {
    /// Conditional first-passage grid (`entry-signals::remaining_passage`).
    PassageSettings, "passage" {
        /// Cells along the remaining-time axis.
        time_bins: usize = 6,
        /// Cells along the stop-to-target axis.
        position_bins: usize = 10,
        /// Weight of the driftless prior, in pseudo-observations.
        prior_strength: f64 = 20.0,
        /// Resolved paths a cell needs before it supports a decision.
        min_cell_samples: usize = 30,
        /// Scored predictions required before the grid is admitted.
        min_scored: usize = 100,
        /// Brier score the grid may exceed the prior's by and stay admitted.
        brier_tolerance: f64 = 0.0,
    }
}

section! {
    /// Move the stop to break-even plus costs after a favourable run.
    RatchetSettings, "ratchet" {
        enabled: bool = false,
        /// Share of the target distance that triggers the move.
        trigger_fraction: f64 = 0.7,
    }
}

section! {
    /// Staying beyond the target or the deadline. Never beyond the stop.
    ExtensionSettings, "extension" {
        enabled: bool = false,
        /// Share of the target distance where the decision is taken.
        approach_fraction: f64 = 0.9,
        /// Fraction closed at the target when the rest is extended.
        partial_fraction: f64 = 0.5,
        /// Trailing distance of the remainder's stop, in volatility units.
        trail_sigma_multiple: f64 = 1.0,
        /// Advantage of extending, beyond its error, that is required.
        min_advantage_bps: f64 = 1.0,
        max_renewals: u8 = 1,
        /// Longest total holding time, renewals included.
        max_total_holding_secs: u64 = 1_800,
    }
}

section! {
    /// Response curve of each signal (`entry-signals::response`).
    ResponseSettings, "response" {
        horizons_secs: Horizons = Horizons([1, 5, 15, 30, 60, 120, 300, 600]),
        /// Candidates a horizon needs before its mean is stated.
        min_candidates: usize = 50,
        /// Standard errors discounted from the advantage over the control.
        uncertainty_multiple: f64 = 1.0,
    }
}

section! {
    /// Volatility forecast (`entry-signals::volatility`).
    VolatilitySettings, "volatility" {
        short_minutes: u64 = 10,
        medium_minutes: u64 = 60,
        long_minutes: u64 = 1_440,
    }
}

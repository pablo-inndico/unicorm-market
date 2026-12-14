//! Validation of the supervision sections. A file can make the dynamic
//! exits stricter; it cannot remove the persistence, the materiality band
//! or the sample floor that keep seconds-scale noise from ending a trade.
use crate::OperationCandidate;

/// Fewest resolved paths a grid cell may support a decision with.
pub const CELL_SAMPLE_FLOOR: usize = 10;

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn share(value: f64) -> bool {
    value > 0.0 && value < 1.0
}

impl OperationCandidate {
    /// The first supervision key outside its admissible range.
    pub(crate) fn invalid_exit_key(&self) -> Option<&'static str> {
        let (s, p, e) = (&self.supervision, &self.passage, &self.extension);
        let (response, v) = (&self.response, &self.volatility);
        let horizons = response.horizons_secs.0;
        let ascending = horizons[0] > 0 && horizons.windows(2).all(|pair| pair[0] < pair[1]);
        let horizon = self.barriers.horizon_secs;
        let checks = [
            (
                "supervision.cadence_secs",
                s.cadence_secs > 0 && s.cadence_secs < horizon,
            ),
            ("supervision.min_hold_secs", s.min_hold_secs < horizon),
            (
                "supervision.materiality_reduce_bps",
                positive(s.materiality_reduce_bps),
            ),
            (
                "supervision.materiality_exit_bps",
                s.materiality_exit_bps.is_finite()
                    && s.materiality_exit_bps >= s.materiality_reduce_bps,
            ),
            (
                "supervision.uncertainty_multiple",
                s.uncertainty_multiple.is_finite() && s.uncertainty_multiple >= 0.0,
            ),
            (
                "supervision.risk_aversion",
                s.risk_aversion.is_finite() && s.risk_aversion >= 0.0,
            ),
            ("supervision.persistence_evals", s.persistence_evals >= 1),
            ("supervision.reduce_fraction", share(s.reduce_fraction)),
            (
                "supervision.outlook_max_age_ms",
                s.outlook_max_age_ms >= s.cadence_secs * 1_000,
            ),
            ("passage.time_bins", (1..=64).contains(&p.time_bins)),
            ("passage.position_bins", (2..=64).contains(&p.position_bins)),
            ("passage.prior_strength", positive(p.prior_strength)),
            (
                "passage.min_cell_samples",
                p.min_cell_samples >= CELL_SAMPLE_FLOOR,
            ),
            ("passage.min_scored", p.min_scored >= CELL_SAMPLE_FLOOR),
            (
                "passage.brier_tolerance",
                p.brier_tolerance.is_finite() && p.brier_tolerance >= 0.0,
            ),
            (
                "ratchet.trigger_fraction",
                share(self.ratchet.trigger_fraction),
            ),
            ("extension.approach_fraction", share(e.approach_fraction)),
            ("extension.partial_fraction", share(e.partial_fraction)),
            (
                "extension.trail_sigma_multiple",
                positive(e.trail_sigma_multiple),
            ),
            (
                "extension.min_advantage_bps",
                e.min_advantage_bps.is_finite() && e.min_advantage_bps >= 0.0,
            ),
            (
                "extension.max_total_holding_secs",
                e.max_total_holding_secs >= horizon,
            ),
            (
                "response.horizons_secs",
                ascending && horizons[7] <= horizon,
            ),
            ("response.min_candidates", response.min_candidates >= 2),
            (
                "response.uncertainty_multiple",
                response.uncertainty_multiple.is_finite() && response.uncertainty_multiple >= 0.0,
            ),
            ("volatility.short_minutes", v.short_minutes >= 2),
            (
                "volatility.medium_minutes",
                v.medium_minutes > v.short_minutes,
            ),
            (
                "volatility.long_minutes",
                v.long_minutes > v.medium_minutes && v.long_minutes <= 1_440,
            ),
        ];
        checks.iter().find(|(_, valid)| !valid).map(|(key, _)| *key)
    }
}

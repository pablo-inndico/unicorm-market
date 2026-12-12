//! Validation of an operation-settings candidate. Limits that protect the
//! operation (warm-up, sample size, control advantage) have floors that no
//! file can lower.
use crate::{OperationCandidate, OperationSettingsError};

/// Fewest resolved outcomes a first-passage probability may rest on.
pub const SAMPLE_FLOOR: usize = 30;

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

impl OperationCandidate {
    /// The first key whose value is outside its admissible range.
    pub fn validate(&self) -> Result<(), OperationSettingsError> {
        let (ofi, sweep, depletion) = (&self.ofi, &self.sweep, &self.depletion);
        let (context, barriers, cadence) = (&self.context, &self.barriers, &self.cadence);
        let (calibration, warmup, control) = (&self.calibration, &self.warmup, &self.control);
        let checks = [
            ("retention.window_us", (60_000_000..=86_400_000_000).contains(&self.retention.window_us)),
            ("retention.run_bytes", (2_097_152..=2_147_483_648).contains(&self.retention.run_bytes)),
            ("retention.report_rows", (32..=16_384).contains(&self.retention.report_rows)),
            (
                "ofi.fast_window_ms",
                ofi.fast_window_ms > 0 && ofi.fast_window_ms < ofi.slow_window_ms,
            ),
            ("ofi.scale_samples", ofi.scale_samples >= 2),
            (
                "ofi.scale_minimum",
                (2..=ofi.scale_samples).contains(&ofi.scale_minimum),
            ),
            ("ofi.z_threshold", positive(ofi.z_threshold)),
            ("sweep.window_ms", sweep.window_ms > 0),
            ("sweep.min_range_bps", positive(sweep.min_range_bps)),
            ("sweep.min_prices", sweep.min_prices >= 2),
            (
                "sweep.min_share",
                sweep.min_share > 0.5 && sweep.min_share <= 1.0,
            ),
            (
                "depletion.exhausted",
                depletion.exhausted > 0.0 && depletion.exhausted <= 1.0,
            ),
            (
                "depletion.intact",
                depletion.intact >= 0.0 && depletion.intact < depletion.exhausted,
            ),
            (
                "depletion.min_imbalance",
                depletion.min_imbalance > 0.0 && depletion.min_imbalance < 1.0,
            ),
            (
                "context.trend_minutes",
                (2..1_440).contains(&context.trend_minutes),
            ),
            (
                "context.extreme_fraction",
                context.extreme_fraction > 0.0 && context.extreme_fraction < 0.5,
            ),
            ("context.opposing_z", positive(context.opposing_z)),
            (
                "context.min_coverage",
                context.min_coverage >= 0.5 && context.min_coverage <= 1.0,
            ),
            ("barriers.horizon_secs", barriers.horizon_secs > 0),
            (
                "barriers.min_span_secs",
                (1..=barriers.horizon_secs).contains(&barriers.min_span_secs),
            ),
            ("barriers.min_samples", barriers.min_samples >= 2),
            ("barriers.stop_multiple", positive(barriers.stop_multiple)),
            (
                "barriers.target_multiple",
                positive(barriers.target_multiple),
            ),
            (
                "barriers.target_cost_multiple",
                positive(barriers.target_cost_multiple),
            ),
            (
                "barriers.stop_min_bps",
                positive(barriers.stop_min_bps) && barriers.stop_min_bps <= barriers.stop_max_bps,
            ),
            ("barriers.stop_max_bps", positive(barriers.stop_max_bps)),
            ("barriers.target_max_bps", positive(barriers.target_max_bps)),
            ("cadence.spacing_secs", cadence.spacing_secs > 0),
            (
                "cadence.baseline_period_secs",
                cadence.baseline_period_secs > 0,
            ),
            (
                "cadence.path_max_gap_secs",
                (1..barriers.horizon_secs).contains(&cadence.path_max_gap_secs),
            ),
            ("cadence.feed_stall_secs", cadence.feed_stall_secs >= 5),
            (
                "calibration.min_samples",
                calibration.min_samples >= SAMPLE_FLOOR,
            ),
            (
                "calibration.capacity",
                calibration.capacity >= calibration.min_samples,
            ),
            (
                "warmup.live_secs",
                warmup.live_secs >= barriers.min_span_secs,
            ),
            (
                "control.min_advantage_bps",
                control.min_advantage_bps.is_finite() && control.min_advantage_bps >= 0.0,
            ),
            (
                "control.uncertainty_multiple",
                control.uncertainty_multiple.is_finite() && control.uncertainty_multiple >= 0.0,
            ),
        ];
        let invalid = checks.iter().find(|(_, valid)| !valid).map(|(key, _)| *key);
        let invalid = invalid
            .or_else(|| self.invalid_exit_key())
            .or_else(|| self.invalid_intake_key())
            .or_else(|| self.invalid_execution_key())
            .or_else(|| self.pieces.invalid_key())
            .or_else(|| self.direction.invalid_key())
            .or_else(|| self.direction.invalid_cross_key());
        match invalid {
            Some(key) => Err(OperationSettingsError::OutOfRange(key.to_owned())),
            None => Ok(()),
        }
    }
}

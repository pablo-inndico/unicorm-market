//! Execution section: whether decisions are executed at all, the
//! thresholds Entry Risk is asked with, and the terms every cost plan is
//! built from. The defaults are the values the simulation carried as
//! literals, so accepting them changes no verdict.
use std::fmt;
use std::str::FromStr;

use crate::OperationCandidate;

/// What is done with a decision that names a side.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum ExecutionChoice {
    /// Nothing is simulated and nothing is sent.
    #[default]
    Off,
    /// Decisions are simulated on public data; no order exists.
    Shadow,
    /// Real orders. Readable so a file can name it, refused at start.
    Real,
}

impl fmt::Debug for ExecutionChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::Shadow => "shadow",
            Self::Real => "real",
        })
    }
}

impl FromStr for ExecutionChoice {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "off" => Ok(Self::Off),
            "shadow" => Ok(Self::Shadow),
            "real" => Ok(Self::Real),
            _ => Err(()),
        }
    }
}

section! {
    /// Execution of decisions (`entry-flow`).
    ExecutionSettings, "execution" {
        mode: ExecutionChoice = ExecutionChoice::Off,
        /// Age of the book after which Entry Risk calls it stale.
        stale_after_us: u64 = 3_000_000,
        /// Widest spread at which an entry is allowed, in basis points.
        max_spread_bps: f64 = 10.0,
        /// Smallest expected net utility that is material, in basis points.
        minimum_expected_utility_bps: f64 = 0.5,
        /// Times its uncertainty the expected utility must clear.
        uncertainty_lambda: f64 = 1.0,
        /// Assumed liquidation distance at the plan's leverage, in basis points.
        liquidation_distance_bps: f64 = 1_000.0,
        /// Stop distances the liquidation must stay away.
        liquidation_floor_multiple: f64 = 5.0,
        /// Positions open at once. One, until more are approved.
        max_concurrent_positions: u32 = 1,
        /// Capital of the session, in quote currency.
        capital_quote: f64 = 1_200.0,
        /// Share of the capital used as margin of one position.
        exposure_fraction: f64 = 0.25,
        leverage: f64 = 10.0,
        /// Largest notional of one position, in quote currency.
        max_notional_quote: f64 = 5_000.0,
        /// Share of the capital one position may lose at its stop.
        loss_fraction: f64 = 0.006_25,
        maker_fee_bps: f64 = 2.0,
        taker_fee_bps: f64 = 5.0,
        /// Instrument filters: quantity step and minimums.
        quantity_step: f64 = 0.001,
        min_quantity: f64 = 0.001,
        min_notional_quote: f64 = 100.0,
        /// Time the venue may take to confirm the protective stop.
        protection_confirmation_us: u64 = 2_000_000,
        /// Exchange time between two saves of the open position: what a
        /// crash can lose.
        heartbeat_us: u64 = 30_000_000,
        /// Wall-clock time between two writes of the status file.
        status_period_us: u64 = 5_000_000,
    }
}

impl OperationCandidate {
    /// The first execution key outside its admissible range.
    pub(crate) fn invalid_execution_key(&self) -> Option<&'static str> {
        let e = &self.execution;
        let within = |value: f64, low: f64, high: f64| value >= low && value <= high;
        let positive = |value: f64| value.is_finite() && value > 0.0;
        let checks = [
            (
                "execution.stale_after_us",
                (500_000..=60_000_000).contains(&e.stale_after_us),
            ),
            (
                "execution.max_spread_bps",
                positive(e.max_spread_bps) && e.max_spread_bps <= 100.0,
            ),
            (
                "execution.minimum_expected_utility_bps",
                within(e.minimum_expected_utility_bps, 0.0, 100.0),
            ),
            (
                "execution.uncertainty_lambda",
                within(e.uncertainty_lambda, 0.0, 10.0),
            ),
            (
                "execution.liquidation_distance_bps",
                positive(e.liquidation_distance_bps) && e.liquidation_distance_bps <= 10_000.0,
            ),
            (
                "execution.liquidation_floor_multiple",
                within(e.liquidation_floor_multiple, 1.0, 100.0),
            ),
            (
                "execution.max_concurrent_positions",
                e.max_concurrent_positions == 1,
            ),
            ("execution.capital_quote", positive(e.capital_quote)),
            (
                "execution.exposure_fraction",
                positive(e.exposure_fraction) && e.exposure_fraction <= 1.0,
            ),
            ("execution.leverage", within(e.leverage, 1.0, 125.0)),
            (
                "execution.max_notional_quote",
                positive(e.max_notional_quote),
            ),
            (
                "execution.loss_fraction",
                positive(e.loss_fraction) && e.loss_fraction <= 0.05,
            ),
            (
                "execution.maker_fee_bps",
                within(e.maker_fee_bps, 0.0, 100.0),
            ),
            (
                "execution.taker_fee_bps",
                within(e.taker_fee_bps, 0.0, 100.0),
            ),
            ("execution.quantity_step", positive(e.quantity_step)),
            ("execution.min_quantity", positive(e.min_quantity)),
            (
                "execution.min_notional_quote",
                e.min_notional_quote.is_finite() && e.min_notional_quote >= 0.0,
            ),
            (
                "execution.protection_confirmation_us",
                (100_000..=60_000_000).contains(&e.protection_confirmation_us),
            ),
            (
                "execution.heartbeat_us",
                (1_000_000..=600_000_000).contains(&e.heartbeat_us),
            ),
            (
                "execution.status_period_us",
                (1_000_000..=600_000_000).contains(&e.status_period_us),
            ),
        ];
        checks.iter().find(|(_, valid)| !valid).map(|(key, _)| *key)
    }
}

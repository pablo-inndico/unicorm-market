//! The live picture of a measurement in plain form: one row of numbers a
//! reader of the log or of the status file can use without the engine.
use v2_entry_signals::units::{BasisPoints, Fraction, Ratio};

use crate::Measurement;

/// The agreement of the slow votes, the state of the move and the raw
/// readings of one instant. Shares are agreement shares, not
/// probabilities.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveRow {
    pub long_share: Fraction,
    pub short_share: Fraction,
    pub conflict: Fraction,
    /// Graded strength of the context rungs for and against the thesis.
    pub context_for: Fraction,
    pub context_against: Fraction,
    pub thesis_net: Option<Ratio>,
    /// Shortest rung first.
    pub context_nets: [Option<Ratio>; 3],
    pub risk_net: Option<Ratio>,
    pub timing_net: Option<Ratio>,
    /// `continues`, `deteriorates`, `reverts` or `neutral`.
    pub move_state: String,
    pub move_with: Fraction,
    pub move_against: Fraction,
    /// Spot minus perpetual.
    pub basis_bps: Option<BasisPoints>,
    pub liquidation_imbalance: Option<Ratio>,
    /// Traded volume of the thesis window over today's own level.
    pub volume_ratio: Option<Ratio>,
    /// Return of the midpoint over the last risk window, in basis
    /// points (positive towards the ceiling), and its change.
    pub approach_bps: Option<BasisPoints>,
    pub approach_change_bps: Option<BasisPoints>,
}

impl LiveRow {
    /// The live row of `measurement`.
    #[must_use]
    pub fn of(measurement: &Measurement) -> Self {
        let (reading, state) = (measurement.agreement(), measurement.move_state());
        let picture = measurement.picture();
        Self {
            long_share: reading.long_share(),
            short_share: reading.short_share(),
            conflict: reading.conflict(),
            context_for: reading.context_for(),
            context_against: reading.context_against(),
            thesis_net: reading.thesis_net(),
            context_nets: reading.context_nets(),
            risk_net: reading.risk_net(),
            timing_net: reading.timing_net(),
            move_state: state.label().word().to_owned(),
            move_with: state.with(),
            move_against: state.against(),
            basis_bps: picture.basis_bps,
            liquidation_imbalance: picture.liquidation_imbalance,
            volume_ratio: picture.volume_ratio,
            approach_bps: picture.approach_bps,
            approach_change_bps: picture.approach_change_bps,
        }
    }
}

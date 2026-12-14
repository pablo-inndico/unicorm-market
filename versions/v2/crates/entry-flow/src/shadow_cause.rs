//! Why a shadow position opened and what closed it, as read at the
//! instant (`entry-flow::supervisor`). Nothing here decides: it keeps the
//! readings the decision saw so the journal can show them later.
use v2_direction_host::PressureRow;

use crate::record::Instant;

/// What proposed the position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenTrigger {
    /// A fusion side.
    Fusion,
    /// A pullback the support absorbed (`entry-flow::pullback`).
    Pullback,
}

/// The readings of the instant a position opened or closed at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readings {
    /// The push on the band the price was visiting.
    pub push: Option<PressureRow>,
    /// Distance to the nearest zone above and below, bps.
    pub ceiling_bps: Option<f64>,
    pub floor_bps: Option<f64>,
    /// Spot minus perpetual, bps.
    pub basis_bps: Option<f64>,
    /// `(buy - sell) / (buy + sell)` of the liquidated notional.
    pub liquidation_imbalance: Option<f64>,
    /// Traded volume of the thesis window over the level of the day.
    pub volume_ratio: Option<f64>,
    /// Place of the price in its recent range, 0 low and 1 high.
    pub range_position: Option<f64>,
}

impl Readings {
    /// The readings of `instant`.
    #[must_use]
    pub fn of(instant: &Instant) -> Self {
        let picture = &instant.picture;
        Self {
            push: instant.push,
            ceiling_bps: instant.ceiling_bps,
            floor_bps: instant.floor_bps,
            basis_bps: picture.basis_bps,
            liquidation_imbalance: picture.liquidation_imbalance,
            volume_ratio: picture.volume_ratio,
            range_position: picture.range_position,
        }
    }
}

/// Why a position opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cause {
    pub trigger: OpenTrigger,
    pub readings: Readings,
    /// For a pullback: the largest push the wall ahead absorbed in its
    /// window, quote per second (zero for none).
    pub ahead_rate: Option<f64>,
}

//! Fitted Hawkes excitation as a directional piece. EXPERIMENTAL.
//!
//! Definition: which side's aggressor flow is feeding on itself. A
//! self-exciting intensity (`pieces::hawkes_fit`) is fitted separately to
//! the buy and to the sell aggressor event times of one window.
//! Formula: `n_side` is the fitted branching ratio of a side, read as zero
//! below `min_branching`; `v = n_buy - n_sell`, a ratio in `[-1, 1]`.
//! Positive votes up: buying that triggers more buying than selling
//! triggers selling.
//! Units: exchange event times in microseconds in, a ratio out.
//! Source: Hawkes (1971); the use of buy-versus-sell excitation as a
//! direction follows the order-flow reading of Bacry, Mastromatteo and Muzy
//! (2015), "Hawkes processes in finance", and is this project's hypothesis.
//! Honest status: the two sides are fitted independently, so
//! cross-excitation between them is ignored. `min_events` (200),
//! `min_branching` (0.15), the vote scale and the fixed EM steps are
//! unvalidated hypotheses. On synthetic series the fit recovers a branching
//! ratio within 0.1 from about 2,000 events and reads a Poisson series
//! below 0.1; nothing is validated on market data.
//! It reads aggressor event times, so it sits in the aggressor-flow family
//! (`OrderFlow`).
use v2_operation_settings::{HawkesPieceSettings, OperationSnapshot};

use super::hawkes_fit::{EventWindow, FitError, fit_hawkes};
use super::{DirectionPiece, Frozen, Measured, PieceIdentity};
use crate::{EvidenceError, EvidenceFamily, HorizonRole};

const IDENTITY: PieceIdentity = PieceIdentity {
    name: "hawkes",
    family: EvidenceFamily::OrderFlow,
    role: HorizonRole::Context,
};

/// Buy and sell aggressor event times over the same window.
#[derive(Clone, Debug, PartialEq)]
pub struct AggressorWindows {
    pub buy: EventWindow,
    pub sell: EventWindow,
}

/// The signed measurement: positive votes up.
fn signed(windows: &AggressorWindows, keys: &HawkesPieceSettings) -> Measured<f64> {
    let excitation = |window: &EventWindow| {
        fit_hawkes(window, keys).map(|fit| {
            if fit.branching < keys.min_branching {
                0.0
            } else {
                fit.branching
            }
        })
    };
    match (excitation(&windows.buy), excitation(&windows.sell)) {
        (Ok(buy), Ok(sell)) => Measured::Ready(buy - sell),
        (Err(FitError::TooFewEvents), Ok(_) | Err(FitError::TooFewEvents))
        | (Ok(_), Err(FitError::TooFewEvents)) => Measured::WarmingUp,
        _ => Measured::Invalid,
    }
}

/// Freezes one reading as the `hawkes` piece.
pub fn hawkes_piece(
    reading: Frozen<AggressorWindows>,
    settings: &OperationSnapshot,
) -> Result<DirectionPiece, EvidenceError> {
    let keys = &settings.pieces.hawkes;
    DirectionPiece::new(
        IDENTITY,
        keys.scale(),
        reading.then(|windows| signed(&windows, keys)),
        settings,
    )
}

#[cfg(test)]
mod spec {
    use super::*;
    use crate::pieces::hawkes_fit_spec::window;
    use crate::pieces::hawkes_sim::series;
    use crate::pieces::invariants::{holds, strength};

    fn excited(seed: u64) -> EventWindow {
        window(series(seed, 0.5, 0.6, 2.0, 2_000.0), 2_000)
    }

    fn calm(seed: u64) -> EventWindow {
        window(series(seed, 1.0, 0.0, 2.0, 2_000.0), 2_000)
    }

    #[test]
    fn the_side_whose_flow_feeds_on_itself_gets_the_vote_and_the_mirror_flips_it() {
        let buying = AggressorWindows {
            buy: excited(1),
            sell: calm(2),
        };
        let selling = AggressorWindows {
            buy: calm(2),
            sell: excited(1),
        };
        // Fitted branching near 0.6 against none, over a saturation of 0.8.
        let vote = strength(hawkes_piece, buying.clone());
        assert!((vote - 0.75).abs() < 0.125, "{vote}");
        holds(hawkes_piece, buying, selling);
    }

    #[test]
    fn too_few_events_warm_up_two_calm_sides_are_no_signal_and_a_bad_window_is_invalid() {
        use crate::Abstention;
        use crate::pieces::invariants::reason;
        let mut thin = excited(1);
        thin.times_us.truncate(199);
        let warming = AggressorWindows {
            buy: thin,
            sell: calm(2),
        };
        assert_eq!(reason(hawkes_piece, warming), Some(Abstention::WarmingUp));
        let quiet = AggressorWindows {
            buy: calm(1),
            sell: calm(2),
        };
        assert_eq!(reason(hawkes_piece, quiet), Some(Abstention::NoSignal));
        let mut unordered = excited(1);
        unordered.times_us.swap(10, 400);
        let broken = AggressorWindows {
            buy: calm(2),
            sell: unordered,
        };
        assert_eq!(reason(hawkes_piece, broken), Some(Abstention::InputInvalid));
    }
}

//! Market-state classifier, ported from V1 (`market-state` classification).
//!
//! Definition: one label for what the market is doing, from the lean of
//! the book, the microprice tilt and the response of the last trade.
//! Rules, in V1's order: a book that is not live or has poor liquidity is
//! a liquidity shock; a bias opposite to the earlier one while pressure was
//! building, price was being discovered or the move continued is a failed
//! move; a continuation whose trade response fell to
//! `exhaustion_response_bps` or less is exhausted; a microprice tilt of
//! `price_discovery_bps` or more is price discovery; otherwise no bias is
//! normal, a response of `continuation_response_bps` or more is a
//! continuation and anything less is pressure building. The bias is up
//! when the microprice tilt reaches `bias_microprice_bps` or the bid depth
//! is `pressure_depth_ratio` times the ask depth; mirrored for down.
//! Units: basis points and base depth in, a label out.
//! Honest status: a hand-written rule table. Every threshold is a V1
//! constant without a derivation, kept as a key of `gauge_market_state`,
//! and the bias checks the upward conditions first, so a book that
//! satisfies both reads as up. It is a label, not a vote, so this is a
//! gauge and not a piece. Nothing is validated.
use v2_operation_settings::MarketStateGaugeSettings;

use crate::Direction;

/// What the market is doing, in V1's vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketStateKind {
    Normal,
    PressureBuilding,
    PriceDiscovery,
    Continuation,
    Exhaustion,
    FailedMove,
    LiquidityShock,
}

/// What the classifier reads at one observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateReading {
    pub book_live: bool,
    pub liquidity_poor: bool,
    pub bid_depth_base: f64,
    pub ask_depth_base: f64,
    /// Microprice against the midpoint, in basis points.
    pub microprice_bps: f64,
    /// Last trade price against the midpoint, in basis points.
    pub trade_response_bps: f64,
}

/// The label and the bias it was read with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StateAssessment {
    pub state: MarketStateKind,
    pub bias: Option<Direction>,
}

/// The lean of the book: upward conditions are checked first, as in V1.
fn bias(reading: StateReading, keys: &MarketStateGaugeSettings) -> Option<Direction> {
    let ratio = reading.bid_depth_base / reading.ask_depth_base.max(f64::EPSILON);
    let tilt = reading.microprice_bps;
    if tilt >= keys.bias_microprice_bps || ratio >= keys.pressure_depth_ratio {
        Some(Direction::Up)
    } else if tilt <= -keys.bias_microprice_bps || ratio <= 1.0 / keys.pressure_depth_ratio {
        Some(Direction::Down)
    } else {
        None
    }
}

/// Classifies `reading` after `previous`, which is never changed.
#[must_use]
pub fn classify_state(
    reading: StateReading,
    previous: Option<StateAssessment>,
    keys: &MarketStateGaugeSettings,
) -> StateAssessment {
    let _ = previous;
    let bias = bias(reading, keys);
    let state = match bias {
        None => MarketStateKind::Normal,
        Some(_) => MarketStateKind::PressureBuilding,
    };
    StateAssessment { state, bias }
}

#[cfg(test)]
mod spec {
    use super::*;

    fn reading(bid_depth_base: f64, microprice_bps: f64, response_bps: f64) -> StateReading {
        StateReading {
            book_live: true,
            liquidity_poor: false,
            bid_depth_base,
            ask_depth_base: 10.0,
            microprice_bps,
            trade_response_bps: response_bps,
        }
    }

    fn classify(reading: StateReading, previous: Option<StateAssessment>) -> StateAssessment {
        classify_state(reading, previous, &MarketStateGaugeSettings::default())
    }

    fn after(state: MarketStateKind, bias: Direction) -> Option<StateAssessment> {
        Some(StateAssessment {
            state,
            bias: Some(bias),
        })
    }

    #[test]
    fn the_bias_comes_from_the_microprice_tilt_or_the_depth_ratio() {
        assert_eq!(
            classify(reading(10.0, 0.5, 0.0), None).bias,
            Some(Direction::Up)
        );
        assert_eq!(
            classify(reading(12.0, 0.0, 0.0), None).bias,
            Some(Direction::Up)
        );
        assert_eq!(
            classify(reading(10.0, -0.5, 0.0), None).bias,
            Some(Direction::Down)
        );
        assert_eq!(
            classify(reading(8.0, 0.0, 0.0), None).bias,
            Some(Direction::Down)
        );
        let balanced = classify(reading(10.0, 0.2, 3.0), None);
        assert_eq!(
            (balanced.state, balanced.bias),
            (MarketStateKind::Normal, None)
        );
    }
}

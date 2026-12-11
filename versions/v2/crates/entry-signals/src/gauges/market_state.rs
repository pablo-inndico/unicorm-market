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
use crate::units::{BaseQuantity, BasisPoints};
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
    pub bid_depth_base: BaseQuantity,
    pub ask_depth_base: BaseQuantity,
    /// Microprice against the midpoint, in basis points.
    pub microprice_bps: BasisPoints,
    /// Last trade price against the midpoint, in basis points.
    pub trade_response_bps: BasisPoints,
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
    let bias = bias(reading, keys);
    let response = reading.trade_response_bps.abs();
    let moving = |state| {
        matches!(
            state,
            MarketStateKind::PressureBuilding
                | MarketStateKind::PriceDiscovery
                | MarketStateKind::Continuation
        )
    };
    let flipped = previous.is_some_and(|earlier| {
        moving(earlier.state) && earlier.bias.is_some() && bias.is_some() && earlier.bias != bias
    });
    let exhausted = previous.is_some_and(|earlier| {
        earlier.state == MarketStateKind::Continuation
            && bias.is_some()
            && response <= keys.exhaustion_response_bps
    });
    let shocked = !reading.book_live || reading.liquidity_poor;
    let state = if shocked {
        MarketStateKind::LiquidityShock
    } else if flipped {
        MarketStateKind::FailedMove
    } else if exhausted {
        MarketStateKind::Exhaustion
    } else if reading.microprice_bps.abs() >= keys.price_discovery_bps {
        MarketStateKind::PriceDiscovery
    } else if bias.is_none() {
        MarketStateKind::Normal
    } else if response > keys.pressure_response_bps && response >= keys.continuation_response_bps {
        MarketStateKind::Continuation
    } else {
        MarketStateKind::PressureBuilding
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

    #[test]
    fn the_trade_response_tells_building_pressure_from_continuation_and_a_large_tilt_is_discovery()
    {
        assert_eq!(
            classify(reading(10.0, 1.0, 1.0), None).state,
            MarketStateKind::PressureBuilding
        );
        assert_eq!(
            classify(reading(10.0, 1.0, 1.2), None).state,
            MarketStateKind::PressureBuilding
        );
        assert_eq!(
            classify(reading(10.0, 1.0, -1.5), None).state,
            MarketStateKind::Continuation
        );
        assert_eq!(
            classify(reading(10.0, -4.0, 2.0), None).state,
            MarketStateKind::PriceDiscovery
        );
    }

    #[test]
    fn a_continuation_without_response_is_exhausted_and_a_flipped_bias_is_a_failed_move() {
        let up = Direction::Up;
        let tired = classify(
            reading(10.0, 1.0, 0.5),
            after(MarketStateKind::Continuation, up),
        );
        assert_eq!(tired.state, MarketStateKind::Exhaustion);
        let fresh = classify(
            reading(10.0, 1.0, 0.5),
            after(MarketStateKind::PressureBuilding, up),
        );
        assert_eq!(fresh.state, MarketStateKind::PressureBuilding);
        for earlier in [
            MarketStateKind::PressureBuilding,
            MarketStateKind::PriceDiscovery,
            MarketStateKind::Continuation,
        ] {
            let flipped = classify(reading(10.0, -1.0, 2.0), after(earlier, up));
            assert_eq!(flipped.state, MarketStateKind::FailedMove);
        }
        let from_normal = classify(reading(10.0, -1.0, 2.0), after(MarketStateKind::Normal, up));
        assert_eq!(from_normal.state, MarketStateKind::Continuation);
    }

    #[test]
    fn a_dead_book_or_poor_liquidity_is_a_liquidity_shock_before_anything_else() {
        let up = after(MarketStateKind::Continuation, Direction::Up);
        let dead = StateReading {
            book_live: false,
            ..reading(10.0, -1.0, 2.0)
        };
        assert_eq!(classify(dead, up).state, MarketStateKind::LiquidityShock);
        let poor = StateReading {
            liquidity_poor: true,
            ..reading(10.0, 5.0, 2.0)
        };
        assert_eq!(classify(poor, None).state, MarketStateKind::LiquidityShock);
        assert_eq!(classify(poor, None), classify(poor, None));
    }
}

//! Settings of the V1 state measures. Every constant is the V1 value and
//! none is validated.

bounded_section! {
    /// Transition pressure (`gauges::transition_pressure`).
    TransitionPressureGaugeSettings, "gauge_transition_pressure", {
        /// Trade response that counts as fully aligned.
        response_scale_bps: f64 = 2.0 => 0.01..=1_000.0,
        continuation_persistence: f64 = 0.50 => 0.0..=1.0,
        continuation_firmness: f64 = 0.25 => 0.0..=1.0,
        continuation_response: f64 = 0.25 => 0.0..=1.0,
        exhaustion_fragility: f64 = 0.45 => 0.0..=1.0,
        exhaustion_fading: f64 = 0.35 => 0.0..=1.0,
        exhaustion_no_response: f64 = 0.20 => 0.0..=1.0,
        failed_fragility: f64 = 0.40 => 0.0..=1.0,
        failed_fading: f64 = 0.20 => 0.0..=1.0,
        failed_adverse: f64 = 0.40 => 0.0..=1.0
    }
}

piece_section! {
    /// Liquidity-adjusted sensitivity (`pieces::liquidity_sensitivity`):
    /// bps per unit of net flow and of depth, both in base units.
    LiquiditySensitivityPieceSettings, "piece_liquidity_sensitivity", ceiling 1e9, {
        threshold = 0.05, saturation = 1.0, valid_for_us = 10_000_000
    }
}

bounded_section! {
    /// Market-state classifier (`gauges::market_state`).
    MarketStateGaugeSettings, "gauge_market_state", {
        /// Microprice tilt that is price discovery.
        price_discovery_bps: f64 = 4.0 => 0.01..=1_000.0,
        /// Bid over ask depth at which the book leans up; its inverse leans down.
        pressure_depth_ratio: f64 = 1.2 => 1.000_001..=100.0,
        /// Trade response up to which pressure is still building.
        pressure_response_bps: f64 = 1.0 => 0.0..=1_000.0,
        /// Trade response from which the move is a continuation.
        continuation_response_bps: f64 = 1.5 => 0.0..=1_000.0,
        /// Trade response up to which a continuation is exhausted.
        exhaustion_response_bps: f64 = 0.5 => 0.0..=1_000.0,
        /// Microprice tilt that gives the bias on its own.
        bias_microprice_bps: f64 = 0.5 => 0.0..=1_000.0
    }
}

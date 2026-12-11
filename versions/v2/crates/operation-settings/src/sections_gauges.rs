//! Settings of the unsigned gauges ported from V1 and of the pieces that
//! are new in V2. The gauge constants default to the V1 values; none of
//! these values is calibrated or validated.

piece_section! {
    /// Cumulative volume delta (`pieces::cvd`): ratio.
    CvdPieceSettings, "piece_cvd", ceiling 1.0, {
        threshold = 0.1, saturation = 0.5, valid_for_us = 10_000_000,
        /// Completed one-minute buckets summed.
        minutes: usize = 3 => 1..=5
    }
}

piece_section! {
    /// Hurst persistence (`pieces::hurst`): `2H - 1`, signed by the move.
    HurstPieceSettings, "piece_hurst", ceiling 1.0, {
        threshold = 0.1, saturation = 0.5, valid_for_us = 60_000_000,
        /// One-minute closes the exponent is estimated on.
        bars: usize = 120 => 32..=1_440,
        /// Longest lag of the scaling fit, in bars.
        max_lag: usize = 16 => 4..=64
    }
}

bounded_section! {
    /// Liquidity resiliency (`gauges::liquidity_resiliency`).
    LiquidityResiliencyGaugeSettings, "gauge_liquidity_resiliency", {
        /// Share of depth lost between two observations that is a shock.
        depth_drop: f64 = 0.35 => 0.0..=1.0,
        /// Spread rise between two observations that is a shock.
        spread_rise_bps: f64 = 2.0 => 0.0..=1_000.0
    }
}

bounded_section! {
    /// Book fragility (`gauges::book_fragility`).
    BookFragilityGaugeSettings, "gauge_book_fragility", {
        /// Spread that counts as full spread stress.
        spread_scale_bps: f64 = 6.0 => 0.01..=1_000.0
    }
}

bounded_section! {
    /// Derivatives stress (`gauges::derivatives_stress`).
    DerivativesStressGaugeSettings, "gauge_derivatives_stress", {
        /// Funding rate, as a fraction per interval, that counts in full.
        funding_scale: f64 = 0.0005 => 1e-9..=1.0,
        basis_scale_bps: f64 = 25.0 => 0.01..=10_000.0,
        /// Relative open-interest change that counts in full.
        oi_scale: f64 = 0.05 => 1e-6..=1.0,
        funding_weight: f64 = 0.5 => 0.0..=1.0,
        basis_weight: f64 = 0.25 => 0.0..=1.0,
        oi_weight: f64 = 0.25 => 0.0..=1.0
    }
}

bounded_section! {
    /// Hawkes-style intensity proxy (`gauges::hawkes_proxy`).
    HawkesProxyGaugeSettings, "gauge_hawkes_proxy", {
        /// Decay rate of the excitation, per second.
        decay_per_second: f64 = 1.35 => 1e-6..=1_000.0,
        /// Share of the earlier baseline kept at each event.
        base_retention: f64 = 0.97 => 0.0..=1.0,
        /// Jump of the intensity per unit of impulse.
        jump: f64 = 0.35 => 0.0..=100.0,
        intensity_cap: f64 = 10.0 => 0.01..=1e6
    }
}

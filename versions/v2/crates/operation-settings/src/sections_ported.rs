//! Settings of the pieces ported from V1. Every constant a V1 formula had
//! fixed in code is a bounded key here, defaulting to the V1 value. None of
//! these values is calibrated or validated.

piece_section! {
    /// Absorption (`pieces::absorption`): strength in `[0, 1]`.
    AbsorptionPieceSettings, "piece_absorption", ceiling 1.0, {
        threshold = 0.1, saturation = 1.0, valid_for_us = 2_000_000,
        /// Smallest aggressor imbalance that can be absorbed.
        min_flow_imbalance: f64 = 0.20 => 0.0..=1.0,
        /// Largest move with the aggressor that still counts as stalled.
        max_favorable_bps: f64 = 2.0 => 0.01..=1_000.0,
        /// Depth ratio at which the absorbing side stops counting as resilient.
        resilience_floor: f64 = 0.70 => 0.0..=0.99,
        imbalance_weight: f64 = 0.50 => 0.0..=1.0,
        stall_weight: f64 = 0.25 => 0.0..=1.0,
        resilience_weight: f64 = 0.25 => 0.0..=1.0
    }
}

piece_section! {
    /// Signed-flow persistence (`pieces::flow_persistence`): ratio.
    FlowPersistencePieceSettings, "piece_flow_persistence", ceiling 1.0, {
        threshold = 0.15, saturation = 1.0, valid_for_us = 10_000_000,
        /// Most recent samples averaged.
        window: usize = 8 => 2..=512,
        /// Samples required before a reading is stated.
        min_samples: usize = 3 => 1..=512,
        /// Share of the aggressor imbalance in a sample; the rest is depth.
        flow_weight: f64 = 0.75 => 0.0..=1.0
    }
}

piece_section! {
    /// Flow efficiency (`pieces::flow_efficiency`): bps per base unit traded.
    FlowEfficiencyPieceSettings, "piece_flow_efficiency", ceiling 1_000_000.0, {
        threshold = 1.0, saturation = 10.0, valid_for_us = 10_000_000
    }
}

piece_section! {
    /// Liquidity persistence (`pieces::liquidity_persistence`): fraction.
    LiquidityPersistencePieceSettings, "piece_liquidity_persistence", ceiling 1.0, {
        threshold = 0.05, saturation = 1.0, valid_for_us = 2_000_000
    }
}

piece_section! {
    /// Depth-delta pressure (`pieces::depth_delta_pressure`): ratio.
    DepthDeltaPressurePieceSettings, "piece_depth_delta_pressure", ceiling 1.0, {
        threshold = 0.2, saturation = 0.8, valid_for_us = 2_000_000
    }
}

piece_section! {
    /// Shock (`pieces::shock`): severity in `[0, 1]`.
    ShockPieceSettings, "piece_shock", ceiling 1.0, {
        threshold = 0.35, saturation = 1.0, valid_for_us = 5_000_000,
        spread_weight: f64 = 0.3 => 0.0..=1.0,
        price_weight: f64 = 0.2 => 0.0..=1.0,
        flip_weight: f64 = 0.3 => 0.0..=1.0,
        withdrawal_weight: f64 = 0.2 => 0.0..=1.0,
        /// Spread excess that counts as a full spread shock.
        spread_scale_bps: f64 = 6.0 => 0.01..=1_000.0,
        /// Price change that counts as a full price shock.
        price_scale_bps: f64 = 8.0 => 0.01..=1_000.0,
        /// Multiplier of the withdrawn share of depth.
        withdrawal_gain: f64 = 2.5 => 0.01..=100.0,
        /// Smallest earlier depth, in base units, the withdrawal is divided by.
        depth_floor_base: f64 = 1.0 => 1e-9..=1e9,
        /// Direction signal below which the shock has no side.
        direction_dead_band: f64 = 0.05 => 0.0..=1.0
    }
}

piece_section! {
    /// Open-interest delta regime (`pieces::oi_delta_regime`): strength.
    OiDeltaRegimePieceSettings, "piece_oi_delta_regime", ceiling 1.0, {
        threshold = 0.05, saturation = 1.0, valid_for_us = 600_000_000,
        /// Smallest relative open-interest change that states a regime.
        min_oi_change: f64 = 0.0025 => 0.0..=1.0,
        /// Smallest price change that states a regime.
        min_price_bps: f64 = 0.5 => 0.0..=1_000.0,
        /// Relative open-interest change that counts in full.
        oi_scale: f64 = 0.02 => 1e-6..=1.0,
        /// Price change that counts in full.
        price_scale_bps: f64 = 12.0 => 0.01..=1_000.0,
        oi_weight: f64 = 0.65 => 0.0..=1.0,
        price_weight: f64 = 0.35 => 0.0..=1.0
    }
}

piece_section! {
    /// Forced flow (`pieces::forced_flow`): base units liquidated.
    ForcedFlowPieceSettings, "piece_forced_flow", ceiling 1e9, {
        threshold = 0.01, saturation = 1.0, valid_for_us = 5_000_000
    }
}

piece_section! {
    /// Kalman trend (`pieces::kalman_trend`): innovation in basis points.
    KalmanTrendPieceSettings, "piece_kalman_trend", ceiling 10_000.0, {
        threshold = 1.0, saturation = 10.0, valid_for_us = 5_000_000,
        /// Process variance, in squared price units.
        process_variance: f64 = 0.25 => 1e-9..=1e9,
        /// Measurement variance, in squared price units.
        measurement_variance: f64 = 1.0 => 1e-9..=1e9,
        variance_floor: f64 = 0.1 => 1e-9..=1e9,
        variance_ceiling: f64 = 10.0 => 1e-9..=1e9,
        /// Smoothing factor of the filtered pressure.
        pressure_alpha: f64 = 0.3 => 0.0..=1.0,
        /// Largest innovation stated, in basis points.
        innovation_cap_bps: f64 = 50.0 => 0.01..=10_000.0,
        /// Observations required before a reading is stated.
        min_observations: usize = 30 => 1..=100_000
    }
}

piece_section! {
    /// V1 composite direction (`pieces::composite_v1`): weighted mean in `[-1, 1]`.
    CompositeV1PieceSettings, "piece_composite_v1", ceiling 1.0, {
        threshold = 0.2, saturation = 1.0, valid_for_us = 5_000_000,
        /// Signed strength below which a source counts as neutral.
        dead_band: f64 = 0.05 => 0.0..=1.0
    }
}

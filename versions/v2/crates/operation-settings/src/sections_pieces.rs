//! Settings of the pieces that wrap what V2 already measures.
//! Each threshold and saturation is in the unit of its piece's measurement;
//! the defaults are hypothesis parameters, not a calibrated policy.
use crate::sections_gauges::*;
use crate::sections_ported::*;
use crate::sections_states::*;

piece_section! {
    /// Order-flow imbalance (`entry-signals::pieces::ofi`): z-score units.
    OfiPieceSettings, "piece_ofi", ceiling 100.0, {
        threshold = 2.5, saturation = 5.0, valid_for_us = 5_000_000
    }
}

piece_section! {
    /// Best-queue depletion difference (`pieces::queue_depletion`): fraction.
    QueueDepletionPieceSettings, "piece_queue_depletion", ceiling 1.0, {
        threshold = 0.55, saturation = 1.0, valid_for_us = 2_000_000
    }
}

piece_section! {
    /// Best-queue imbalance (`pieces::best_imbalance`): ratio.
    BestImbalancePieceSettings, "piece_best_imbalance", ceiling 1.0, {
        threshold = 0.6, saturation = 1.0, valid_for_us = 2_000_000
    }
}

piece_section! {
    /// Sweep range (`pieces::sweep`): basis points.
    SweepPieceSettings, "piece_sweep", ceiling 10_000.0, {
        threshold = 1.0, saturation = 5.0, valid_for_us = 2_000_000
    }
}

piece_section! {
    /// One-hour trend (`pieces::trend`): z-score units.
    TrendPieceSettings, "piece_trend", ceiling 100.0, {
        threshold = 1.0, saturation = 3.0, valid_for_us = 120_000_000
    }
}

piece_section! {
    /// Deviation from the session VWAP (`pieces::vwap_deviation`): bps.
    VwapDeviationPieceSettings, "piece_vwap_deviation", ceiling 10_000.0, {
        threshold = 10.0, saturation = 100.0, valid_for_us = 120_000_000
    }
}

piece_section! {
    /// Aggressor notional imbalance (`pieces::trade_imbalance`): ratio.
    TradeImbalancePieceSettings, "piece_trade_imbalance", ceiling 1.0, {
        threshold = 0.2, saturation = 0.8, valid_for_us = 10_000_000
    }
}

piece_section! {
    /// Aggressor trade-count imbalance (`pieces::trade_count_imbalance`): ratio.
    TradeCountImbalancePieceSettings, "piece_trade_count_imbalance", ceiling 1.0, {
        threshold = 0.2, saturation = 0.8, valid_for_us = 10_000_000
    }
}

piece_section! {
    /// Multi-level order-flow imbalance share (`pieces::multi_level_ofi`): ratio.
    MultiLevelOfiPieceSettings, "piece_multi_level_ofi", ceiling 1.0, {
        threshold = 0.2, saturation = 0.8, valid_for_us = 2_000_000
    }
}

piece_section! {
    /// Resting depth imbalance (`pieces::depth_imbalance`): ratio.
    DepthImbalancePieceSettings, "piece_depth_imbalance", ceiling 1.0, {
        threshold = 0.1, saturation = 0.5, valid_for_us = 10_000_000
    }
}

piece_section! {
    /// Perpetual minus spot price (`pieces::spot_perp_basis`): basis points.
    SpotPerpBasisPieceSettings, "piece_spot_perp_basis", ceiling 10_000.0, {
        threshold = 2.0, saturation = 10.0, valid_for_us = 5_000_000
    }
}

piece_section! {
    /// Liquidation notional imbalance (`pieces::liquidation_imbalance`): ratio.
    LiquidationImbalancePieceSettings, "piece_liquidation_imbalance", ceiling 1.0, {
        threshold = 0.5, saturation = 1.0, valid_for_us = 30_000_000
    }
}

piece_section! {
    /// Top-trader position ratio change (`pieces::top_position_change`): fraction.
    TopPositionChangePieceSettings, "piece_top_position_change", ceiling 10.0, {
        threshold = 0.01, saturation = 0.05, valid_for_us = 600_000_000
    }
}

piece_section! {
    /// Top-trader account ratio change (`pieces::top_account_change`): fraction.
    TopAccountChangePieceSettings, "piece_top_account_change", ceiling 10.0, {
        threshold = 0.01, saturation = 0.05, valid_for_us = 600_000_000
    }
}

settings_group! {
    /// Settings of every directional piece and gauge.
    PieceSettings {
    ofi: OfiPieceSettings,
    queue_depletion: QueueDepletionPieceSettings,
    best_imbalance: BestImbalancePieceSettings,
    sweep: SweepPieceSettings,
    trend: TrendPieceSettings,
    vwap_deviation: VwapDeviationPieceSettings,
    trade_imbalance: TradeImbalancePieceSettings,
    trade_count_imbalance: TradeCountImbalancePieceSettings,
    multi_level_ofi: MultiLevelOfiPieceSettings,
    depth_imbalance: DepthImbalancePieceSettings,
    spot_perp_basis: SpotPerpBasisPieceSettings,
    liquidation_imbalance: LiquidationImbalancePieceSettings,
    top_position_change: TopPositionChangePieceSettings,
    top_account_change: TopAccountChangePieceSettings,
    absorption: AbsorptionPieceSettings,
    flow_persistence: FlowPersistencePieceSettings,
    flow_efficiency: FlowEfficiencyPieceSettings,
    liquidity_persistence: LiquidityPersistencePieceSettings,
    depth_delta_pressure: DepthDeltaPressurePieceSettings,
    shock: ShockPieceSettings,
    oi_delta_regime: OiDeltaRegimePieceSettings,
    forced_flow: ForcedFlowPieceSettings,
    kalman_trend: KalmanTrendPieceSettings,
    composite_v1: CompositeV1PieceSettings,
    cvd: CvdPieceSettings,
    hurst: HurstPieceSettings,
    gauge_liquidity_resiliency: LiquidityResiliencyGaugeSettings,
    gauge_book_fragility: BookFragilityGaugeSettings,
    gauge_derivatives_stress: DerivativesStressGaugeSettings,
    gauge_hawkes_proxy: HawkesProxyGaugeSettings,
    gauge_transition_pressure: TransitionPressureGaugeSettings,
    liquidity_sensitivity: LiquiditySensitivityPieceSettings,
    gauge_market_state: MarketStateGaugeSettings,
    hawkes: HawkesPieceSettings,
}
}

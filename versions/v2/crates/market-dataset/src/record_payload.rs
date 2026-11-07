use serde_json::{Value, json};
use v2_runtime_core::{
    ContextSnapshot, EvidenceAuthority, EvidenceFamily, EvidenceFamilySnapshot, EvidenceLifecycle,
    EvidenceQuality, EvidenceReplayPolicy, EvidenceSnapshot, MarketEvent,
};

pub(crate) fn market_payload(event: &MarketEvent) -> Value {
    match event {
        MarketEvent::DepthSnapshot(value) => json!({
            "kind":"depth_snapshot","generation":value.source_generation,"u":value.last_update_id,
            "grid":grid_payload(value.grid),"bids":levels_payload(&value.bids),"asks":levels_payload(&value.asks)
        }),
        MarketEvent::Depth(value) => json!({
            "kind":"depth_delta","generation":value.source_generation,"U":value.first_update_id,"u":value.final_update_id,
            "pu":value.previous_final_update_id,"grid":grid_payload(value.grid),"bids":levels_payload(&value.bids),"asks":levels_payload(&value.asks)
        }),
        MarketEvent::Trade(value) => {
            json!({"kind":"trade","price":value.price,"quantity":value.quantity})
        }
        MarketEvent::MarkPrice(value) => json!({"kind":"mark_price","price":value.mark_price}),
        MarketEvent::AggressorTrade(value) => {
            json!({"kind":"aggressor_trade","side":side(value.side),"price":value.price,"quantity":value.quantity})
        }
        MarketEvent::ReferencePrice(value) => {
            json!({"kind":"reference_price","mark":value.mark_price,"index":value.index_price,
                "estimated_settle":value.estimated_settle_price,"funding":value.funding_rate,
                "next_funding_time_us":value.next_funding_time_us})
        }
        MarketEvent::OpenInterest(value) => {
            json!({"kind":"open_interest","base":value.open_interest_base,"requested_cadence_us":value.requested_cadence_us,"observed_cadence_us":value.observed_cadence_us,"rate_limited":value.rate_limited})
        }
        MarketEvent::Liquidation(value) => {
            json!({"kind":"liquidation","side":side(value.side),"price":value.price,"original_quantity":value.original_quantity,"filled_quantity":value.filled_quantity,"partial_coverage":value.partial_coverage})
        }
        MarketEvent::SpotTrade(value) => {
            json!({"kind":"spot_trade","side":side(value.side),"price":value.price,"quantity":value.quantity})
        }
        MarketEvent::SpotBook(value) => {
            json!({"kind":"spot_book","best_bid":value.best_bid,"bid_quantity":value.bid_quantity,"best_ask":value.best_ask,"ask_quantity":value.ask_quantity})
        }
    }
}

fn grid_payload(grid: v2_runtime_core::InstrumentGrid) -> Value {
    json!({"version":grid.schema_version,"scale":grid.decimal_scale,"tick_units":grid.tick_size_units,"lot_units":grid.lot_size_units})
}

fn levels_payload(levels: &[v2_runtime_core::ExactBookLevel]) -> Value {
    Value::Array(
        levels
            .iter()
            .map(|level| json!([level.price.0, level.quantity.0]))
            .collect(),
    )
}

fn side(value: v2_runtime_core::AggressorSide) -> &'static str {
    match value {
        v2_runtime_core::AggressorSide::Buy => "buy",
        v2_runtime_core::AggressorSide::Sell => "sell",
    }
}

pub(crate) fn evidence_payload(
    snapshot: &EvidenceSnapshot,
    policy: &EvidenceReplayPolicy,
    context: &ContextSnapshot,
    trigger: &str,
) -> Value {
    json!({
        "kind":"evidence_snapshot",
        "schema_version":snapshot.schema_version,
        "measurement_schema_version":snapshot.measurement_schema_version,
        "evidence_set_version":snapshot.evidence_set_version,
        "revision":snapshot.revision,
        "generated_at_us":snapshot.generated_at_us,
        "source_revision":snapshot.source_revision,
        "source_fingerprint":snapshot.source_fingerprint,
        "trigger":trigger,
        "replay_policy": replay_policy_payload(policy),
        "context": crate::context_payload::context_output_payload(context),
        "families":[
        family_payload(&snapshot.executed_flow), family_payload(&snapshot.liquidity),
        family_payload(&snapshot.derivatives), family_payload(&snapshot.forced_flow),
        family_payload(&snapshot.spot_perpetual), family_payload(&snapshot.volatility_activity)
    ]})
}

fn replay_policy_payload(value: &EvidenceReplayPolicy) -> Value {
    json!({
        "market_pair":value.market_pair,
        "evidence_set_version":value.evidence_set_version,
        "source_revision":value.source_revision,
        "source_fingerprint":value.source_fingerprint,
        "window_us":value.window_us,
        "futures_freshness_us":value.futures_freshness_us,
        "spot_freshness_us":value.spot_freshness_us,
        "interest_freshness_us":value.interest_freshness_us,
        "liquidation_freshness_us":value.liquidation_freshness_us,
        "max_cross_source_skew_us":value.max_cross_source_skew_us,
    })
}

fn family_payload(value: &EvidenceFamilySnapshot) -> Value {
    json!({
        "family":family_name(value.family),
        "lifecycle":lifecycle_name(value.lifecycle),
        "authority":authority_name(value.authority),
        "source":value.source,
        "event_time_us":value.event_time_us,
        "receive_time_us":value.receive_time_us,
        "freshness_us":value.freshness_us,
        "coverage_bps":value.coverage_bps,
        "limitation":value.limitation,
        "definition_version":value.definition_version,
        "quality":quality_payload(value.quality),
        "metrics":value.metrics.iter().map(|metric| json!({"name":metric.name,"value":metric.value,"unit":metric.unit.code()})).collect::<Vec<_>>()
    })
}

fn quality_payload(value: EvidenceQuality) -> Value {
    json!({
        "schema_version":value.schema_version,
        "freshness_us":value.freshness_us,
        "observation_span_us":value.observation_span_us,
        "temporal_coverage_bps":value.temporal_coverage_bps,
        "sample_coverage_bps":value.sample_coverage_bps,
        "rank_coverage_bps":value.rank_coverage_bps,
        "sequence_continuous":value.sequence_continuous,
        "cross_source_skew_us":value.cross_source_skew_us,
        "warmup_complete":value.warmup_complete,
        "source_limited":value.source_limited,
        "loss_count":value.loss_count,
    })
}

fn lifecycle_name(value: EvidenceLifecycle) -> &'static str {
    match value {
        EvidenceLifecycle::Proposed => "proposed",
        EvidenceLifecycle::Collected => "collected",
        EvidenceLifecycle::QualityVerified => "quality_verified",
        EvidenceLifecycle::ValidatedForResearch => "validated_for_research",
        EvidenceLifecycle::RejectedRedundant => "rejected_redundant",
    }
}

fn family_name(value: EvidenceFamily) -> &'static str {
    match value {
        EvidenceFamily::ExecutedFlow => "executed_flow",
        EvidenceFamily::LiquidityDynamics => "liquidity_dynamics",
        EvidenceFamily::DerivativesPressure => "derivatives_pressure",
        EvidenceFamily::ForcedFlow => "forced_flow",
        EvidenceFamily::SpotPerpetual => "spot_perpetual",
        EvidenceFamily::VolatilityActivity => "volatility_activity",
    }
}

fn authority_name(value: EvidenceAuthority) -> &'static str {
    match value {
        EvidenceAuthority::Authoritative => "authoritative",
        EvidenceAuthority::Warming => "warming",
        EvidenceAuthority::Partial => "partial",
        EvidenceAuthority::Stale => "stale",
        EvidenceAuthority::Disagreement => "disagreement",
        EvidenceAuthority::Unavailable => "unavailable",
    }
}

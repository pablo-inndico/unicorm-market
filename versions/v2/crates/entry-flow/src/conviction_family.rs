//! The family of each reading of the evidence vector, and which readings
//! are slow. The conviction averages within a family first, so a family
//! counts once however many readings it has: twenty context readings do
//! not outweigh the three of the level map.
//!
//! Families: `levels` (floor, ceiling, their pulled shares, the push, the
//! absorption, the channel edge), `book` (imbalances, order flow
//! imbalance, depletion, sweeps, persistence of resting liquidity),
//! `flow` (trades, Hawkes intensity, forced flow, liquidations, the
//! thesis role and its pieces), `context` (the context roles and their
//! pieces), `cross` (spot against perpetual), `location` (range and
//! stretch), `roles` (risk and timing). A name not listed is its own
//! family.
//!
//! Slow readings are the context roles and their pieces: their level
//! barely moves within a day, so its robust z-score saturates; their
//! change over `conviction.change_us` is standardised instead.

/// The family of the reading `name`.
#[must_use]
pub fn family(name: &str) -> &str {
    if is_slow(name) {
        return "context";
    }
    let base = name.split('@').next().unwrap_or(name);
    if name.ends_with("@thesis") || name == "thesis" {
        return "flow";
    }
    match base {
        "floor" | "ceiling" | "floor_pulled" | "ceiling_pulled" | "push" | "absorption"
        | "channel_edge" => "levels",
        "best_imbalance"
        | "depth_imbalance"
        | "depth_delta_pressure"
        | "multi_level_ofi"
        | "ofi"
        | "queue_depletion"
        | "liquidity_persistence"
        | "sweep" => "book",
        "trade_imbalance"
        | "flow_persistence"
        | "hawkes"
        | "forced_flow"
        | "shock"
        | "liquidation_imbalance"
        | "liquidations"
        | "cvd"
        | "trend"
        | "liquidation_pressure"
        | "oi_delta_regime"
        | "spot_lead" => "flow",
        "basis" | "spot_perp_basis" => "cross",
        "range" | "stretch" => "location",
        "risk" | "timing" => "roles",
        _ => name,
    }
}

/// Whether `name` is read by its change rather than its level.
#[must_use]
pub fn is_slow(name: &str) -> bool {
    name.starts_with("context_") || name.contains("@context")
}

#[cfg(test)]
mod spec {
    use super::{family, is_slow};

    #[test]
    fn each_reading_has_its_family() {
        assert_eq!(family("floor_pulled"), "levels");
        assert_eq!(family("ofi"), "book");
        assert_eq!(family("cvd@thesis"), "flow");
        assert_eq!(family("cvd@context_long"), "context");
        assert_eq!(family("context_2"), "context");
        assert_eq!(family("basis"), "cross");
        assert_eq!(family("risk"), "roles");
        assert_eq!(family("new_piece"), "new_piece");
        assert!(is_slow("oi_delta_regime@context_long") && !is_slow("thesis"));
    }
}

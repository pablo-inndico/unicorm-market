//! Requested owned allocations of the complete immutable Settings value.
use super::*;
use std::mem::size_of;

fn copy_only<T: Copy>(_: &T) {}
macro_rules! scalars { ($($value:ident),* $(,)?) => { $(copy_only($value);)* }; }
macro_rules! scalar_record {
    ($value:expr, $ty:ident { $($field:ident),* $(,)? }) => {
        let $ty { $($field),* } = $value;
        scalars!($($field),*);
    };
}
fn vector_bytes<T: Copy>(value: &Vec<T>) -> Option<usize> {
    value.capacity().checked_mul(size_of::<T>())
}
fn string_bytes(value: &String) -> usize {
    value.capacity()
}

impl SettingsSnapshot {
    /// Requested bytes for this complete value and its owned String/Vec storage.
    ///
    /// Includes private pair, author/reason, version and vector capacities.
    /// Excludes the Arc control block, allocator bookkeeping/rounding, native
    /// buffers and RSS. Consumers must charge those separately. No allocation,
    /// serialization, policy recalculation or Settings mutation occurs.
    /// Returns None on byte-count overflow. Exhaustive decomposition and Copy
    /// checks make newly owned fields require an explicit accounting update.
    #[must_use]
    pub fn requested_allocation_bytes(&self) -> Option<usize> {
        let Self {
            legacy_migration_pending,
            revision,
            fingerprint,
            schema_version,
            author,
            reason,
            timestamp_us,
            candidate,
        } = self;
        scalars!(
            legacy_migration_pending,
            revision,
            fingerprint,
            schema_version,
            timestamp_us
        );
        let SettingsCandidate {
            pair,
            venue,
            market_type,
            execution_mode,
            starting_capital_quote,
            margin_mode,
            leverage,
            max_notional_quote,
            max_concurrent_positions,
            operation_horizon_us,
            per_trade_loss_fraction,
            max_exposure_fraction,
            entry_fee_bps,
            exit_fee_bps,
            max_spread_bps,
            minimum_expected_utility_bps,
            kill_switch,
            subscriptions,
            book_depth,
            stale_after_us,
            missing_data_policy,
            disagreement_policy,
            book_gap_policy,
            reconnect_limit,
            recovery_backoff_us,
            futures_evidence_subscriptions,
            spot_evidence_subscriptions,
            open_interest_poll_us,
            futures_freshness_us,
            spot_freshness_us,
            open_interest_freshness_us,
            liquidation_freshness_us,
            max_cross_source_skew_us,
            evidence_set_version,
            dataset_policy,
            observation_policy,
            book_analysis,
            adaptive_model,
        } = candidate;
        scalars!(adaptive_model);
        scalars!(
            venue,
            market_type,
            execution_mode,
            starting_capital_quote,
            margin_mode,
            leverage,
            max_notional_quote,
            max_concurrent_positions,
            operation_horizon_us,
            per_trade_loss_fraction,
            max_exposure_fraction,
            entry_fee_bps,
            exit_fee_bps,
            max_spread_bps,
            minimum_expected_utility_bps,
            kill_switch,
            book_depth,
            stale_after_us,
            missing_data_policy,
            disagreement_policy,
            book_gap_policy,
            reconnect_limit,
            recovery_backoff_us,
            open_interest_poll_us,
            futures_freshness_us,
            spot_freshness_us,
            open_interest_freshness_us,
            liquidation_freshness_us,
            max_cross_source_skew_us
        );
        scalar_record!(
            dataset_policy,
            DatasetPolicy {
                enabled,
                queue_capacity,
                segment_rows,
                retention_segments
            }
        );
        scalar_record!(
            observation_policy,
            ObservationPolicy {
                executed_trade_bridge,
                rpi_depth_source,
                reference_price_bridge,
                forced_liquidation_bridge,
                current_open_interest_bridge,
                historical_open_interest_sampler,
                global_account_ratio_sampler,
                top_trader_account_ratio_sampler,
                top_trader_position_ratio_sampler,
                companion_recording_enabled,
                operator_appendix_enabled,
                high_rate_queue_capacity,
                depth_queue_capacity,
                reference_queue_capacity,
                liquidation_queue_capacity,
                sampled_queue_capacity,
                loss_lineage_capacity,
                max_operator_appendix_bytes,
                funding_policy_sampler_enabled,
                provider_basis_sampler_enabled,
                funding_policy_poll_us,
                funding_policy_stale_after_us,
                provider_basis_poll_us,
                provider_basis_stale_after_us,
                global_account_ratio_poll_us,
                global_account_ratio_stale_after_us,
                top_trader_account_ratio_poll_us,
                top_trader_account_ratio_stale_after_us,
                top_trader_position_ratio_poll_us,
                top_trader_position_ratio_stale_after_us
            }
        );
        let BookAnalysisPolicy {
            enabled,
            band_edges_bps,
            sample_cadence_us,
            concentration_min_share,
            persistence_min_coverage_bps,
            depletion_trigger_fraction,
            recovery_fraction,
        } = book_analysis;
        scalars!(
            enabled,
            sample_cadence_us,
            concentration_min_share,
            persistence_min_coverage_bps,
            depletion_trigger_fraction,
            recovery_fraction
        );
        let CurrencyPair(pair) = pair;
        let mut bytes = size_of::<Self>();
        for count in [
            string_bytes(pair),
            string_bytes(author),
            string_bytes(reason),
            string_bytes(evidence_set_version),
            vector_bytes(band_edges_bps)?,
            vector_bytes(subscriptions)?,
            vector_bytes(futures_evidence_subscriptions)?,
            vector_bytes(spot_evidence_subscriptions)?,
        ] {
            bytes = bytes.checked_add(count)?;
        }
        Some(bytes)
    }
}
#[cfg(test)]
#[path = "footprint_spec.rs"]
mod spec;

use crate::evidence_wire::decode_evidence;
use crate::operator_wire_market::{canonical_duration, market_visual};
use crate::operator_wire_values::*;
use crate::{
    INSTRUMENT_GRID_SCHEMA_VERSION, INTERNAL_MEASUREMENT_SCHEMA_VERSION, OperatorSnapshot,
    SessionState,
};

const LEGACY_FIELD_COUNT: usize = 137;
const DISTRIBUTION_FIELD_COUNT: usize = 218;
const PRE_INTEGRITY_FIELD_COUNT: usize = 219;
const INTEGRITY_V1_FIELD_COUNT: usize = 244;
pub(crate) const OPERATOR_V2_FIELD_COUNT: usize = 245;
const OPERATOR_V2_APPENDIX_FIELD_COUNT: usize = OPERATOR_V2_FIELD_COUNT + 1;
pub(crate) const FIELD_COUNT: usize = 257;
const APPENDIX_FIELD_COUNT: usize = FIELD_COUNT + 1;
pub const MAX_OBSERVATION_APPENDIX_BYTES: usize = 65_536;

/// Decodes one complete operator read model without inventing absent values.
pub fn decode_operator_snapshot(value: &str) -> Result<OperatorSnapshot, String> {
    if let Some(error) = value.strip_prefix("ERROR|") {
        return Err(error.to_owned());
    }
    let mut fields = value.split('|').collect::<Vec<_>>();
    if !matches!(
        fields.len(),
        LEGACY_FIELD_COUNT
            | DISTRIBUTION_FIELD_COUNT
            | PRE_INTEGRITY_FIELD_COUNT
            | INTEGRITY_V1_FIELD_COUNT
            | OPERATOR_V2_FIELD_COUNT
            | OPERATOR_V2_APPENDIX_FIELD_COUNT
            | FIELD_COUNT
            | APPENDIX_FIELD_COUNT
    ) || fields[0] != "SNAP"
    {
        return Err("invalid runtime snapshot".to_owned());
    }
    let observation_appendix = if matches!(
        fields.len(),
        OPERATOR_V2_APPENDIX_FIELD_COUNT | APPENDIX_FIELD_COUNT
    ) {
        let index = fields.len() - 1;
        validate_observation_appendix(fields[index])?;
        let appendix = fields[index].to_owned();
        fields.pop();
        Some(appendix)
    } else {
        None
    };
    let measurement_schema_version = if matches!(
        fields.len(),
        PRE_INTEGRITY_FIELD_COUNT
            | INTEGRITY_V1_FIELD_COUNT
            | OPERATOR_V2_FIELD_COUNT
            | FIELD_COUNT
    ) {
        integer(&fields, 218)?
            .try_into()
            .map_err(|_| "unsupported measurement schema version".to_owned())?
    } else {
        0
    };
    if matches!(
        fields.len(),
        PRE_INTEGRITY_FIELD_COUNT
            | INTEGRITY_V1_FIELD_COUNT
            | OPERATOR_V2_FIELD_COUNT
            | FIELD_COUNT
    ) && measurement_schema_version != INTERNAL_MEASUREMENT_SCHEMA_VERSION
    {
        return Err("unsupported measurement schema version".to_owned());
    }
    let operator_schema_version = if matches!(fields.len(), OPERATOR_V2_FIELD_COUNT | FIELD_COUNT) {
        integer(&fields, 219)? as u32
    } else {
        1
    };
    if fields.len() == OPERATOR_V2_FIELD_COUNT && operator_schema_version != 2
        || fields.len() == FIELD_COUNT && operator_schema_version != 3
    {
        return Err("unsupported operator schema version".to_owned());
    }
    let instrument_grid_version = integrity_integer(&fields, 229)?
        .try_into()
        .map_err(|_| "invalid instrument grid version".to_owned())?;
    if has_integrity(&fields) && instrument_grid_version != INSTRUMENT_GRID_SCHEMA_VERSION {
        return Err("unsupported instrument grid version".to_owned());
    }
    let bid_view_coverage_bps = integrity_integer(&fields, 226)?
        .try_into()
        .map_err(|_| "invalid bid view coverage".to_owned())?;
    let ask_view_coverage_bps = integrity_integer(&fields, 227)?
        .try_into()
        .map_err(|_| "invalid ask view coverage".to_owned())?;
    if bid_view_coverage_bps > 10_000 || ask_view_coverage_bps > 10_000 {
        return Err("invalid view coverage".to_owned());
    }
    Ok(OperatorSnapshot {
        operator_schema_version,
        measurement_schema_version,
        session: if fields[1] == "OPEN" {
            SessionState::Open
        } else {
            SessionState::Closed
        },
        settings_state: fields[2].to_owned(),
        settings_sync_state: fields[89].to_owned(),
        pair: fields[3].to_owned(),
        leverage: number(&fields, 4)?,
        applied_leverage: number(&fields, 90)?,
        capital_quote: number(&fields, 5)?,
        operation_horizon_us: canonical_duration(&fields, 6)?,
        fast_context_window_us: canonical_duration(&fields, 7)?,
        slow_context_window_us: canonical_duration(&fields, 8)?,
        context_policy_version: fields[9].to_owned(),
        context_readiness: fields[10].to_owned(),
        fast_coverage_bps: integer(&fields, 11)?,
        slow_coverage_bps: integer(&fields, 12)?,
        signal_life_us: canonical_duration(&fields, 13)?,
        candidate_observations: integer(&fields, 14)?,
        net_value_observations: integer(&fields, 15)?,
        barrier_status: fields[16].to_owned(),
        payoff_status: fields[17].to_owned(),
        explicit_cost_bps: number(&fields, 18)?,
        uncertainty_bps: number(&fields, 19)?,
        conservative_cost_bps: number(&fields, 20)?,
        entry_fee_bps: number(&fields, 21)?,
        exit_fee_bps: number(&fields, 22)?,
        revision: optional_integer(fields[23]),
        fingerprint: optional_integer(fields[24]),
        applied_revision: optional_integer(fields[91]),
        applied_fingerprint: optional_integer(fields[92]),
        ticks: integer(&fields, 25)?,
        supervision_age_us: integer(&fields, 26)?,
        status: fields[27].to_owned(),
        canonical_revision: integer(&fields, 28)?,
        ingress_lag_us: integer(&fields, 29)?,
        canonical_lag_us: integer(&fields, 30)?,
        publication_queue: queue(&fields, 31)?,
        persistence_queue: queue(&fields, 37)?,
        diagnostics_queue: queue(&fields, 43)?,
        ingress_latency: latency(&fields, 49)?,
        canonical_latency: latency(&fields, 53)?,
        source_receive_latency: distribution(&fields, 137)?,
        canonical_processing_latency: distribution(&fields, 146)?,
        end_to_end_latency: distribution(&fields, 155)?,
        deadline_misses: integer(&fields, 57)?,
        market_state: fields[58].to_owned(),
        market_source: fields[59].to_owned(),
        market_last_event_age_us: integer(&fields, 60)?,
        market_last_sequence: integer(&fields, 61)?,
        market_events: integer(&fields, 62)?,
        market_gaps: integer(&fields, 63)?,
        market_reason: fields[64].to_owned(),
        market_source_generation: integrity_integer(&fields, 220)?,
        market_first_update_id: integrity_integer(&fields, 221)?,
        market_previous_final_update_id: integrity_optional_integer(&fields, 222),
        canonical_depth_limit: integrity_integer(&fields, 223)? as usize,
        retained_bid_levels: integrity_integer(&fields, 224)? as usize,
        retained_ask_levels: integrity_integer(&fields, 225)? as usize,
        bid_view_coverage_bps,
        ask_view_coverage_bps,
        market_checksum: integrity_integer(&fields, 228)?,
        instrument_grid_version,
        deep_refresh_required: if matches!(fields.len(), OPERATOR_V2_FIELD_COUNT | FIELD_COUNT) {
            integrity_boolean(&fields, 244)?
        } else {
            false
        },
        market_loss_boundaries: integrity_integer(&fields, 230)?,
        market_recovery_age_us: integrity_integer(&fields, 231)?,
        market_recovery_cause: integrity_text(&fields, 232, "legacy snapshot"),
        context_cadence_us: integrity_integer(&fields, 233)?,
        context_expected_samples: integrity_integer(&fields, 234)?,
        context_observed_samples: integrity_integer(&fields, 235)?,
        context_missing_samples: integrity_integer(&fields, 236)?,
        context_late_samples: integrity_integer(&fields, 237)?,
        context_last_tick_us: integrity_integer(&fields, 238)?,
        book_depth: fields[65].to_owned(),
        applied_pair: fields[66].to_owned(),
        applied_book_depth: fields[67].to_owned(),
        subscriptions: fields[68].to_owned(),
        applied_subscriptions: fields[93].to_owned(),
        funding_policy_sampler_enabled: extension_boolean(&fields, 245, false)?,
        applied_funding_policy_sampler_enabled: extension_boolean(&fields, 246, false)?,
        provider_basis_sampler_enabled: extension_boolean(&fields, 247, false)?,
        applied_provider_basis_sampler_enabled: extension_boolean(&fields, 248, false)?,
        funding_policy_poll_us: extension_integer(&fields, 249, 300_000_000)?,
        applied_funding_policy_poll_us: extension_integer(&fields, 250, 300_000_000)?,
        funding_policy_stale_after_us: extension_integer(&fields, 251, 900_000_000)?,
        applied_funding_policy_stale_after_us: extension_integer(&fields, 252, 900_000_000)?,
        provider_basis_poll_us: extension_integer(&fields, 253, 60_000_000)?,
        applied_provider_basis_poll_us: extension_integer(&fields, 254, 60_000_000)?,
        provider_basis_stale_after_us: extension_integer(&fields, 255, 600_000_000)?,
        applied_provider_basis_stale_after_us: extension_integer(&fields, 256, 600_000_000)?,
        market_visual: market_visual(&fields)?,
        evidence: decode_evidence(fields[94])?,
        evidence_queue: queue(&fields, 95)?,
        evidence_processing: latency(&fields, 101)?,
        evidence_processing_latency: distribution(&fields, 200)?,
        spot_state: fields[105].to_owned(),
        spot_source: fields[106].to_owned(),
        spot_last_event_age_us: integer(&fields, 107)?,
        spot_events: integer(&fields, 108)?,
        spot_receive_latency: distribution(&fields, 182)?,
        open_interest_state: fields[109].to_owned(),
        open_interest_samples: integer(&fields, 110)?,
        open_interest_drops: integer(&fields, 111)?,
        open_interest_rate_limits: integer(&fields, 112)?,
        open_interest_backoff_us: integer(&fields, 113)?,
        open_interest_reason: fields[114].to_owned(),
        open_interest_queue: queue(&fields, 115)?,
        open_interest_request_latency: distribution(&fields, 191)?,
        recorder_queue: queue(&fields, 121)?,
        recorder_segments: integer(&fields, 127)?,
        recorder_records: integer(&fields, 128)?,
        recorder_incomplete_segments: integer(&fields, 129)?,
        recorder_lag_us: integer(&fields, 130)?,
        recorder_latency: distribution(&fields, 209)?,
        recorder_reason: fields[131].to_owned(),
        recorder_capture_run_id: integrity_text(&fields, 239, ""),
        recorder_active_segment_id: integrity_integer(&fields, 240)?,
        recorder_manifest_complete: integrity_boolean(&fields, 241)?,
        visible_bid_rows: integrity_integer(&fields, 242)? as usize,
        visible_ask_rows: integrity_integer(&fields, 243)? as usize,
        futures_market_state: fields[132].to_owned(),
        futures_market_source: fields[133].to_owned(),
        futures_market_last_event_age_us: integer(&fields, 134)?,
        futures_market_events: integer(&fields, 135)?,
        futures_market_reason: fields[136].to_owned(),
        futures_public_receive_latency: distribution(&fields, 164)?,
        futures_market_receive_latency: distribution(&fields, 173)?,
        observation_appendix,
    })
}

fn has_integrity(fields: &[&str]) -> bool {
    matches!(
        fields.len(),
        INTEGRITY_V1_FIELD_COUNT | OPERATOR_V2_FIELD_COUNT | FIELD_COUNT
    )
}

fn extension_integer(fields: &[&str], index: usize, fallback: u64) -> Result<u64, String> {
    if fields.len() == FIELD_COUNT {
        integer(fields, index)
    } else {
        Ok(fallback)
    }
}

fn extension_boolean(fields: &[&str], index: usize, fallback: bool) -> Result<bool, String> {
    if fields.len() != FIELD_COUNT {
        return Ok(fallback);
    }
    match fields[index] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("invalid Settings extension boolean".to_owned()),
    }
}

fn integrity_integer(fields: &[&str], index: usize) -> Result<u64, String> {
    if has_integrity(fields) {
        integer(fields, index)
    } else {
        Ok(0)
    }
}

fn integrity_optional_integer(fields: &[&str], index: usize) -> Option<u64> {
    has_integrity(fields)
        .then(|| optional_integer(fields[index]))
        .flatten()
}

fn integrity_text(fields: &[&str], index: usize, fallback: &str) -> String {
    if has_integrity(fields) {
        fields[index].to_owned()
    } else {
        fallback.to_owned()
    }
}

fn integrity_boolean(fields: &[&str], index: usize) -> Result<bool, String> {
    if !has_integrity(fields) {
        return Ok(false);
    }
    match fields[index] {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err("invalid integrity boolean".to_owned()),
    }
}

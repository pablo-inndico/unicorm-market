use serde_json::Value;
use v2_runtime_core::{
    EvidenceReplayPolicy, MarketEvent, MarketEvidenceStage, MarketStateSnapshot,
};

use crate::{
    DatasetRecord,
    record_payload::evidence_payload,
    semantic_compare::{first_difference, semantically_equal},
    semantic_context::decode_context_snapshot,
    semantic_replay::{SemanticReplayError, required_str, required_u64, semantic_error},
};

pub(crate) fn recompute_evidence(
    stage: &mut Option<MarketEvidenceStage>,
    pending: Option<(MarketEvent, MarketStateSnapshot)>,
    pending_loss: Option<(u64, u64)>,
    record: &DatasetRecord,
    payload: &Value,
    row: usize,
) -> Result<(), SemanticReplayError> {
    let policy = decode_policy(
        payload
            .get("replay_policy")
            .ok_or_else(|| semantic_error(row, "evidence replay policy is missing"))?,
        row,
    )?;
    if policy.source_revision != record.source_revision
        || policy.source_fingerprint != record.source_fingerprint
        || policy.evidence_set_version != record.feature_version
    {
        return Err(semantic_error(
            row,
            "evidence replay policy disagrees with row",
        ));
    }
    let context = decode_context_snapshot(
        payload
            .get("context")
            .ok_or_else(|| semantic_error(row, "evidence context is missing"))?,
        row,
    )?;
    if stage.is_none() {
        *stage = Some(MarketEvidenceStage::from_replay_policy(policy.clone()));
    }
    let owner = stage
        .as_mut()
        .ok_or_else(|| semantic_error(row, "evidence replay owner unavailable"))?;
    owner.apply_replay_policy(policy.clone());
    if let Some((observed_at_us, count)) = pending_loss {
        owner.observe_loss(observed_at_us, count);
    }
    let trigger = payload
        .get("trigger")
        .and_then(Value::as_str)
        .ok_or_else(|| semantic_error(row, "evidence trigger is missing"))?;
    match (trigger, pending) {
        ("market", Some((event, market))) => owner.apply(&event, &market, &context),
        ("market", None) if record.sequence == 0 => {}
        ("context", None) => owner.refresh_context(record.receive_time_us, &context),
        ("context", Some(_)) => {
            return Err(semantic_error(
                row,
                "context evidence cannot consume a pending market input",
            ));
        }
        ("market", None) => {
            return Err(semantic_error(
                row,
                "market evidence output has no causal market input",
            ));
        }
        _ => return Err(semantic_error(row, "unsupported evidence trigger")),
    }
    let actual = evidence_payload(owner.snapshot(), owner.replay_policy(), &context, trigger);
    if !semantically_equal(payload, &actual) {
        return Err(semantic_error(
            row,
            format!(
                "recomputed evidence disagrees with persisted output at {}",
                first_difference(payload, &actual, "$")
            ),
        ));
    }
    Ok(())
}

fn decode_policy(value: &Value, row: usize) -> Result<EvidenceReplayPolicy, SemanticReplayError> {
    let policy = EvidenceReplayPolicy {
        market_pair: required_str(value, "market_pair", row)?.to_owned(),
        evidence_set_version: required_str(value, "evidence_set_version", row)?.to_owned(),
        source_revision: required_u64(value, "source_revision", row)?,
        source_fingerprint: required_u64(value, "source_fingerprint", row)?,
        window_us: required_u64(value, "window_us", row)?,
        futures_freshness_us: required_u64(value, "futures_freshness_us", row)?,
        spot_freshness_us: required_u64(value, "spot_freshness_us", row)?,
        interest_freshness_us: required_u64(value, "interest_freshness_us", row)?,
        liquidation_freshness_us: required_u64(value, "liquidation_freshness_us", row)?,
        max_cross_source_skew_us: required_u64(value, "max_cross_source_skew_us", row)?,
    };
    if policy.market_pair.is_empty()
        || policy.evidence_set_version.is_empty()
        || policy.window_us == 0
        || policy.futures_freshness_us == 0
        || policy.spot_freshness_us == 0
        || policy.interest_freshness_us == 0
        || policy.liquidation_freshness_us == 0
    {
        return Err(semantic_error(row, "invalid evidence replay policy"));
    }
    Ok(policy)
}

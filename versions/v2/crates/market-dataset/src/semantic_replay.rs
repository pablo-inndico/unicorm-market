use serde_json::Value;
use v2_runtime_core::{
    BookApplyOutcome, BookDepth, BookValidity, LocalOrderBook, MarketEvent, MarketEvidenceStage,
    MarketStateSnapshot,
};

use crate::{
    DatasetRecord,
    semantic_context::{ReplayContextOwner, recompute_context},
    semantic_evidence::validate_evidence,
    semantic_evidence_replay::recompute_evidence,
    semantic_market::decode_market_event,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct SemanticReplaySummary {
    pub(crate) book_checksum: Option<u64>,
    pub(crate) accepted_sequence: Option<u64>,
    pub(crate) source_generation: Option<u64>,
    pub(crate) context_last_sample_index: Option<u64>,
    pub(crate) context_expected_samples: Option<u64>,
    pub(crate) context_observed_samples: Option<u64>,
    pub(crate) evidence_authority_fingerprint: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SemanticReplayError {
    pub(crate) row: usize,
    pub(crate) reason: String,
}

#[derive(Default)]
pub(crate) struct SemanticReplayer {
    book: Option<LocalOrderBook>,
    context: Option<ReplayContextOwner>,
    evidence: Option<MarketEvidenceStage>,
    pending_event: Option<(MarketEvent, MarketStateSnapshot)>,
    pending_evidence_loss: Option<(u64, u64)>,
    context_last_sample_index: Option<u64>,
    context_expected_samples: Option<u64>,
    context_observed_samples: Option<u64>,
    evidence_authority_fingerprint: Option<u64>,
}

impl SemanticReplayer {
    pub(crate) fn apply(
        &mut self,
        record: &DatasetRecord,
        row: usize,
    ) -> Result<(), SemanticReplayError> {
        let payload: Value = serde_json::from_str(&record.payload_json)
            .map_err(|error| semantic_error(row, format!("invalid typed JSON: {error}")))?;
        let kind = required_str(&payload, "kind", row)?;
        match kind {
            "depth_snapshot" | "depth_delta" | "trade" | "mark_price" | "aggressor_trade"
            | "reference_price" | "open_interest" | "liquidation" | "spot_trade" | "spot_book" => {
                self.apply_market(record, &payload, row)?
            }
            "context_snapshot" => {
                let context = recompute_context(record, &payload, &mut self.context, row)?;
                self.context_last_sample_index = context.last_sample_index;
                self.context_expected_samples = Some(context.expected_samples);
                self.context_observed_samples = Some(context.observed_samples);
            }
            "evidence_snapshot" => {
                validate_evidence(record, &payload, row)?;
                let pending = self.pending_event.take();
                let pending_loss = self.pending_evidence_loss.take();
                recompute_evidence(
                    &mut self.evidence,
                    pending,
                    pending_loss,
                    record,
                    &payload,
                    row,
                )?;
                self.evidence_authority_fingerprint = Some(fingerprint(&record.payload_json));
            }
            "loss_lineage" => {
                if record.loss_count == 0 || record.loss_stage.is_none() {
                    return Err(semantic_error(row, "loss marker has no attributed loss"));
                }
                let entry = self
                    .pending_evidence_loss
                    .get_or_insert((record.receive_time_us, 0));
                entry.0 = entry.0.max(record.receive_time_us);
                entry.1 = entry.1.saturating_add(record.loss_count);
            }
            _ => {
                return Err(semantic_error(
                    row,
                    format!("unsupported payload kind {kind}"),
                ));
            }
        }
        Ok(())
    }

    fn apply_market(
        &mut self,
        record: &DatasetRecord,
        payload: &Value,
        row: usize,
    ) -> Result<(), SemanticReplayError> {
        if self.pending_event.is_some() {
            return Err(semantic_error(
                row,
                "market input was not followed by its evidence output",
            ));
        }
        let event = decode_market_event(record, payload, row)?;
        match &event {
            MarketEvent::DepthSnapshot(snapshot) => {
                if self
                    .book
                    .as_ref()
                    .is_some_and(|book| book.snapshot().symbol != record.instrument)
                {
                    self.book = None;
                }
                let owner = self.book.get_or_insert_with(|| {
                    LocalOrderBook::new(record.instrument.clone(), BookDepth::L1000)
                });
                if owner.apply_snapshot_event(snapshot) != BookApplyOutcome::Applied {
                    return Err(semantic_error(row, "depth snapshot was not accepted"));
                }
            }
            MarketEvent::Depth(delta) => {
                let Some(owner) = self.book.as_mut() else {
                    return Err(semantic_error(row, "depth delta precedes snapshot"));
                };
                if owner.apply_delta(delta) != BookApplyOutcome::Applied {
                    return Err(semantic_error(row, "depth delta was not accepted"));
                }
            }
            _ => {}
        }
        let market = self
            .book
            .as_ref()
            .map_or_else(MarketStateSnapshot::default, LocalOrderBook::snapshot);
        self.pending_event = Some((event, market));
        Ok(())
    }

    pub(crate) fn finish(
        self,
        final_row: usize,
    ) -> Result<SemanticReplaySummary, SemanticReplayError> {
        if self.pending_event.is_some() {
            return Err(semantic_error(
                final_row,
                "capture ended before evidence output for market input",
            ));
        }
        let (book_checksum, accepted_sequence, source_generation) = match self.book {
            Some(book) => {
                let snapshot = book.snapshot();
                if snapshot.validity != BookValidity::Valid {
                    return Err(semantic_error(final_row, "replayed book is not valid"));
                }
                (
                    Some(snapshot.checksum),
                    Some(snapshot.last_update_id),
                    Some(snapshot.source_generation),
                )
            }
            None => (None, None, None),
        };
        Ok(SemanticReplaySummary {
            book_checksum,
            accepted_sequence,
            source_generation,
            context_last_sample_index: self.context_last_sample_index,
            context_expected_samples: self.context_expected_samples,
            context_observed_samples: self.context_observed_samples,
            evidence_authority_fingerprint: self.evidence_authority_fingerprint,
        })
    }
}

fn fingerprint(value: &str) -> u64 {
    value
        .as_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

pub(crate) fn required_str<'a>(
    value: &'a Value,
    name: &str,
    row: usize,
) -> Result<&'a str, SemanticReplayError> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| semantic_error(row, format!("missing {name}")))
}

pub(crate) fn required_u64(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<u64, SemanticReplayError> {
    value
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| semantic_error(row, format!("missing {name}")))
}

pub(crate) fn required_i64(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<i64, SemanticReplayError> {
    value
        .get(name)
        .and_then(Value::as_i64)
        .ok_or_else(|| semantic_error(row, format!("missing {name}")))
}

pub(crate) fn required_bool(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<bool, SemanticReplayError> {
    value
        .get(name)
        .and_then(Value::as_bool)
        .ok_or_else(|| semantic_error(row, format!("missing {name}")))
}

pub(crate) fn required_f64(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<f64, SemanticReplayError> {
    value
        .get(name)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
        .ok_or_else(|| semantic_error(row, format!("missing or invalid {name}")))
}

pub(crate) fn optional_f64(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<Option<f64>, SemanticReplayError> {
    match value.get(name) {
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(Some)
            .ok_or_else(|| semantic_error(row, format!("invalid {name}"))),
        None => Err(semantic_error(row, format!("missing {name}"))),
    }
}

pub(crate) fn optional_u64(
    value: &Value,
    name: &str,
    row: usize,
) -> Result<Option<u64>, SemanticReplayError> {
    match value.get(name) {
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| semantic_error(row, format!("invalid {name}"))),
        None => Err(semantic_error(row, format!("missing {name}"))),
    }
}

pub(crate) fn semantic_error(row: usize, reason: impl Into<String>) -> SemanticReplayError {
    SemanticReplayError {
        row,
        reason: reason.into(),
    }
}

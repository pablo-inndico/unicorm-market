use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::HistoricalOpenInterestBatch;
#[cfg(test)]
use super::HistoricalOpenInterestRow;

pub(crate) struct BatchLossEnvelope {
    batch: Option<HistoricalOpenInterestBatch>,
    dropped_rows: Arc<AtomicU64>,
}

impl BatchLossEnvelope {
    pub(crate) fn new(batch: HistoricalOpenInterestBatch, dropped_rows: Arc<AtomicU64>) -> Self {
        Self {
            batch: Some(batch),
            dropped_rows,
        }
    }

    pub(crate) fn into_batch(mut self) -> HistoricalOpenInterestBatch {
        self.batch.take().expect("batch envelope is consumed once")
    }
}

impl Drop for BatchLossEnvelope {
    fn drop(&mut self) {
        if let Some(batch) = self.batch.as_ref() {
            let dropped = batch.rows.len() as u64;
            let _ =
                self.dropped_rows
                    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                        Some(current.saturating_add(dropped))
                    });
        }
    }
}

#[cfg(test)]
pub(crate) fn batch_loss_envelope_for_test(
    rows: usize,
    dropped_rows: Arc<AtomicU64>,
) -> BatchLossEnvelope {
    let row = HistoricalOpenInterestRow {
        symbol: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        open_interest_compatibility_base: 1.0,
        provider_reported_value: 1.0,
        period_end_us: 1,
        request_started_us: 1,
        received_at_us: 1,
        source_revision: 1,
        source_fingerprint: 1,
        sampler_generation: 1,
        request_sequence: 1,
    };
    BatchLossEnvelope::new(
        HistoricalOpenInterestBatch {
            rows: vec![row; rows].into_boxed_slice(),
            request_started_us: 1,
            received_at_us: 1,
            source_revision: 1,
            source_fingerprint: 1,
            sampler_generation: 1,
            request_sequence: 1,
            charged_bytes: rows,
        },
        dropped_rows,
    )
}

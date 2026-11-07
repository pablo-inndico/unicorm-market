use std::sync::atomic::{AtomicU64, Ordering};

use v2_market_dataset::AsyncDatasetRecorder;
use v2_runtime_core::{MarketEvidenceStage, SharedSettingsSnapshot};

use crate::evidence_recorder::record_lineage_overflow;

/// Applies authority loss exactly once, but advances the persistence watermark
/// only after the recorder accepts the exact marker. `false` leaves ownership
/// with the caller, which must retry before processing later evidence.
#[allow(clippy::too_many_arguments)]
pub(crate) fn consume_lineage_overflows(
    stage: &mut MarketEvidenceStage,
    recorder: Option<&AsyncDatasetRecorder>,
    settings: &SharedSettingsSnapshot,
    observed_at_us: u64,
    loss_overflows: &AtomicU64,
    applied: &mut u64,
    recorded: &mut u64,
) -> bool {
    let current = loss_overflows.load(Ordering::Relaxed);
    let authority_count = current.saturating_sub(*applied);
    if authority_count > 0 {
        stage.observe_loss(observed_at_us, authority_count);
        *applied = current;
    }

    let persistence_count = current.saturating_sub(*recorded);
    if persistence_count == 0 {
        return true;
    }
    if !settings.candidate().dataset_policy.enabled {
        *recorded = current;
        return true;
    }
    let Some(recorder) = recorder else {
        return false;
    };
    if !record_lineage_overflow(recorder, settings, observed_at_us, persistence_count) {
        return false;
    }
    *recorded = current;
    true
}

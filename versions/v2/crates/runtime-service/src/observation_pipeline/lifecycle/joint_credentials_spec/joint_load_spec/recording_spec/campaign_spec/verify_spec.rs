//! Validate live receipts and exact persisted loss attribution.
use super::{Fixture, ownership, pump::Counts};
use crate::observation_pipeline::rpi_depth_status::RpiDepthStateCacheRead;
use std::sync::Arc;
use v2_market_observation::{ObservationFamily as F, ObservationSnapshot};

pub(super) fn drain(f: &mut Fixture, c: &Counts) -> Arc<ObservationSnapshot> {
    let expected = c.expected();
    let failure_report = super::drain_diagnostic::FailureReport::new(|| {
        super::drain_diagnostic::report(f, c);
    });
    ownership::until(
        "all counted typed receipts and physical history commit",
        || {
            let Some(s) = f.pipeline.snapshot() else {
                return false;
            };
            [
                F::ExecutedTrade,
                F::ReferencePrice,
                F::ForcedLiquidation,
                F::CurrentOpenInterest,
                F::FundingPolicy,
                F::ProviderBasis,
            ]
            .iter()
            .all(|family| {
                s.families.iter().any(|v| {
                    v.family == *family && v.observed == expected[usize::from(family.code() - 1)]
                })
            }) && s
                .global_account
                .is_some_and(|v| v.reported_receipts == c.samples + 1)
                && s.top_account
                    .as_ref()
                    .is_some_and(|v| v.raw.reported_receipts == c.samples + 1)
                && s.top_position
                    .as_ref()
                    .is_some_and(|v| v.raw.reported_receipts == c.samples + 1)
                && s.open_interest.is_some_and(|v| {
                    v.history.received_rows == c.samples && v.history.persisted_rows == c.samples
                })
                && matches!(f.pipeline.rpi_supervisor.try_snapshot(),RpiDepthStateCacheRead::Ready(Some(v))
            if v.book.as_ref().is_some_and(|b|b.apply_ordinal==c.rpi+1))
        },
    );
    drop(failure_report);
    assert_eq!(f.history.stats(), [c.samples, c.samples, c.samples, 0]);
    let s = f.pipeline.snapshot().unwrap();
    for row in s.families.iter() {
        println!(
            "JOINT_FAMILY {:?} observed={} lost={} telemetry={:?}",
            row.family, row.observed, row.lost, row.telemetry
        );
        assert!(row.telemetry.queue_high_water <= row.telemetry.queue_capacity);
        assert_eq!(row.lost, 0, "healthy live owner loss {:?}", row.family);
    }
    for family in [
        F::GlobalAccountRatio,
        F::TopTraderAccountRatio,
        F::TopTraderPositionRatio,
        F::FundingPolicy,
        F::ProviderBasis,
        F::HistoricalOpenInterest,
    ] {
        let i = usize::from(family.code() - 1);
        let served = c.burst_end[i].market_records - c.burst_start[i].market_records;
        println!(
            "JOINT_RECORDER_BURST family={family:?} data_records={served} duration_us={}",
            c.burst_duration_us
        );
        assert!(
            served >= (c.burst_duration_us * 13).div_ceil(1_000_000),
            "sampled durable service below13/s: {family:?}"
        );
    }
    let state = f.kernel.state.lock().unwrap();
    assert_eq!(state.runtime.canonical_revision(), c.canonical());
    assert_eq!(
        state.runtime.supervision().market_events_accepted,
        c.canonical()
    );
    assert!(state.runtime.supervision().ticks >= 60_000);
    let book = state.runtime.market_snapshot();
    assert_eq!(
        (book.retained_bid_levels, book.retained_ask_levels),
        (1000, 1000)
    );
    assert!(Arc::ptr_eq(
        state.runtime.applied_settings_snapshot().unwrap(),
        &f.kernel.settings
    ));
    drop(state);
    ownership::until("prior evidence work drained before fresh marker", || {
        marker_backlogs_drained(&f.kernel.evidence.status())
    });
    let marker = crate::now_us();
    let event = super::inputs::delta(marker, 103 + c.depth);
    assert!(
        crate::workers_market::accept_polled_event(
            &f.kernel.state,
            &f.kernel.projection,
            &f.kernel.evidence,
            Some(event),
            None,
            &f.pipeline
        )
        .is_none()
    );
    ownership::until("fresh evidence marker consumed after load", || {
        let e = f.kernel.evidence.status();
        e.queue.depth == 0 && e.snapshot.generated_at_us >= marker
    });
    let base = f.kernel.evidence.status();
    println!(
        "JOINT_BASE_LIVE records={} queue={:?} error={:?} evidence_queue={:?} evidence_generated_us={} marker_us={marker}",
        base.recorder.records,
        base.recorder.queue,
        base.recorder.last_error,
        base.queue,
        base.snapshot.generated_at_us
    );
    assert!(base.recorder.records > 8 && base.recorder.last_error.is_none());
    assert_eq!(
        f.kernel
            .state
            .lock()
            .unwrap()
            .runtime
            .supervision()
            .market_events_accepted,
        c.canonical() + 1
    );
    let (emitted, peak, refused) = f.rpi.counters();
    assert_eq!((emitted, refused), (c.rpi + 2, 0));
    assert!(peak <= 8 * 1024 * 1024);
    s
}

/// Decode and validate exact loss attribution independently of semantic authority.
pub(super) fn segment(
    path: &std::path::Path,
    run: &std::path::Path,
) -> (
    v2_market_dataset::SegmentManifest,
    Vec<v2_market_dataset::DatasetRecord>,
    u64,
) {
    use v2_market_dataset::{
        CompatibleDatasetSegment, LossRange, SegmentManifest, read_compatible_segment,
    };
    let mut queue_drops = 0;
    let m: SegmentManifest = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    if let Some(reason) = m.incomplete_reason.as_deref() {
        if let Some(n) = reason.strip_suffix(" recorder queue drops before segment close") {
            queue_drops += n.parse::<u64>().unwrap();
        } else {
            assert_eq!(
                reason,
                format!(
                    "{} known losses across {} sequence gaps",
                    m.loss_ranges.iter().map(|v| v.count).sum::<u64>(),
                    m.sequence_gaps
                )
            );
        }
    }
    assert_eq!(
        m.complete,
        m.incomplete_reason.is_none() && m.loss_ranges.is_empty()
    );
    let CompatibleDatasetSegment::Current(rows) = read_compatible_segment(
        &run.join(&m.parquet_file),
        m.schema_version,
        &m.feature_versions,
    )
    .unwrap() else {
        panic!("legacy rows in new capture")
    };
    assert_eq!(rows.len(), m.row_count);
    let attribution: Vec<_> = rows
        .iter()
        .filter(|r| r.loss_count > 0)
        .map(|r| LossRange {
            source: r.source.clone(),
            instrument: r.instrument.clone(),
            event_family: r.event_family.clone(),
            source_generation: r.source_generation,
            after_sequence: r.sequence_first,
            before_sequence: r.sequence,
            stage: r.loss_stage.clone().unwrap(),
            count: r.loss_count,
        })
        .collect();
    assert_eq!(
        m.loss_ranges
            .iter()
            .filter(|v| v.stage != "source-sequence")
            .collect::<Vec<_>>(),
        attribution.iter().collect::<Vec<_>>()
    );
    (m, rows, queue_drops)
}

// FRESH_MARKER_PREPARATION_BEGIN
fn marker_backlogs_drained(status: &crate::evidence_pipeline::EvidencePipelineStatus) -> bool {
    status.queue.depth == 0
        && status.recorder.queue.depth == 0
        && status.recorder.last_error.is_none()
}

#[cfg(test)]
mod marker_readiness_spec {
    use super::marker_backlogs_drained;
    use crate::evidence_pipeline::EvidencePipelineStatus;

    fn status() -> EvidencePipelineStatus {
        let mut value = EvidencePipelineStatus::unavailable();
        value.queue.capacity = 32;
        value.recorder.queue.capacity = 32;
        value
    }

    #[test]
    fn pending_base_capture_blocks_a_fresh_marker_even_when_evidence_is_idle() {
        for depth in [1, 32] {
            let mut value = status();
            value.recorder.queue.depth = depth;
            assert!(
                !marker_backlogs_drained(&value),
                "pending base capture must drain before the marker"
            );
        }
    }

    #[test]
    fn a_native_error_cannot_authorize_the_fresh_marker() {
        let mut value = status();
        value.recorder.last_error = Some("owned recorder failure".to_owned());
        assert!(
            !marker_backlogs_drained(&value),
            "native recorder failure must prevent the marker offer"
        );
    }

    #[test]
    fn pending_evidence_still_blocks_the_marker() {
        let mut value = status();
        value.queue.depth = 1;
        assert!(!marker_backlogs_drained(&value));
    }

    #[test]
    fn drained_queues_with_past_losses_can_offer_a_new_witness() {
        let mut value = status();
        value.queue.drops = 7;
        value.recorder.queue.drops = 11;
        assert!(marker_backlogs_drained(&value));
        // This readiness predicate does not grant complete-capture replay authority.
    }
}
// FRESH_MARKER_PREPARATION_END

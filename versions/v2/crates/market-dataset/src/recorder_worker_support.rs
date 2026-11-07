use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use v2_runtime_core::DatasetPolicy;

use crate::{
    DatasetRecord, recorder_completion::complete_capture_run, recorder_status::WorkerStatus,
    recorder_storage::flush_rows, recorder_worker::SegmentBuffer,
};

pub(crate) fn rotation_result(
    segment: &SegmentBuffer,
    loss_overflows: &AtomicU64,
    status: &Mutex<WorkerStatus>,
) -> Result<(), String> {
    if !segment.rows.is_empty()
        || segment.recorded_loss_overflows != loss_overflows.load(Ordering::Relaxed)
    {
        return Err("dataset rotation has unpersisted records".to_owned());
    }
    status
        .lock()
        .map_err(|_| "recorder status lock".to_owned())
        .and_then(|state| state.last_error.clone().map_or(Ok(()), Err))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn accept_record(
    record: DatasetRecord,
    handed_off_at: Instant,
    segment: &mut SegmentBuffer,
    run_root: &std::path::Path,
    capture_run_id: &str,
    status: &Mutex<WorkerStatus>,
    drops: &AtomicU64,
    loss_overflows: &AtomicU64,
    policy: &DatasetPolicy,
) {
    flush_if_full(segment, run_root, capture_run_id, status, drops, policy);
    if segment.rows.len() >= segment.capacity {
        loss_overflows.fetch_add(1, Ordering::Relaxed);
        drops.fetch_add(1, Ordering::Relaxed);
        return;
    }
    segment.push(record, handed_off_at);
    if segment.rows.len() >= policy.segment_rows {
        flush_rows(
            run_root,
            capture_run_id,
            segment,
            status,
            policy.retention_segments,
            drops,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn accept_loss(
    record: DatasetRecord,
    handed_off_at: Instant,
    segment: &mut SegmentBuffer,
    run_root: &std::path::Path,
    capture_run_id: &str,
    status: &Mutex<WorkerStatus>,
    drops: &AtomicU64,
    loss_overflows: &AtomicU64,
    policy: &DatasetPolicy,
) {
    flush_if_full(segment, run_root, capture_run_id, status, drops, policy);
    if segment.rows.len() >= segment.capacity {
        loss_overflows.fetch_add(1, Ordering::Relaxed);
        return;
    }
    segment.push(
        DatasetRecord::loss_marker_from_record(&record, "recorder-handoff", 1),
        handed_off_at,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn flush_all(
    segment: &mut SegmentBuffer,
    run_root: &std::path::Path,
    capture_run_id: &str,
    status: &Mutex<WorkerStatus>,
    drops: &AtomicU64,
    loss_overflows: &AtomicU64,
    policy: &DatasetPolicy,
) {
    flush_rows(
        run_root,
        capture_run_id,
        segment,
        status,
        policy.retention_segments,
        drops,
    );
    append_loss_overflow(segment, loss_overflows);
    flush_rows(
        run_root,
        capture_run_id,
        segment,
        status,
        policy.retention_segments,
        drops,
    );
}

pub(crate) fn append_loss_overflow(segment: &mut SegmentBuffer, loss_overflows: &AtomicU64) {
    let current = loss_overflows.load(Ordering::Relaxed);
    let count = current.saturating_sub(segment.recorded_loss_overflows);
    if count == 0 || segment.rows.len() >= segment.capacity {
        return;
    }
    let observed_at_us = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_micros() as u64);
    segment.push(
        DatasetRecord::loss_marker(
            "recorder-loss-lineage-overflow",
            count,
            &segment.instrument,
            observed_at_us,
            segment.settings_revision,
            segment.settings_fingerprint,
        ),
        Instant::now(),
    );
    segment.recorded_loss_overflows = current;
}

pub(crate) fn finish_capture_run(
    segment: &SegmentBuffer,
    loss_overflows: &AtomicU64,
    run_root: &std::path::Path,
    capture_run_id: &str,
    status: &Mutex<WorkerStatus>,
) {
    let losses_empty = segment.recorded_loss_overflows == loss_overflows.load(Ordering::Relaxed);
    let storage_clean = status.lock().is_ok_and(|state| state.last_error.is_none());
    if segment.rows.is_empty() && losses_empty && storage_clean {
        complete_capture_run(run_root, capture_run_id, status);
    } else if let Ok(mut state) = status.lock()
        && state.last_error.is_none()
    {
        state.last_error = Some("capture closed with unpersisted records".to_owned());
    }
}

fn flush_if_full(
    segment: &mut SegmentBuffer,
    run_root: &std::path::Path,
    capture_run_id: &str,
    status: &Mutex<WorkerStatus>,
    drops: &AtomicU64,
    policy: &DatasetPolicy,
) {
    if segment.rows.len() >= segment.capacity {
        flush_rows(
            run_root,
            capture_run_id,
            segment,
            status,
            policy.retention_segments,
            drops,
        );
    }
}

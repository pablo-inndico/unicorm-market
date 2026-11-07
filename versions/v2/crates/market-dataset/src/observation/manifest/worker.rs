use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use v2_market_observation::ObservationFamily;
use v2_runtime_core::SharedSettingsSnapshot;

use super::{SegmentArtifact, flush_segment, write_completion};
use crate::observation::{
    BaseCaptureRunId, ObservationLossCause, ObservationRecord, RecorderMessage, RecorderStatus,
    WriterLease, is_sampled_family, timestamp_nanos,
};

#[cfg(any(test, feature = "continuation-file-test-support"))]
use crate::observation::RecorderTestGate;

const SAMPLED_FLUSH_RECORDS: usize = 64;
const SAMPLED_FLUSH_BYTES: usize = 256 * 1024;
const SAMPLED_FLUSH_INTERVAL: Duration = Duration::from_secs(1);

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_worker(
    receiver: Receiver<RecorderMessage>,
    root: PathBuf,
    lease: WriterLease,
    family: ObservationFamily,
    settings: SharedSettingsSnapshot,
    base_capture_run_id: BaseCaptureRunId,
    status: Arc<RecorderStatus>,
    segment_records: usize,
    retention_segments: usize,
    #[cfg(any(test, feature = "continuation-file-test-support"))] gate: Option<RecorderTestGate>,
) -> Result<(), String> {
    let _lease = lease;
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(gate) = gate {
        gate.wait();
    }
    let run_id = format!("run-{:032x}-{}", timestamp_nanos(), std::process::id());
    let run_root = root.join(&run_id);
    fs::create_dir_all(&run_root).map_err(|error| error.to_string())?;
    let sampled = is_sampled_family(family);
    let record_limit = if sampled {
        segment_records.min(SAMPLED_FLUSH_RECORDS)
    } else {
        segment_records
    };
    let mut buffer = Vec::with_capacity(record_limit.min(status.capacity));
    let mut historical_tickets = Vec::with_capacity(
        if family == v2_market_observation::ObservationFamily::HistoricalOpenInterest {
            status.capacity
        } else {
            0
        },
    );
    let mut retained = VecDeque::new();
    let mut segment_id = 1_u64;
    let mut buffer_bytes = 0_usize;
    let mut buffer_started: Option<Instant> = None;
    loop {
        let received = receive(&receiver, sampled, buffer_started);
        let message = match received {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => {
                flush(
                    &run_root,
                    &run_id,
                    &base_capture_run_id,
                    family,
                    &settings,
                    &status,
                    &mut buffer,
                    &mut retained,
                    &mut historical_tickets,
                    segment_id,
                    retention_segments,
                )?;
                segment_id += 1;
                buffer_bytes = 0;
                buffer_started = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        status.depth.fetch_sub(1, Ordering::Relaxed);
        status
            .bytes
            .fetch_sub(message.charged_bytes, Ordering::Relaxed);
        if !Arc::ptr_eq(&message.settings, &settings) {
            if let Some(ticket) = message.historical_ticket_id {
                status.cancel_historical_ticket(ticket)?;
            }
            status.lose(
                message.record.observation,
                ObservationLossCause::SettingsMismatch,
            );
            continue;
        }
        buffer_started.get_or_insert_with(Instant::now);
        buffer_bytes = buffer_bytes.saturating_add(message.charged_bytes);
        if let Some(ticket) = message.historical_ticket_id {
            historical_tickets.push(ticket);
        }
        buffer.push(message.record);
        if flush_due(buffer.len(), buffer_bytes, record_limit, sampled) {
            flush(
                &run_root,
                &run_id,
                &base_capture_run_id,
                family,
                &settings,
                &status,
                &mut buffer,
                &mut retained,
                &mut historical_tickets,
                segment_id,
                retention_segments,
            )?;
            segment_id += 1;
            buffer_bytes = 0;
            buffer_started = None;
        }
    }
    // A row-boundary flush may exclude later metadata. With producers already
    // quiescent, one subsequent metadata-only segment drains that exact tail.
    for _ in 0..2 {
        if buffer.is_empty() && !pending_metadata(&status)? {
            break;
        }
        flush(
            &run_root,
            &run_id,
            &base_capture_run_id,
            family,
            &settings,
            &status,
            &mut buffer,
            &mut retained,
            &mut historical_tickets,
            segment_id,
            retention_segments,
        )?;
        segment_id += 1;
    }
    if pending_metadata(&status)? {
        return Err("observation metadata remains pending at completion".to_owned());
    }
    if status.metadata_state.load(Ordering::Acquire) != 0 {
        return Err("observation metadata is shadow-only or unaccounted".to_owned());
    }
    write_completion(
        &run_root,
        &run_id,
        &base_capture_run_id,
        family,
        &settings,
        &retained,
    )?;
    status.complete.store(1, Ordering::Release);
    Ok(())
}

fn pending_metadata(status: &RecorderStatus) -> Result<bool, String> {
    let losses = status
        .losses
        .lock()
        .map_err(|_| "observation pending loss lock")?;
    let dispositions = status
        .historical_dispositions
        .lock()
        .map_err(|_| "observation pending disposition lock")?;
    Ok(!losses.is_empty()
        || !dispositions.is_empty()
        || status.lineage_overflow.load(Ordering::Acquire) > 0
        || status
            .disposition_overflow
            .iter()
            .any(|value| value.load(Ordering::Acquire) > 0))
}

const fn flush_due(
    buffered_records: usize,
    buffered_bytes: usize,
    record_limit: usize,
    sampled: bool,
) -> bool {
    buffered_records >= record_limit || sampled && buffered_bytes >= SAMPLED_FLUSH_BYTES
}

fn receive(
    receiver: &Receiver<RecorderMessage>,
    sampled: bool,
    buffer_started: Option<Instant>,
) -> Result<RecorderMessage, RecvTimeoutError> {
    match buffer_started {
        Some(started) if sampled => {
            receiver.recv_timeout(SAMPLED_FLUSH_INTERVAL.saturating_sub(started.elapsed()))
        }
        _ => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
    }
}

#[allow(clippy::too_many_arguments)]
fn flush(
    run_root: &std::path::Path,
    run_id: &str,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
    settings: &SharedSettingsSnapshot,
    status: &RecorderStatus,
    buffer: &mut Vec<ObservationRecord>,
    retained: &mut VecDeque<SegmentArtifact>,
    historical_tickets: &mut Vec<u64>,
    segment_id: u64,
    retention_segments: usize,
) -> Result<(), String> {
    flush_segment(
        run_root,
        run_id,
        base_capture_run_id,
        family,
        settings,
        status,
        buffer,
        retained,
        segment_id,
        retention_segments,
    )?;
    status.commit_historical_tickets(historical_tickets)?;
    historical_tickets.clear();
    Ok(())
}

#[cfg(test)]
mod spec {
    use super::{SAMPLED_FLUSH_BYTES, SAMPLED_FLUSH_RECORDS, flush_due};

    #[test]
    fn sampled_flush_uses_the_first_record_or_byte_bound() {
        assert!(!flush_due(
            SAMPLED_FLUSH_RECORDS - 1,
            SAMPLED_FLUSH_BYTES - 1,
            SAMPLED_FLUSH_RECORDS,
            true,
        ));
        assert!(flush_due(
            SAMPLED_FLUSH_RECORDS,
            1,
            SAMPLED_FLUSH_RECORDS,
            true,
        ));
        assert!(flush_due(
            1,
            SAMPLED_FLUSH_BYTES,
            SAMPLED_FLUSH_RECORDS,
            true,
        ));
        assert!(!flush_due(
            1,
            SAMPLED_FLUSH_BYTES,
            SAMPLED_FLUSH_RECORDS,
            false,
        ));
    }
}

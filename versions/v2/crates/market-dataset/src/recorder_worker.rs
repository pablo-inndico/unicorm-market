use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::Receiver,
    },
    time::Instant,
};

use v2_runtime_core::DatasetPolicy;

use crate::{
    DatasetRecord,
    base_writer_lease::WriterLease,
    continuity::SequenceCursor,
    recorder::RecorderCommand,
    recorder_status::WorkerStatus,
    recorder_worker_support::{
        accept_loss, accept_record, append_loss_overflow, finish_capture_run, flush_all,
        rotation_result,
    },
};

pub(crate) struct RecorderWorkerContext {
    pub(crate) receiver: Receiver<RecorderCommand>,
    pub(crate) depth: Arc<AtomicU64>,
    pub(crate) status: Arc<Mutex<WorkerStatus>>,
    pub(crate) drops: Arc<AtomicU64>,
    pub(crate) loss_overflows: Arc<AtomicU64>,
    pub(crate) run_root: PathBuf,
    pub(crate) capture_run_id: String,
    pub(crate) writer_lease: WriterLease,
    pub(crate) policy: DatasetPolicy,
    pub(crate) settings_revision: u64,
    pub(crate) settings_fingerprint: u64,
    pub(crate) instrument: String,
}

pub(crate) struct SegmentBuffer {
    pub(crate) rows: Vec<DatasetRecord>,
    pub(crate) oldest_handoff: Option<Instant>,
    pub(crate) next_id: u64,
    pub(crate) capacity: usize,
    pub(crate) recorded_drops: u64,
    pub(crate) recorded_loss_overflows: u64,
    pub(crate) settings_revision: u64,
    pub(crate) settings_fingerprint: u64,
    pub(crate) instrument: String,
    pub(crate) continuity: SequenceCursor,
}

impl SegmentBuffer {
    #[cfg(test)]
    pub(crate) fn new(capacity: usize, settings_revision: u64, fingerprint: u64) -> Self {
        Self::with_instrument(
            capacity,
            settings_revision,
            fingerprint,
            "UNKNOWN".to_owned(),
        )
    }

    pub(crate) fn with_instrument(
        capacity: usize,
        settings_revision: u64,
        fingerprint: u64,
        instrument: String,
    ) -> Self {
        Self {
            rows: Vec::with_capacity(capacity),
            oldest_handoff: None,
            next_id: 1,
            capacity,
            recorded_drops: 0,
            recorded_loss_overflows: 0,
            settings_revision,
            settings_fingerprint: fingerprint,
            instrument,
            continuity: SequenceCursor::default(),
        }
    }

    pub(crate) fn push(&mut self, row: DatasetRecord, handed_off_at: Instant) {
        self.oldest_handoff = Some(
            self.oldest_handoff
                .map_or(handed_off_at, |current| current.min(handed_off_at)),
        );
        self.rows.push(row);
    }
}

pub(crate) fn run_recorder_worker(context: RecorderWorkerContext) {
    let RecorderWorkerContext {
        receiver,
        depth,
        status,
        drops,
        loss_overflows,
        run_root,
        capture_run_id,
        writer_lease,
        mut policy,
        settings_revision,
        settings_fingerprint,
        instrument,
    } = context;
    let _writer_lease = writer_lease;
    let mut segment = SegmentBuffer::with_instrument(
        policy.segment_rows,
        settings_revision,
        settings_fingerprint,
        instrument,
    );

    while let Ok(command) = receiver.recv() {
        if !matches!(
            command,
            RecorderCommand::Loss(_, _) | RecorderCommand::ExactLoss(_, _)
        ) {
            depth.fetch_sub(1, Ordering::Relaxed);
        }
        append_loss_overflow(&mut segment, &loss_overflows);
        match command {
            RecorderCommand::Record(record, handed_off_at) => accept_record(
                *record,
                handed_off_at,
                &mut segment,
                &run_root,
                &capture_run_id,
                &status,
                &drops,
                &loss_overflows,
                &policy,
            ),
            RecorderCommand::Loss(record, handed_off_at) => accept_loss(
                *record,
                handed_off_at,
                &mut segment,
                &run_root,
                &capture_run_id,
                &status,
                &drops,
                &loss_overflows,
                &policy,
            ),
            RecorderCommand::ExactLoss(record, handed_off_at) => accept_record(
                *record,
                handed_off_at,
                &mut segment,
                &run_root,
                &capture_run_id,
                &status,
                &drops,
                &loss_overflows,
                &policy,
            ),
            RecorderCommand::Flush(reply) => {
                flush_all(
                    &mut segment,
                    &run_root,
                    &capture_run_id,
                    &status,
                    &drops,
                    &loss_overflows,
                    &policy,
                );
                let result = status
                    .lock()
                    .map_err(|_| "recorder status lock".to_owned())
                    .and_then(|state| state.last_error.clone().map_or(Ok(()), Err));
                let _ = reply.try_send(result);
            }
            RecorderCommand::Rotate {
                policy: next_policy,
                revision,
                fingerprint,
                instrument,
                reply,
            } => {
                flush_all(
                    &mut segment,
                    &run_root,
                    &capture_run_id,
                    &status,
                    &drops,
                    &loss_overflows,
                    &policy,
                );
                let result = rotation_result(&segment, &loss_overflows, &status);
                if result.is_ok() {
                    segment.capacity = next_policy.segment_rows;
                    segment.settings_revision = revision;
                    segment.settings_fingerprint = fingerprint;
                    segment.instrument = instrument;
                    policy = next_policy;
                }
                let _ = reply.try_send(result);
            }
        }
    }

    flush_all(
        &mut segment,
        &run_root,
        &capture_run_id,
        &status,
        &drops,
        &loss_overflows,
        &policy,
    );
    finish_capture_run(
        &segment,
        &loss_overflows,
        &run_root,
        &capture_run_id,
        &status,
    );
}

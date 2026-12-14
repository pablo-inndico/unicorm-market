use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
};

use v2_runtime_core::SharedSettingsSnapshot;

// WRITER_PROBE_TEST_BEGIN
#[cfg(any(test, feature = "continuation-file-test-support"))]
use super::writer_probe::{self, RpiDepthWriterProbe as Probe, RpiDepthWriterStage as Stage};
// WRITER_PROBE_TEST_END

use super::{
    append_rpi_depth_row, manifest, new_rpi_depth_segment, write_completion,
    write_segment_manifest,
    writer_state::{RecorderMessage, RecorderState},
};
use crate::observation::{BaseCaptureRunId, WriterLease, timestamp_nanos};

type WriterStart = Result<(SyncSender<RecorderMessage>, JoinHandle<Result<(), String>>), String>;

pub(super) fn spawn_writer(
    family: PathBuf,
    lease: WriterLease,
    settings: SharedSettingsSnapshot,
    base: BaseCaptureRunId,
    state: Arc<RecorderState>,
    #[cfg(test)] gate: Option<crate::observation::RecorderTestGate>,
) -> WriterStart {
    let (sender, receiver) = sync_channel(state.config().item_capacity);
    let worker_state = Arc::clone(&state);
    let worker = thread::Builder::new()
        .name("v2-rpi-depth-recorder".to_owned())
        .spawn(move || {
            let _lease = lease;
            // WRITER_PROBE_TEST_BEGIN
            #[cfg(any(test, feature = "continuation-file-test-support"))]
            let probe = writer_probe::select(&family, &settings);
            // WRITER_PROBE_TEST_END

            #[cfg(test)]
            if let Some(gate) = gate {
                gate.wait();
            }
            let result = run_worker_inner(
                receiver,
                family,
                settings,
                base,
                &worker_state,
                // WRITER_PROBE_TEST_BEGIN
                #[cfg(any(test, feature = "continuation-file-test-support"))]
                probe.as_deref(),
                // WRITER_PROBE_TEST_END
            );
            if let Err(reason) = &result {
                worker_state.error(reason.clone());
            }
            result
        })
        .map_err(|error| error.to_string())?;
    Ok((sender, worker))
}

struct ActiveSegment {
    bytes: Vec<u8>,
    rows: usize,
    charge: usize,
    minimum: u64,
    maximum: u64,
}

impl ActiveSegment {
    fn new(capacity: usize) -> Self {
        Self {
            bytes: new_rpi_depth_segment(capacity),
            rows: 0,
            charge: 0,
            minimum: 0,
            maximum: 0,
        }
    }

    fn projected(&self, row: &[u8]) -> usize {
        self.bytes.len().saturating_add(4).saturating_add(row.len())
    }

    fn push(&mut self, message: RecorderMessage, max: usize) -> Result<(), String> {
        append_rpi_depth_row(&mut self.bytes, &message.row, max)?;
        if self.rows == 0 {
            self.minimum = message.admission_time_us;
            self.maximum = message.admission_time_us;
        } else {
            self.minimum = self.minimum.min(message.admission_time_us);
            self.maximum = self.maximum.max(message.admission_time_us);
        }
        self.rows += 1;
        self.charge = self.charge.saturating_add(message.charge);
        Ok(())
    }
}

fn run_worker_inner(
    receiver: Receiver<RecorderMessage>,
    family: PathBuf,
    settings: SharedSettingsSnapshot,
    base: BaseCaptureRunId,
    state: &Arc<RecorderState>,
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))] probe: Option<&Probe>,
    // WRITER_PROBE_TEST_END
) -> Result<(), String> {
    let run_id = format!("run-{}", timestamp_nanos());
    let run_root = family.join(&run_id);
    fs::create_dir_all(&run_root).map_err(|error| error.to_string())?;
    let mut active = ActiveSegment::new(state.config().segment_max_bytes);
    if active.bytes.capacity() != state.config().segment_max_bytes {
        return Err("RPI fixed buffer capacity mismatch".to_owned());
    }
    let mut retained = VecDeque::new();
    let mut segment_id = 0_u64;
    let mut partial = partial_flush::PartialFlush::default();
    loop {
        let message = match partial.receive(&receiver, active.rows >= state.config().item_capacity)
        {
            partial_flush::Next::Message(message) => Some(message),
            partial_flush::Next::Flush => None,
            partial_flush::Next::Closed => break,
        };
        if active.rows > 0
            && (partial.due()
                || message.as_ref().is_none_or(|message| {
                    message.flush_before
                        || active.projected(&message.row) > state.config().segment_max_bytes
                }))
        {
            flush(
                &run_root,
                &run_id,
                &base,
                &settings,
                state,
                &mut active,
                &mut retained,
                &mut segment_id,
                // WRITER_PROBE_TEST_BEGIN
                #[cfg(any(test, feature = "continuation-file-test-support"))]
                probe,
                // WRITER_PROBE_TEST_END
            )?;
            partial.clear();
        }
        if let Some(message) = message {
            active.push(message, state.config().segment_max_bytes)?;
            partial.pushed();
        }
    }
    if active.rows > 0 {
        flush(
            &run_root,
            &run_id,
            &base,
            &settings,
            state,
            &mut active,
            &mut retained,
            &mut segment_id,
            // WRITER_PROBE_TEST_BEGIN
            #[cfg(any(test, feature = "continuation-file-test-support"))]
            probe,
            // WRITER_PROBE_TEST_END
        )?;
    }

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let close_probe = writer_probe::span(probe, Stage::Close);
    // WRITER_PROBE_TEST_END
    write_completion(
        &run_root,
        &run_id,
        &base,
        settings.revision(),
        settings.fingerprint(),
        &retained,
        segment_id > retained.len() as u64,
        state.take_losses()?,
        state.lineage_overflow(),
        // WRITER_PROBE_TEST_BEGIN
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        probe,
        // WRITER_PROBE_TEST_END
    )?;
    state.mark_complete();
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(probe) = close_probe {
        probe.succeed();
    }
    // WRITER_PROBE_TEST_END

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn flush(
    run_root: &Path,
    run_id: &str,
    base: &BaseCaptureRunId,
    settings: &SharedSettingsSnapshot,
    state: &RecorderState,
    active: &mut ActiveSegment,
    retained: &mut VecDeque<manifest::RpiSegmentArtifact>,
    segment_id: &mut u64,
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))] probe: Option<&Probe>,
    // WRITER_PROBE_TEST_END
) -> Result<(), String> {
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let segment_probe = writer_probe::span(probe, Stage::Segment);
    // WRITER_PROBE_TEST_END

    *segment_id = segment_id.saturating_add(1);
    let artifact = write_segment_manifest(
        run_root,
        run_id,
        base,
        settings.revision(),
        settings.fingerprint(),
        *segment_id,
        active.rows,
        (active.minimum, active.maximum),
        &active.bytes,
        // WRITER_PROBE_TEST_BEGIN
        #[cfg(any(test, feature = "continuation-file-test-support"))]
        probe,
        // WRITER_PROBE_TEST_END
    )?;
    state.add_segment(active.rows, active.charge);
    retained.push_back(artifact);

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    let retention_probe = writer_probe::span(probe, Stage::Retention);
    // WRITER_PROBE_TEST_END
    while retained.len() > state.config().retention_segments {
        if let Some(expired) = retained.pop_front() {
            fs::remove_file(expired.data).map_err(|error| error.to_string())?;
            fs::remove_file(expired.manifest).map_err(|error| error.to_string())?;
        }
    }

    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(probe) = retention_probe {
        probe.succeed();
    }
    // WRITER_PROBE_TEST_END
    active.bytes.truncate(16);
    active.bytes[12..16].fill(0);
    active.rows = 0;
    active.charge = 0;
    active.minimum = 0;
    active.maximum = 0;
    // WRITER_PROBE_TEST_BEGIN
    #[cfg(any(test, feature = "continuation-file-test-support"))]
    if let Some(probe) = segment_probe {
        probe.succeed();
    }
    // WRITER_PROBE_TEST_END

    Ok(())
}

#[cfg(test)]
#[path = "writer_buffer_reuse_spec.rs"]
mod buffer_reuse_spec;

#[cfg(test)]
#[path = "writer_liveness_spec.rs"]
mod liveness_spec;

#[path = "partial_flush.rs"]
mod partial_flush;

#[cfg(test)]
#[path = "writer_total_budget_spec.rs"]
mod total_budget_spec;

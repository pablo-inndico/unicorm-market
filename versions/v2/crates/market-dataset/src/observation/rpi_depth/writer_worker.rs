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
            #[cfg(test)]
            if let Some(gate) = gate {
                gate.wait();
            }
            let result = run_worker_inner(receiver, family, settings, base, &worker_state);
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
    fn new() -> Self {
        Self {
            bytes: new_rpi_depth_segment(),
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
) -> Result<(), String> {
    let run_id = format!("run-{}", timestamp_nanos());
    let run_root = family.join(&run_id);
    fs::create_dir_all(&run_root).map_err(|error| error.to_string())?;
    let mut active = ActiveSegment::new();
    let mut retained = VecDeque::new();
    let mut segment_id = 0_u64;
    for message in receiver {
        if active.rows > 0
            && (message.flush_before
                || active.projected(&message.row) > state.config().segment_max_bytes)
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
            )?;
        }
        active.push(message, state.config().segment_max_bytes)?;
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
        )?;
    }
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
    )?;
    state.mark_complete();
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
) -> Result<(), String> {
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
    )?;
    state.add_segment(active.rows, active.charge);
    retained.push_back(artifact);
    while retained.len() > state.config().retention_segments {
        if let Some(expired) = retained.pop_front() {
            fs::remove_file(expired.data).map_err(|error| error.to_string())?;
            fs::remove_file(expired.manifest).map_err(|error| error.to_string())?;
        }
    }
    *active = ActiveSegment::new();
    Ok(())
}

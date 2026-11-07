use std::{
    fs,
    io::Write,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use crate::{
    capture_run::verified_completion,
    parquet_segment::{SegmentWriteRequest, write_segment},
    recorder_status::WorkerStatus,
    recorder_worker::SegmentBuffer,
    verify_capture_run,
};

pub(crate) fn acquire_writer_lease(
    root: &Path,
) -> Result<crate::base_writer_lease::WriterLease, String> {
    crate::base_writer_lease::acquire(root)
}

pub(crate) fn recover_abandoned_runs(root: &Path) -> Result<usize, String> {
    let mut recovered = 0_usize;
    for entry in fs::read_dir(root).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if !path.is_dir() || verified_completion(&path).is_ok() {
            continue;
        }
        let mut partials = Vec::new();
        for child in fs::read_dir(&path).map_err(|error| error.to_string())? {
            let child = child.map_err(|error| error.to_string())?.path();
            if child
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".partial"))
            {
                partials.push(child);
            }
        }
        for partial in &partials {
            fs::rename(partial, partial.with_extension("abandoned"))
                .map_err(|error| error.to_string())?;
        }
        let marker = path.join("run.abandoned.json");
        if marker.is_file() {
            continue;
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(marker)
            .map_err(|error| error.to_string())?;
        writeln!(
            file,
            "{{\"complete\":false,\"abandoned_partials\":{}}}",
            partials.len()
        )
        .map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        fs::File::open(&path)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| error.to_string())?;
        recovered += 1;
    }
    Ok(recovered)
}

pub(crate) fn flush_rows(
    root: &Path,
    capture_run_id: &str,
    segment: &mut SegmentBuffer,
    status: &Mutex<WorkerStatus>,
    _retention: usize,
    drops: &AtomicU64,
) {
    if segment.rows.is_empty() {
        return;
    }
    let handed_off_at = segment.oldest_handoff.take().unwrap_or_else(Instant::now);
    let current_drops = drops.load(Ordering::Relaxed);
    let incomplete = (current_drops > segment.recorded_drops).then(|| {
        format!(
            "{} recorder queue drops before segment close",
            current_drops - segment.recorded_drops
        )
    });
    let result = write_segment(
        SegmentWriteRequest {
            root,
            capture_run_id,
            id: segment.next_id,
            settings_identity: (segment.settings_revision, segment.settings_fingerprint),
            rows: &segment.rows,
            incomplete,
        },
        &mut segment.continuity,
    );
    let mut published = false;
    if let Ok(mut state) = status.lock() {
        let elapsed_us = handed_off_at.elapsed().as_micros() as u64;
        state.recorder_lag_us = elapsed_us;
        state.recorder_latency.observe(elapsed_us);
        match result {
            Ok(result) => {
                published = true;
                let manifest = result.manifest;
                state.segments += 1;
                state.records += manifest.row_count as u64;
                state.incomplete_segments += u64::from(!manifest.complete);
                state.segment_write_latency.observe(result.parquet_write_us);
                state
                    .manifest_write_latency
                    .observe(result.manifest_write_us);
                state.last_segment_bytes = result.parquet_bytes;
                state.last_error = None;
                state.active_segment_id = segment.next_id.saturating_add(1);
            }
            Err(error) => state.last_error = Some(error),
        }
    }
    if published {
        segment.rows.clear();
        segment.recorded_drops = current_drops;
        segment.next_id += 1;
    } else {
        segment.oldest_handoff = Some(handed_off_at);
        quarantine_failed_segment(root, segment.next_id);
    }
}

fn quarantine_failed_segment(root: &Path, id: u64) {
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    for extension in ["parquet.partial", "parquet", "manifest.json.partial"] {
        let path = root.join(format!("segment-{id:020}.{extension}"));
        if path.is_file() {
            let quarantine =
                root.join(format!("segment-{id:020}.{extension}.failed-{suffix:032x}"));
            let _ = fs::rename(path, quarantine);
        }
    }
}

pub(crate) fn enforce_run_retention(root: &Path, retention: usize) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut runs = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && verify_capture_run(path).complete)
        .collect::<Vec<_>>();
    runs.sort();
    let excess = runs.len().saturating_sub(retention);
    for run in runs.into_iter().take(excess) {
        let _ = fs::remove_dir_all(run);
    }
}

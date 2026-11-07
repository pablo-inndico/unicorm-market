use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use v2_runtime_core::SharedSettingsSnapshot;

use crate::{
    capture_run::{
        ACTIVE_CAPTURE_MARKER, CAPTURE_COMPLETION_SCHEMA_VERSION, CaptureRunCompletion,
        manifest_root,
    },
    recorder_status::WorkerStatus,
};

pub(crate) fn allocate_capture_run(
    root: &Path,
    settings: &SharedSettingsSnapshot,
) -> Result<(String, PathBuf), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    for attempt in 0..1_000_u32 {
        let id = format!(
            "run-{now:032x}-{:08x}-r{}-{:016x}-{attempt:03}",
            std::process::id(),
            settings.revision(),
            settings.fingerprint()
        );
        let path = root.join(&id);
        match fs::create_dir(&path) {
            Ok(()) => {
                initialize_active_run(&path, &id)?;
                return Ok((id, path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("capture run namespace exhausted".to_owned())
}

fn initialize_active_run(path: &Path, id: &str) -> Result<(), String> {
    let active = path.join(ACTIVE_CAPTURE_MARKER);
    let result = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&active)
        .and_then(|mut file| {
            file.write_all(id.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::File::open(path))
        .and_then(|directory| directory.sync_all());
    if let Err(error) = result {
        let _ = fs::remove_dir_all(path);
        return Err(error.to_string());
    }
    Ok(())
}

pub(crate) fn complete_capture_run(root: &Path, id: &str, status: &Mutex<WorkerStatus>) {
    let path = root.join("run.complete.json");
    let partial = root.join("run.complete.json.partial");
    let result = completion_body(root, id)
        .and_then(|body| write_partial(&partial, &body))
        .and_then(|()| fs::rename(&partial, &path).map_err(|error| error.to_string()))
        .and_then(|()| sync_completion_directory(root))
        .and_then(|()| {
            fs::remove_file(root.join(ACTIVE_CAPTURE_MARKER)).map_err(|error| error.to_string())
        });
    if let Ok(mut state) = status.lock() {
        state.manifest_complete = result.is_ok();
        if let Err(error) = result {
            state.last_error = Some(error);
        }
    }
}

fn completion_body(root: &Path, id: &str) -> Result<Vec<u8>, String> {
    let (segment_count, manifest_root_sha256) = manifest_root(root)?;
    serde_json::to_vec(&CaptureRunCompletion {
        schema_version: CAPTURE_COMPLETION_SCHEMA_VERSION,
        capture_run_id: id.to_owned(),
        complete: true,
        segment_count,
        manifest_root_sha256,
    })
    .map_err(|error| error.to_string())
}

fn write_partial(path: &Path, body: &[u8]) -> Result<(), String> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.write_all(body).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())
}

pub(crate) fn sync_completion_directory(root: &Path) -> Result<(), String> {
    #[cfg(test)]
    if let Ok(mut target) = COMPLETION_SYNC_FAILURE.lock()
        && target.as_deref() == Some(root)
    {
        target.take();
        return Err("injected completion directory sync failure".to_owned());
    }
    fs::File::open(root)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
static COMPLETION_SYNC_FAILURE: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn fail_next_completion_directory_sync(root: &Path) {
    if let Ok(mut target) = COMPLETION_SYNC_FAILURE.lock() {
        *target = Some(root.to_path_buf());
    }
}

//! Capture a new folder's saved identity before any store opens, then publish
//! it off the evidence path once the first applied measurement scope agrees.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

use v2_operation_settings::{
    DirectionMode, ExecutionChoice, OperationCandidate, OperationSnapshot,
};
use v2_runtime_core::SettingsSnapshot;

const MAX_INPUT: u64 = 1_048_576;
const WAITING: u8 = 0;
const MATCHED: u8 = 1;
const FINISHED: u8 = 2;

// Check a fixed set of names. A directory, broken link, empty file or unreadable
// path at an old log location counts as prior evidence too.
fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

fn saved(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_INPUT {
        return None;
    }
    let mut raw = String::new();
    File::open(path)
        .ok()?
        .take(MAX_INPUT + 1)
        .read_to_string(&mut raw)
        .ok()?;
    (raw.len() as u64 <= MAX_INPUT).then_some(raw)
}

pub(super) struct RunManifest {
    folder: PathBuf,
    scope: String,
    document: String,
    state: AtomicU8,
}

impl RunManifest {
    pub(super) fn prepare(
        op: &OperationSnapshot,
        status: Option<&Path>,
        direction: Option<&Path>,
        shadow: Option<&Path>,
    ) -> Option<Self> {
        if op.direction.host.mode != DirectionMode::Measure
            || op.execution.mode == ExecutionChoice::Real
        {
            return None;
        }
        let status = status?;
        let folder = status.parent()?;
        if status.file_name()? != "status.json"
            || direction? != folder.join("direction.sqlite")
            || (op.execution.mode == ExecutionChoice::Shadow
                && shadow? != folder.join("entry-flow.sqlite"))
        {
            return None;
        }
        for name in [
            "run.json",
            "run.json.init",
            "status.json",
            "status.json.tmp",
            "direction.sqlite",
            "direction.sqlite-journal",
            "direction.sqlite-wal",
            "direction.sqlite-shm",
            "entry-flow.sqlite",
            "entry-flow.sqlite-journal",
            "entry-flow.sqlite-wal",
            "entry-flow.sqlite-shm",
        ] {
            if !absent(&folder.join(name)) {
                return None;
            }
        }
        let operation = OperationCandidate::parse(&saved(&folder.join("operation.settings"))?)
            .ok()?
            .accept(op.revision())
            .ok()?;
        if operation.fingerprint() != op.fingerprint() {
            return None;
        }
        let applied =
            SettingsSnapshot::decode_saved(&saved(&folder.join("settings.snapshot"))?).ok()?;
        Some(Self {
            folder: folder.to_owned(),
            scope: v2_direction_host::measurement_scope(&applied, op),
            document: format!(
                "{{\"operation_settings_fingerprint\":\"{}\",\"general_settings_snapshot_fingerprint\":\"{}\"}}\n",
                op.fingerprint(),
                applied.fingerprint()
            ),
            state: AtomicU8::new(WAITING),
        })
    }

    /// Remember the first actual binding even if the status reader misses it.
    pub(super) fn bind(&self, scope: &str) {
        let next = if scope == self.scope {
            MATCHED
        } else {
            FINISHED
        };
        let _ = self
            .state
            .compare_exchange(WAITING, next, Ordering::Release, Ordering::Relaxed);
    }

    /// Called only by the status writer. A failed or interrupted publication
    /// leaves the report unverifiable. Future processes cannot attest old logs.
    pub(super) fn publish(&self, current: Option<&str>) -> io::Result<()> {
        if current != Some(self.scope.as_str())
            || self
                .state
                .compare_exchange(MATCHED, FINISHED, Ordering::AcqRel, Ordering::Relaxed)
                .is_err()
        {
            return Ok(());
        }
        let manifest = self.folder.join("run.json");
        let temporary = self.folder.join("run.json.init");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            file.write_all(self.document.as_bytes())?;
            file.sync_all()?;
            // Atomically install complete bytes; hard_link cannot replace a winner.
            match fs::hard_link(&temporary, &manifest) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
                other => other,
            }
        })();
        let cleanup = fs::remove_file(&temporary);
        result.and(cleanup)?;
        File::open(if self.folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &self.folder
        })?
        .sync_all()
    }
}

#[cfg(test)]
#[path = "run_manifest_spec.rs"]
mod spec;

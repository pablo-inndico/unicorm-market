//! Fixed slices allow the two SQLite writers to commit independently.
use super::{Lane, invalid};
use rusqlite::Result;
use std::{ffi::OsString, fs, io, path::Path};

/// Per-file allowance for the operator's bounded metadata and log writers.
/// Status replacement charges the live file and its temporary file separately.
/// Caller-owned stdout/stderr files are measured by name at writer admission.
/// Their redirect owner controls subsequent growth.
pub const fn metadata_file_limit(run_bytes: u64) -> u64 {
    run_bytes / 64
}

impl Lane {
    pub(crate) fn main_bytes(self, bytes: u64) -> u64 {
        match self {
            Self::Direction => bytes / 4,
            Self::Shadow => bytes / 8,
        }
    }

    fn sibling(self) -> (Self, &'static str) {
        match self {
            Self::Direction => (Self::Shadow, "entry-flow.sqlite"),
            Self::Shadow => (Self::Direction, "direction.sqlite"),
        }
    }
}

fn bytes(path: &Path) -> Result<u64> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(m.len()),
        Ok(_) => Err(invalid(format!(
            "expected regular file: {}",
            path.display()
        ))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(invalid(format!("{}: {e}", path.display()))),
    }
}

fn sidecar(path: &Path, suffix: &str) -> OsString {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name
}

fn database(path: &Path, limit: u64) -> Result<()> {
    if bytes(path)? > limit {
        return Err(invalid(format!(
            "{} exceeds main file budget",
            path.display()
        )));
    }
    // With cache spill disabled DELETE journaling writes each original page at
    // most once, plus 8 bytes per page and one aligned journal header.
    if bytes(Path::new(&sidecar(path, "-journal")))? > limit + limit / 64 + 65_536 {
        return Err(invalid("rollback journal exceeds budget"));
    }
    for suffix in ["-wal", "-shm"] {
        if bytes(Path::new(&sidecar(path, suffix)))? > 0 {
            return Err(invalid("WAL run requires offline inspection"));
        }
    }
    Ok(())
}

pub(crate) fn inspect(path: &Path, lane: Lane, limit: u64) -> Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    database(path, lane.main_bytes(limit))?;
    let (peer, name) = lane.sibling();
    database(&folder.join(name), peer.main_bytes(limit))?;
    let mut used = 0_u64;
    for name in [
        "run.log",
        "service.log",
        "status.json",
        "status.json.tmp",
        "run.json",
        "run.json.init",
        "operation.settings",
        "settings.snapshot",
        "settings.snapshot.tmp",
    ] {
        let size = bytes(&folder.join(name))?;
        if size > metadata_file_limit(limit) {
            return Err(invalid(format!("{name} exceeds metadata allowance")));
        }
        used = used.saturating_add(size);
    }
    if used > limit / 8 {
        return Err(invalid("run metadata budget exhausted"));
    }
    Ok(())
}

pub(crate) fn reserve_space(path: &Path, limit: u64) -> Result<()> {
    // Both optional writers may be in flight. Require enough free filesystem
    // space for an entire run's remaining growth, including the close journal.
    let stat = rustix::fs::statvfs(path).map_err(|e| invalid(e.to_string()))?;
    if (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64) < limit {
        return Err(invalid("filesystem space reserved for recovery"));
    }
    Ok(())
}

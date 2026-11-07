//! Base-recorder lifecycle exclusion; independent of observation extensions.

use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

/// Noncloneable authority retained through startup and the actual worker.
/// The marker is removed before the persistent-inode guard is released.
pub(crate) struct WriterLease {
    marker: PathBuf,
    owner_pid: u32,
    _guard: Option<NativeGuard>,
}

impl Drop for WriterLease {
    fn drop(&mut self) {
        if self.owner_pid == std::process::id() {
            let _ = fs::remove_file(&self.marker);
        }
    }
}

struct NativeGuard {
    #[cfg(unix)]
    file: File,
    #[cfg(unix)]
    owner_pid: u32,
}

impl Drop for NativeGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        if self.owner_pid == std::process::id() {
            use std::os::fd::AsRawFd;
            // SAFETY: only the successful acquiring process releases authority.
            // A temporary nonwriter fork reference must not retain its lock.
            let _ = unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    Guarded,
    StaleRead,
    MarkerCreated,
    PidSynced,
}

pub(crate) fn acquire(root: &Path) -> Result<WriterLease, String> {
    acquire_observed(root, |_| Ok(()))
}

pub(crate) fn acquire_observed(
    root: &Path,
    mut observe: impl FnMut(Point) -> Result<(), String>,
) -> Result<WriterLease, String> {
    let owner_pid = std::process::id();
    let guard = native_guard(root, owner_pid)?;
    observe(Point::Guarded)?;
    let marker = root.join(".writer.lock");
    let create = || {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
    };
    let mut file = match create() {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            recover_stale(root, &marker, &mut observe)?;
            create().map_err(|error| error.to_string())?
        }
        Err(error) => return Err(error.to_string()),
    };
    // Establish cleanup authority before initialization, hooks or unwinds.
    let lease = WriterLease {
        marker,
        owner_pid,
        _guard: guard,
    };
    observe(Point::MarkerCreated)?;
    writeln!(file, "{}", std::process::id()).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    observe(Point::PidSynced)?;
    Ok(lease)
}

#[cfg(unix)]
fn native_guard(root: &Path, owner_pid: u32) -> Result<Option<NativeGuard>, String> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join(".writer.guard"))
        .map_err(|error| error.to_string())?;
    if !file
        .metadata()
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Err("base writer guard must be a regular file".to_owned());
    }
    // SAFETY: fresh owned descriptor, never cloned/exposed. LOCK_NB refuses
    // contention without waiting. Failed contenders never own explicit unlock.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(format!(
            "dataset root already has a live writer or exclusive ownership is unavailable: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(Some(NativeGuard { file, owner_pid }))
}

#[cfg(not(unix))]
fn native_guard(_root: &Path, _owner_pid: u32) -> Result<Option<NativeGuard>, String> {
    Ok(None)
}

#[cfg(unix)]
fn recover_stale(
    root: &Path,
    marker: &Path,
    observe: &mut impl FnMut(Point) -> Result<(), String>,
) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(marker)
        .map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 32 {
        return Err("base writer marker is not valid dead-owner evidence".to_owned());
    }
    let mut bytes = String::new();
    file.take(33)
        .read_to_string(&mut bytes)
        .map_err(|error| error.to_string())?;
    let pid = bytes
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|pid| *pid > 0)
        .ok_or_else(|| "invalid base writer PID marker".to_owned())?;
    if !process_absent(pid) {
        return Err(
            "dataset root already has a live writer or ownership cannot be verified".to_owned(),
        );
    }
    observe(Point::StaleRead)?;
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    // Preserve the base namespace. Collision never overwrites an old artifact.
    fs::hard_link(
        marker,
        root.join(format!(".writer.lock.abandoned-{suffix:032x}")),
    )
    .map_err(|error| error.to_string())?;
    fs::remove_file(marker).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn recover_stale(
    _root: &Path,
    _marker: &Path,
    _observe: &mut impl FnMut(Point) -> Result<(), String>,
) -> Result<(), String> {
    Err("existing base writer marker requires supported owner recovery".to_owned())
}

#[cfg(unix)]
fn process_absent(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return true;
    };
    // SAFETY: positive PID only; signal zero probes without sending a signal.
    let result = unsafe { libc::kill(pid, 0) };
    result != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(all(test, unix))]
#[test]
fn mismatched_process_identity_cannot_remove_marker_or_unlock_owner() {
    let root = std::env::temp_dir().join(format!(
        "v2-base-lease-identity-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let mut lease = acquire(&root).unwrap();
    let bytes = fs::read(&lease.marker).unwrap();
    // Test-only identity seam in ordinary execution, never Rust Drop after fork.
    // Duplicate this one reference solely to observe suppression of LOCK_UN.
    let reference = lease._guard.as_ref().unwrap().file.try_clone().unwrap();
    lease.owner_pid = 0;
    lease._guard.as_mut().unwrap().owner_pid = 0;
    let cleanup = WriterLease {
        marker: lease.marker.clone(),
        owner_pid: std::process::id(),
        _guard: Some(NativeGuard {
            file: reference,
            owner_pid: std::process::id(),
        }),
    };
    drop(lease);
    assert_eq!(fs::read(&cleanup.marker).unwrap(), bytes);
    assert!(
        acquire(&root).is_err(),
        "a nonowner must not explicitly unlock"
    );
    drop(cleanup);
    drop(acquire(&root).unwrap());
    fs::remove_dir_all(root).unwrap();
}

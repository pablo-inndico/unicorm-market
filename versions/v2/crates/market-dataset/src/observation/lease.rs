//! Off-path local writer exclusion. The persistent guard inode is never removed.

#[cfg(unix)]
use std::{fs::File, io::Read};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

/// Noncloneable write authority, moved into the actual worker before spawn.
/// Marker removal happens before the descriptor-held exclusion is released.
pub(super) struct WriterLease {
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
            // SAFETY: only the acquiring process releases logical authority.
            // Inherited nonwriter references must not retain a released lock.
            let _ = unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Point {
    Guarded,
    StaleRead,
    MarkerCreated,
    PidSynced,
}

pub(super) fn acquire_lease(root: &Path) -> Result<WriterLease, String> {
    acquire_observed(root, |_| Ok(()))
}

pub(super) fn acquire_observed(
    root: &Path,
    mut observe: impl FnMut(Point) -> Result<(), String>,
) -> Result<WriterLease, String> {
    let owner_pid = std::process::id();
    let guard = native_guard(root, owner_pid)?;
    observe(Point::Guarded)?;
    let marker = root.join(".writer.lock");
    let create = || {
        OpenOptions::new()
            .create_new(true)
            .write(true)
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
    // Own cleanup BEFORE any PID write, callback, failure or unwind can occur.
    let lease = WriterLease {
        marker,
        owner_pid,
        _guard: guard,
    };
    observe(Point::MarkerCreated)?;
    writeln!(file, "{owner_pid}").map_err(|error| error.to_string())?;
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
        return Err("observation writer guard must be a regular file".to_owned());
    }
    // SAFETY: the fresh independently opened descriptor stays valid and is not
    // cloned/exposed by this helper. Failed independent contenders never own unlock.
    // LOCK_NB refuses contention without waiting.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(format!(
            "observation family writer exclusion refused: {}",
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
        return Err("observation writer marker is not valid dead-owner evidence".to_owned());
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
        .ok_or_else(|| "invalid observation writer PID marker".to_owned())?;
    if !process_absent(pid) {
        return Err("observation family already has a live or uncertain writer".to_owned());
    }
    observe(Point::StaleRead)?;
    // An existing abandoned artifact is never overwritten, even on collision.
    fs::hard_link(
        marker,
        root.join(format!(".writer.abandoned-{}", super::timestamp_nanos())),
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
    Err("existing observation writer marker requires supported owner recovery".to_owned())
}

#[cfg(unix)]
fn process_absent(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        // Preserve the legacy u32 marker's explicit out-of-range dead sentinel.
        return true;
    };
    // SAFETY: positive PID only; signal zero probes existence without signaling.
    let result = unsafe { libc::kill(pid, 0) };
    result != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(all(test, unix))]
#[test]
fn nonowner_identity_cannot_remove_marker_or_unlock_family_guard() {
    let root = std::env::temp_dir().join(format!(
        "v2-family-lease-identity-{}-{}",
        std::process::id(),
        super::timestamp_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let mut lease = acquire_lease(&root).unwrap();
    let bytes = fs::read(&lease.marker).unwrap();
    // Test-only identity seam in normal execution: NEVER Rust Drop after fork.
    // Duplicate this reference solely to observe suppression of explicit unlock.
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
    assert_eq!(
        fs::read(&cleanup.marker).unwrap(),
        bytes,
        "nonowner removed marker"
    );
    use std::os::fd::AsRawFd;
    let independent = File::open(root.join(".writer.guard")).unwrap();
    // SAFETY: independent owned test descriptor; marker refusal alone cannot
    // prove native exclusion because the retained PID is still live.
    let result = unsafe { libc::flock(independent.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    let errno = (result == -1)
        .then(|| std::io::Error::last_os_error().raw_os_error())
        .flatten();
    let refused = result == -1
        && matches!(errno, Some(code) if code == libc::EWOULDBLOCK || code == libc::EAGAIN);
    drop(independent);
    assert!(refused, "nonowner explicitly unlocked the native guard");
    assert!(
        acquire_lease(&root).is_err(),
        "nonowner unlocked live authority"
    );
    drop(cleanup);
    drop(acquire_lease(&root).unwrap());
    fs::remove_dir_all(root).unwrap();
}

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "v2-base-writer-lease-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn base_writer_cannot_reclaim_a_live_empty_create_new_marker() {
    let root = Root::new();
    let path = root.0.join(".writer.lock");
    let original = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap();
    let contender = crate::recorder_storage::acquire_writer_lease(&root.0);
    let refused = contender.is_err();
    drop(contender);
    assert_eq!(original.metadata().unwrap().len(), 0);
    assert!(
        refused,
        "a live empty base writer marker must not be guessed abandoned"
    );
    assert_eq!(fs::read(&path).unwrap(), b"");
}

#[cfg(unix)]
#[test]
fn actual_base_acquisition_phases_exclude_contenders_and_reuse_guard_inode() {
    use crate::base_writer_lease::{Point, acquire_observed};
    use std::os::unix::fs::MetadataExt;
    let root = Root::new();
    let other = Root::new();
    let mut phases = Vec::new();
    let owner = acquire_observed(&root.0, |point| {
        phases.push(point);
        assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
        drop(crate::recorder_storage::acquire_writer_lease(&other.0).unwrap());
        if point == Point::MarkerCreated {
            assert!(fs::read(root.0.join(".writer.lock")).unwrap().is_empty());
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        phases,
        [Point::Guarded, Point::MarkerCreated, Point::PidSynced]
    );
    let inode = fs::metadata(root.0.join(".writer.guard")).unwrap().ino();
    drop(owner);
    assert!(!root.0.join(".writer.lock").exists());
    let next = crate::recorder_storage::acquire_writer_lease(&root.0).unwrap();
    assert_eq!(
        fs::metadata(root.0.join(".writer.guard")).unwrap().ino(),
        inode
    );
    assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
    drop(next);
    assert_eq!(
        fs::metadata(root.0.join(".writer.guard")).unwrap().ino(),
        inode
    );
}

#[cfg(unix)]
#[test]
fn competing_stale_recoverers_preserve_original_base_artifacts_and_owner() {
    use crate::base_writer_lease::{Point, acquire_observed};
    let root = Root::new();
    let marker = root.0.join(".writer.lock");
    let dead = u32::MAX.to_string();
    fs::write(&marker, &dead).unwrap();
    let old = root.0.join("prior.parquet");
    fs::write(&old, b"prior-immutable-bytes").unwrap();
    let mut recovered = false;
    let owner = acquire_observed(&root.0, |point| {
        if point == Point::StaleRead {
            recovered = true;
            let contenders: Vec<_> = (0..2)
                .map(|_| {
                    let path = root.0.clone();
                    std::thread::spawn(move || {
                        crate::recorder_storage::acquire_writer_lease(&path).is_err()
                    })
                })
                .collect();
            let refused: Vec<_> = contenders
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect();
            assert!(refused.into_iter().all(|value| value));
            assert_eq!(fs::read_to_string(&marker).unwrap(), dead);
        }
        Ok(())
    })
    .unwrap();
    assert!(recovered);
    let live = fs::read(&marker).unwrap();
    assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
    assert_eq!(fs::read(&marker).unwrap(), live);
    assert_eq!(fs::read(old).unwrap(), b"prior-immutable-bytes");
    let abandoned: Vec<_> = fs::read_dir(&root.0)
        .unwrap()
        .flatten()
        .filter(|item| {
            item.file_name()
                .to_string_lossy()
                .starts_with(".writer.lock.abandoned-")
        })
        .collect();
    assert_eq!(abandoned.len(), 1);
    let name = abandoned[0].file_name().to_string_lossy().into_owned();
    let suffix = name.strip_prefix(".writer.lock.abandoned-").unwrap();
    assert_eq!(suffix.len(), 32);
    assert!(suffix.chars().all(|value| value.is_ascii_hexdigit()));
    assert_eq!(fs::read_to_string(abandoned[0].path()).unwrap(), dead);
    drop(owner);
}

#[test]
fn invalid_or_live_base_markers_remain_unmodified_and_never_recovered() {
    for bytes in [b"".as_slice(), b"invalid", b"0", b"-1", &[b'9'; 80], &[255]] {
        let root = Root::new();
        let marker = root.0.join(".writer.lock");
        fs::write(&marker, bytes).unwrap();
        assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
        assert_eq!(fs::read(marker).unwrap(), bytes);
        assert!(
            !fs::read_dir(&root.0)
                .unwrap()
                .flatten()
                .any(|item| item.file_name().to_string_lossy().contains("abandoned"))
        );
    }
    let root = Root::new();
    let live = std::process::id().to_string();
    fs::write(root.0.join(".writer.lock"), &live).unwrap();
    assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
    assert_eq!(
        fs::read_to_string(root.0.join(".writer.lock")).unwrap(),
        live
    );
}

#[test]
fn live_base_writer_rejection_preserves_existing_error_vocabulary() {
    let root = Root::new();
    let owner = crate::recorder_storage::acquire_writer_lease(&root.0).unwrap();
    let rejected = crate::recorder_storage::acquire_writer_lease(&root.0)
        .err()
        .unwrap();
    assert!(
        rejected.contains("live writer"),
        "existing status callers depend on this vocabulary: {rejected}"
    );
    drop(owner);
    fs::write(root.0.join(".writer.lock"), std::process::id().to_string()).unwrap();
    let legacy = crate::recorder_storage::acquire_writer_lease(&root.0)
        .err()
        .unwrap();
    assert!(
        legacy.contains("live writer"),
        "legacy active-owner diagnostics remain compatible: {legacy}"
    );
}

#[cfg(unix)]
#[test]
fn base_initialization_failure_or_unwind_releases_only_owned_markers() {
    use crate::base_writer_lease::{Point, acquire_observed};
    for point in [Point::Guarded, Point::MarkerCreated, Point::PidSynced] {
        for unwind in [false, true] {
            let root = Root::new();
            let result = std::panic::catch_unwind(|| {
                acquire_observed(&root.0, |at| {
                    if at != point {
                        return Ok(());
                    }
                    if unwind {
                        panic!("injected base lease initialization unwind");
                    }
                    Err("injected base lease initialization error".to_owned())
                })
            });
            assert!(result.is_err() || result.is_ok_and(|value| value.is_err()));
            assert!(!root.0.join(".writer.lock").exists());
            drop(crate::recorder_storage::acquire_writer_lease(&root.0).unwrap());
        }
    }
    let root = Root::new();
    fs::write(root.0.join(".writer.lock"), b"uncertain").unwrap();
    assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
    assert_eq!(fs::read(root.0.join(".writer.lock")).unwrap(), b"uncertain");
}

#[cfg(unix)]
#[test]
fn base_ownership_symlink_directory_and_fifo_are_refused_without_blocking() {
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, symlink},
    };
    for name in [".writer.guard", ".writer.lock"] {
        let root = Root::new();
        let target = root.0.join("unowned");
        fs::write(&target, u32::MAX.to_string()).unwrap();
        symlink(&target, root.0.join(name)).unwrap();
        assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), u32::MAX.to_string());
        assert!(
            fs::symlink_metadata(root.0.join(name))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
    for name in [".writer.guard", ".writer.lock"] {
        let root = Root::new();
        fs::create_dir(root.0.join(name)).unwrap();
        assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
    }
    for name in [".writer.guard", ".writer.lock"] {
        let root = Root::new();
        let path = root.0.join(name);
        let path_bytes = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: NUL-terminated unique fixture path, no existing file target.
        assert_eq!(unsafe { libc::mkfifo(path_bytes.as_ptr(), 0o600) }, 0);
        assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
        assert!(fs::symlink_metadata(path).unwrap().file_type().is_fifo());
    }
}

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}

#[test]
fn actual_base_startup_failure_releases_lease_without_rewriting_evidence() {
    let root = Root::new();
    // Real abandoned-run inspection cannot create a marker over this directory.
    let incomplete = root.0.join("run-existing-incomplete");
    fs::create_dir(&incomplete).unwrap();
    let blocker = incomplete.join("run.abandoned.json");
    fs::create_dir(&blocker).unwrap();
    let prior = incomplete.join("prior.obs");
    fs::write(&prior, b"original-evidence").unwrap();
    let failed = crate::AsyncDatasetRecorder::start(settings(), root.0.clone()).is_err();
    assert!(failed);
    assert!(blocker.is_dir());
    assert_eq!(fs::read(&prior).unwrap(), b"original-evidence");
    assert!(!root.0.join(".writer.lock").exists());
    drop(crate::recorder_storage::acquire_writer_lease(&root.0).unwrap());
}

#[test]
fn actual_base_worker_holds_exclusion_until_joined_close_and_preserves_settings() {
    use std::sync::Arc;
    let root = Root::new();
    let settings = settings();
    let recorder = crate::AsyncDatasetRecorder::start(settings.clone(), root.0.clone()).unwrap();
    recorder.flush().unwrap(); // Actual receiver has processed a barrier.
    assert!(Arc::ptr_eq(
        &settings,
        &recorder.settings_snapshot().unwrap()
    ));
    assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
    assert!(crate::AsyncDatasetRecorder::start(settings.clone(), root.0.clone()).is_err());
    let id = recorder.status().capture_run_id;
    drop(recorder); // Existing Drop performs actual native join.
    let completed = root.0.join(&id).join("run.complete.json");
    let original = fs::read(&completed).unwrap();
    assert!(!root.0.join(".writer.lock").exists());
    let next = crate::AsyncDatasetRecorder::start(settings, root.0.clone()).unwrap();
    assert_ne!(next.status().capture_run_id, id);
    next.flush().unwrap();
    assert_eq!(fs::read(&completed).unwrap(), original);
    drop(next);
    drop(crate::recorder_storage::acquire_writer_lease(&root.0).unwrap());
}

#[test]
fn actual_worker_initialization_unwind_releases_its_owned_lease() {
    use std::sync::{Arc, Mutex, mpsc};
    let root = Root::new();
    let settings = settings();
    let lease = crate::recorder_storage::acquire_writer_lease(&root.0).unwrap();
    let (capture_run_id, run_root) =
        crate::recorder_completion::allocate_capture_run(&root.0, &settings).unwrap();
    let retained_root = run_root.clone();
    let (sender, receiver) = mpsc::channel();
    let mut policy = settings.candidate().dataset_policy.clone();
    policy.segment_rows = usize::MAX; // Actual Vec capacity-overflow unwind.
    let context = crate::recorder_worker::RecorderWorkerContext {
        receiver,
        depth: Arc::new(AtomicU64::new(0)),
        status: Arc::new(Mutex::new(crate::recorder_status::WorkerStatus::new())),
        drops: Arc::new(AtomicU64::new(0)),
        loss_overflows: Arc::new(AtomicU64::new(0)),
        run_root,
        capture_run_id,
        writer_lease: lease,
        policy,
        settings_revision: settings.revision(),
        settings_fingerprint: settings.fingerprint(),
        instrument: settings.pair().as_str().to_owned(),
    };
    let worker = std::thread::spawn(move || crate::recorder_worker::run_recorder_worker(context));
    let failed = worker.join().is_err();
    drop(sender);
    assert!(
        failed,
        "real worker initialization must unwind on impossible capacity"
    );
    assert!(!root.0.join(".writer.lock").exists());
    assert!(
        retained_root
            .join(crate::capture_run::ACTIVE_CAPTURE_MARKER)
            .exists()
    );
    assert!(!retained_root.join("run.complete.json").exists());
    drop(crate::recorder_storage::acquire_writer_lease(&root.0).unwrap());
}

#[cfg(all(unix, target_pointer_width = "64"))]
#[test]
fn real_base_start_native_spawn_error_releases_acquired_authority() {
    use std::os::unix::fs::MetadataExt;
    let root = Root::new();
    // Set up an already completed base run, which must remain byte-identical.
    let settings = settings();
    let prior = crate::AsyncDatasetRecorder::start(settings.clone(), root.0.clone()).unwrap();
    let id = prior.status().capture_run_id;
    drop(prior);
    let completion = root.0.join(id).join("run.complete.json");
    let original = fs::read(&completion).unwrap();
    let guard = root.0.join(".writer.guard");
    let inode = fs::metadata(&guard).unwrap().ino();
    let result = crate::AsyncDatasetRecorder::start_with_test_stack(
        settings,
        root.0.clone(),
        (isize::MAX as usize) & !0xffff,
    );
    let error = match result {
        Err(error) => error,
        Ok(unexpected) => {
            drop(unexpected);
            panic!("platform accepted an impossible native stack");
        }
    };
    assert!(
        error.starts_with("cannot start dataset recorder:"),
        "must reach actual spawn, not setup: {error}"
    );
    assert!(!root.0.join(".writer.lock").exists());
    assert_eq!(fs::metadata(&guard).unwrap().ino(), inode);
    assert_eq!(fs::read(&completion).unwrap(), original);
    drop(crate::recorder_storage::acquire_writer_lease(&root.0).unwrap());
}

#[cfg(unix)]
#[test]
fn base_writer_subprocess_probe() {
    use crate::base_writer_lease::{Point, acquire_observed};
    use std::io::Read;
    let Some(root) = std::env::var_os("V2_BASE_LEASE_PROBE_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let phase = std::env::var("V2_BASE_LEASE_PROBE_PHASE").unwrap();
    if phase == "forked-reference" {
        forked_reference_reproduction(&root);
        return;
    }
    let expected = if phase == "empty" {
        Point::MarkerCreated
    } else {
        Point::PidSynced
    };
    let _lease = acquire_observed(&root, |point| {
        if point == expected {
            fs::write(root.join("ready"), std::process::id().to_string()).unwrap();
            std::io::stdin().read_exact(&mut [0_u8]).unwrap();
        }
        Ok(())
    })
    .unwrap();
}

#[cfg(unix)]
fn forked_reference_reproduction(root: &std::path::Path) {
    use crate::base_writer_lease::{Point, acquire_observed};
    use std::{
        io::Read,
        os::fd::{AsRawFd, FromRawFd},
    };
    struct ForkChild(libc::pid_t);
    impl Drop for ForkChild {
        fn drop(&mut self) {
            // SAFETY: this fixture's positive child PID only; always reap.
            unsafe {
                libc::kill(self.0, libc::SIGKILL);
                while libc::waitpid(self.0, std::ptr::null_mut(), 0) < 0
                    && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR)
                {
                }
            }
        }
    }
    fn pipe() -> [fs::File; 2] {
        let mut fds = [0; 2];
        // SAFETY: valid writable pair, then each fresh descriptor owned once.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        unsafe { [fs::File::from_raw_fd(fds[0]), fs::File::from_raw_fd(fds[1])] }
    }
    let mut ready = pipe();
    let control = pipe();
    // SAFETY: valid read-end descriptor; bound parent readiness observation.
    assert_eq!(
        unsafe { libc::fcntl(ready[0].as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) },
        0
    );
    let mut child = None;
    let acquiring_pid = std::process::id();
    let failed = acquire_observed(root, |point| {
        if point != Point::Guarded {
            return Ok(());
        }
        // This runs in its OWN exact-test subprocess, not the parallel parent.
        // After fork the child uses ONLY async-signal-safe libc calls/_exit;
        // it holds an inherited reference, never a logical writer operation.
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            unsafe {
                if libc::getpid() as u32 == acquiring_pid {
                    libc::_exit(3);
                }
                let mut byte = 0_u8;
                if libc::write(ready[1].as_raw_fd(), (&byte as *const u8).cast(), 1) != 1 {
                    libc::_exit(2);
                }
                libc::read(control[0].as_raw_fd(), (&mut byte as *mut u8).cast(), 1);
                libc::_exit(0);
            }
        }
        assert!(pid > 0, "fork fixture must create a real child");
        child = Some(ForkChild(pid));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match ready[0].read(&mut [0_u8]) {
                Ok(1) => break,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "fork readiness timed out"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                other => panic!("fork readiness failed: {other:?}"),
            }
        }
        Err("intentional pre-marker initialization failure".to_owned())
    });
    assert!(failed.is_err());
    let contender = crate::recorder_storage::acquire_writer_lease(root);
    let acquired = contender.is_ok();
    drop(contender);
    // Terminate/reap before the assertion even with the old failing protocol.
    drop(child);
    assert!(
        acquired,
        "a nonwriter fork reference must not retain failed-startup exclusion"
    );
}

#[cfg(unix)]
#[test]
fn inherited_nonwriter_reference_does_not_keep_failed_base_startup_locked() {
    let root = Root::new();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "base_writer_lease_spec::base_writer_subprocess_probe",
            "--nocapture",
        ])
        .env("V2_BASE_LEASE_PROBE_ROOT", &root.0)
        .env("V2_BASE_LEASE_PROBE_PHASE", "forked-reference")
        .status()
        .unwrap();
    assert!(
        status.success(),
        "isolated fork-reference reproduction must pass"
    );
}

#[cfg(unix)]
#[test]
fn actual_base_process_death_releases_native_lock_but_not_unknown_crash_markers() {
    use std::{
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };
    struct Reap(Child);
    impl Drop for Reap {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    for phase in ["empty", "initialized"] {
        let root = Root::new();
        let mut process = Reap(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "base_writer_lease_spec::base_writer_subprocess_probe",
                    "--nocapture",
                ])
                .env("V2_BASE_LEASE_PROBE_ROOT", &root.0)
                .env("V2_BASE_LEASE_PROBE_PHASE", phase)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while !root.0.join("ready").exists() {
            assert!(
                process.0.try_wait().unwrap().is_none(),
                "probe exited before phase"
            );
            assert!(Instant::now() < deadline, "probe phase timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        let marker = root.0.join(".writer.lock");
        let original = fs::read(&marker).unwrap();
        assert_eq!(original.is_empty(), phase == "empty");
        assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
        assert_eq!(fs::read(&marker).unwrap(), original);
        use std::os::fd::AsRawFd;
        let guard = fs::File::open(root.0.join(".writer.guard")).unwrap();
        // SAFETY: independent owned test descriptor and nonblocking probe.
        assert_ne!(
            unsafe { libc::flock(guard.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        drop(guard);
        process.0.kill().unwrap();
        assert!(!process.0.wait().unwrap().success());
        assert_eq!(
            fs::read(&marker).unwrap(),
            original,
            "forced exit cannot run lease Drop"
        );
        if phase == "empty" {
            assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
            assert_eq!(fs::read(&marker).unwrap(), original);
        } else {
            let recovered = crate::recorder_storage::acquire_writer_lease(&root.0).unwrap();
            assert_ne!(fs::read(&marker).unwrap(), original);
            assert!(crate::recorder_storage::acquire_writer_lease(&root.0).is_err());
            drop(recovered);
        }
    }
}

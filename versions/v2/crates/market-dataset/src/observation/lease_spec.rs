use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "v2-family-lease-{}-{}-{}",
            std::process::id(),
            super::timestamp_nanos(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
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
fn a_live_empty_create_new_marker_cannot_be_reclaimed_as_dead() {
    let root = Root::new();
    let marker = root.0.join(".writer.lock");
    // This is the real first filesystem phase of the legacy acquisition:
    // the creating writer still owns its open file and has not written a PID.
    let first_writer = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&marker)
        .unwrap();
    let contender = super::acquire_lease(&root.0);
    let refused = contender.is_err();
    drop(contender);
    assert_eq!(first_writer.metadata().unwrap().len(), 0);
    assert!(
        refused,
        "a live empty marker is not evidence of a dead writer"
    );
    assert_eq!(fs::read(&marker).unwrap(), b"");
}

#[cfg(unix)]
#[test]
fn actual_acquisition_phases_hold_exclusion_and_other_roots_progress() {
    use super::lease::{Point, acquire_observed};
    use std::os::unix::fs::MetadataExt;
    let root = Root::new();
    let unrelated = Root::new();
    let mut seen = Vec::new();
    let first = acquire_observed(&root.0, |point| {
        seen.push(point);
        assert!(super::acquire_lease(&root.0).is_err());
        drop(super::acquire_lease(&unrelated.0).unwrap());
        if point == Point::MarkerCreated {
            assert!(fs::read(root.0.join(".writer.lock")).unwrap().is_empty());
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        seen,
        [Point::Guarded, Point::MarkerCreated, Point::PidSynced]
    );
    let guard = root.0.join(".writer.guard");
    let inode = fs::metadata(&guard).unwrap().ino();
    assert!(super::acquire_lease(&root.0).is_err());
    drop(first);
    assert!(!root.0.join(".writer.lock").exists());
    let next = super::acquire_lease(&root.0).unwrap();
    assert_eq!(fs::metadata(&guard).unwrap().ino(), inode);
    assert!(super::acquire_lease(&root.0).is_err());
    drop(next);
    assert_eq!(fs::metadata(&guard).unwrap().ino(), inode);
}

#[cfg(unix)]
#[test]
fn competing_stale_recovery_cannot_replace_the_new_live_owner() {
    use super::lease::{Point, acquire_observed};
    let root = Root::new();
    let marker = root.0.join(".writer.lock");
    fs::write(&marker, u32::MAX.to_string()).unwrap();
    let prior = root.0.join("prior.obs");
    fs::write(&prior, b"immutable-prior-artifact").unwrap();
    let mut recovered = false;
    let first = acquire_observed(&root.0, |point| {
        if point == Point::StaleRead {
            recovered = true;
            let contender = acquire_observed(&root.0, |_| {
                panic!("competing stale contender must not pass native exclusion")
            });
            assert!(contender.is_err());
            assert_eq!(fs::read_to_string(&marker).unwrap(), u32::MAX.to_string());
        }
        Ok(())
    })
    .unwrap();
    assert!(recovered);
    let live = fs::read(&marker).unwrap();
    assert_eq!(
        String::from_utf8(live.clone()).unwrap().trim(),
        std::process::id().to_string()
    );
    assert!(super::acquire_lease(&root.0).is_err());
    assert_eq!(fs::read(&marker).unwrap(), live);
    let abandoned: Vec<_> = fs::read_dir(&root.0)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".writer.abandoned-")
        })
        .collect();
    assert_eq!(abandoned.len(), 1);
    assert_eq!(
        fs::read_to_string(abandoned[0].path()).unwrap(),
        u32::MAX.to_string()
    );
    assert_eq!(fs::read(&prior).unwrap(), b"immutable-prior-artifact");
    drop(first);
}

#[test]
fn invalid_and_live_markers_are_never_guessed_abandoned() {
    for bytes in [
        b"".as_slice(),
        b"not-a-pid",
        b"0",
        b"-1",
        &[b'9'; 80],
        &[255],
    ] {
        let root = Root::new();
        let marker = root.0.join(".writer.lock");
        fs::write(&marker, bytes).unwrap();
        assert!(super::acquire_lease(&root.0).is_err());
        assert_eq!(fs::read(&marker).unwrap(), bytes);
        assert!(!fs::read_dir(&root.0).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".writer.abandoned-")
        }));
    }
    let root = Root::new();
    let marker = root.0.join(".writer.lock");
    let live = std::process::id().to_string();
    fs::write(&marker, &live).unwrap();
    assert!(super::acquire_lease(&root.0).is_err());
    assert_eq!(fs::read_to_string(marker).unwrap(), live);
}

#[cfg(unix)]
#[test]
fn initialization_error_and_unwind_release_only_owned_markers() {
    use super::lease::{Point, acquire_observed};
    for point in [Point::Guarded, Point::MarkerCreated, Point::PidSynced] {
        for unwind in [false, true] {
            let root = Root::new();
            let result = std::panic::catch_unwind(|| {
                acquire_observed(&root.0, |at| {
                    if at != point {
                        return Ok(());
                    }
                    if unwind {
                        panic!("injected lease initialization unwind");
                    }
                    Err("injected lease initialization failure".to_owned())
                })
            });
            assert!(result.is_err() || result.is_ok_and(|value| value.is_err()));
            assert!(!root.0.join(".writer.lock").exists());
            drop(super::acquire_lease(&root.0).unwrap());
        }
    }
    let root = Root::new();
    fs::write(root.0.join(".writer.lock"), b"uncertain").unwrap();
    assert!(super::acquire_lease(&root.0).is_err());
    assert_eq!(fs::read(root.0.join(".writer.lock")).unwrap(), b"uncertain");
}

#[cfg(unix)]
#[test]
fn symlinks_and_nonregular_ownership_files_are_refused() {
    use std::os::unix::fs::symlink;
    for name in [".writer.guard", ".writer.lock"] {
        let root = Root::new();
        let target = root.0.join("unowned");
        fs::write(&target, u32::MAX.to_string()).unwrap();
        symlink(&target, root.0.join(name)).unwrap();
        assert!(super::acquire_lease(&root.0).is_err());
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
        assert!(super::acquire_lease(&root.0).is_err());
        assert!(root.0.join(name).is_dir());
    }
}

#[cfg(unix)]
#[test]
fn subprocess_family_lease_probe() {
    use super::lease::{Point, acquire_observed};
    use std::io::Read;
    let Some(root) = std::env::var_os("V2_FAMILY_LEASE_PROBE_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let phase = std::env::var("V2_FAMILY_LEASE_PROBE_PHASE").unwrap();
    if phase == "fork-guarded" || phase == "fork-owned" {
        fork_reference_probe(&root, &phase);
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
            // Only this explicit helper process waits; parent always kills and
            // reaps it, including assertion failure/timeout via its Drop guard.
            std::io::stdin().read_exact(&mut [0_u8]).unwrap();
        }
        Ok(())
    })
    .unwrap();
}

#[cfg(unix)]
fn fork_reference_probe(root: &std::path::Path, phase: &str) {
    use super::lease::{Point, acquire_observed};
    use std::{
        io::Read,
        os::fd::{AsRawFd, FromRawFd},
        time::{Duration, Instant},
    };
    struct ForkChild(Option<libc::pid_t>);
    impl ForkChild {
        fn reap(&mut self) -> bool {
            let Some(pid) = self.0 else {
                return true;
            };
            // SAFETY: this fixture's positive native child only. Always wait,
            // including kill errors, and never signal an already reaped PID.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
            loop {
                let waited = unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
                if waited == pid {
                    self.0 = None;
                    return true;
                }
                if waited < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR)
                {
                    continue;
                }
                if waited < 0
                    && std::io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)
                {
                    self.0 = None;
                }
                return false;
            }
        }
    }
    impl Drop for ForkChild {
        fn drop(&mut self) {
            let _ = self.reap();
        }
    }
    fn pipe() -> [fs::File; 2] {
        let mut descriptors = [0; 2];
        // SAFETY: fresh writable descriptor pair; take each ownership once.
        assert_eq!(unsafe { libc::pipe(descriptors.as_mut_ptr()) }, 0);
        unsafe {
            [
                fs::File::from_raw_fd(descriptors[0]),
                fs::File::from_raw_fd(descriptors[1]),
            ]
        }
    }
    let [mut ready_read, ready_write] = pipe();
    let [control_read, control_write] = pipe();
    let ready_fd = ready_read.as_raw_fd();
    let ready_writer_fd = ready_write.as_raw_fd();
    let control_fd = control_read.as_raw_fd();
    let control_writer_fd = control_write.as_raw_fd();
    let mut unused_ready = Some(ready_write);
    let mut unused_control = Some(control_read);
    // Keep the sole parent control writer until this probe ends; on abrupt
    // parent exit EOF stops the nonwriter child, which closed its own writer.
    let _control_write = control_write;
    assert_eq!(
        unsafe { libc::fcntl(ready_fd, libc::F_SETFL, libc::O_NONBLOCK) },
        0
    );
    let acquiring_pid = std::process::id();
    let fail = phase == "fork-guarded";
    let target = if fail {
        Point::Guarded
    } else {
        Point::PidSynced
    };
    let mut child = None;
    let mut held_refused = false;
    let result = acquire_observed(root, |point| {
        if point != target {
            return Ok(());
        }
        // Isolated exact-test process. After fork, ONLY async-signal-safe
        // libc operations and _exit, using descriptors/data prepared above.
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            unsafe {
                libc::close(ready_fd);
                libc::close(control_writer_fd);
                if libc::getpid() as u32 == acquiring_pid {
                    libc::_exit(3);
                }
                let mut byte = 0_u8;
                if libc::write(ready_writer_fd, (&byte as *const u8).cast(), 1) != 1 {
                    libc::_exit(2);
                }
                loop {
                    if libc::read(control_fd, (&mut byte as *mut u8).cast(), 1) >= 0 {
                        libc::_exit(0);
                    }
                }
            }
        }
        assert!(pid > 0, "fixture must create a real fork child");
        child = Some(ForkChild(Some(pid)));
        drop(unused_ready.take());
        drop(unused_control.take());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match ready_read.read(&mut [0_u8]) {
                Ok(1) => break,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "fork readiness timed out");
                    std::thread::sleep(Duration::from_millis(1));
                }
                other => panic!("fork readiness failed: {other:?}"),
            }
        }
        held_refused = super::acquire_lease(root).is_err();
        let independent = fs::File::open(root.join(".writer.guard")).unwrap();
        // SAFETY: independent test descriptor; check native exclusion as well
        // as marker refusal, which alone could be masked by a live PID.
        let result = unsafe { libc::flock(independent.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        let errno = (result == -1)
            .then(|| std::io::Error::last_os_error().raw_os_error())
            .flatten();
        held_refused &= result == -1
            && matches!(errno, Some(code) if code == libc::EWOULDBLOCK || code == libc::EAGAIN);
        drop(independent);
        if fail {
            Err("intentional pre-marker family failure".to_owned())
        } else {
            Ok(())
        }
    });
    let expected_result = if fail {
        result.is_err()
    } else {
        result.is_ok()
    };
    drop(result);
    let contender = super::acquire_lease(root);
    let acquired = contender.is_ok();
    drop(contender);
    let pid = child.as_ref().and_then(|child| child.0);
    let reaped = child.as_mut().is_some_and(ForkChild::reap);
    let verified = pid.is_some_and(|pid| {
        // SAFETY: verify no unreaped native child remains after the real wait.
        (unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) }) == -1
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)
    });
    drop(child);
    assert!(
        reaped && verified,
        "fork child must be natively reaped before assertions"
    );
    assert!(held_refused && expected_result);
    assert!(
        acquired,
        "a nonwriter inherited reference must not retain released family exclusion"
    );
    fs::write(root.join("fork-proof"), phase).unwrap();
}

#[cfg(unix)]
#[test]
fn inherited_nonwriter_reference_cannot_retain_released_family_authority() {
    use std::{
        process::{Child, Command},
        time::{Duration, Instant},
    };
    struct Probe(Option<Child>);
    impl Drop for Probe {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                let _ = child.kill();
                loop {
                    match child.wait() {
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                        _ => break,
                    }
                }
            }
        }
    }
    for phase in ["fork-guarded", "fork-owned"] {
        let root = Root::new();
        let mut process = Probe(Some(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "observation::lease_spec::subprocess_family_lease_probe",
                    "--nocapture",
                ])
                .env("V2_FAMILY_LEASE_PROBE_ROOT", &root.0)
                .env("V2_FAMILY_LEASE_PROBE_PHASE", phase)
                .spawn()
                .unwrap(),
        ));
        let deadline = Instant::now() + Duration::from_secs(20);
        let status = loop {
            if let Some(status) = process.0.as_mut().unwrap().try_wait().unwrap() {
                process.0.take();
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "family fork probe execution timed out"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(status.success(), "actual {phase} probe must succeed");
        assert_eq!(
            fs::read_to_string(root.0.join("fork-proof")).unwrap(),
            phase,
            "zero selected tests or missing completion proof cannot pass"
        );
    }
}

#[cfg(unix)]
#[test]
fn actual_process_exclusion_and_forced_exit_recovery_are_distinct() {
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
                    "observation::lease_spec::subprocess_family_lease_probe",
                    "--nocapture",
                ])
                .env("V2_FAMILY_LEASE_PROBE_ROOT", &root.0)
                .env("V2_FAMILY_LEASE_PROBE_PHASE", phase)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let ready = root.0.join("ready");
        while !ready.exists() {
            assert!(
                process.0.try_wait().unwrap().is_none(),
                "helper exited before ownership phase"
            );
            assert!(
                Instant::now() < deadline,
                "helper ownership phase timed out"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let marker = root.0.join(".writer.lock");
        let original = fs::read(&marker).unwrap();
        assert_eq!(original.is_empty(), phase == "empty");
        assert!(super::acquire_lease(&root.0).is_err());
        assert_eq!(fs::read(&marker).unwrap(), original);
        let guard = fs::File::open(root.0.join(".writer.guard")).unwrap();
        use std::os::fd::AsRawFd;
        // SAFETY: live independent test descriptor and nonblocking lock probe.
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
            "forced death did not run lease Drop"
        );
        if phase == "empty" {
            assert!(
                super::acquire_lease(&root.0).is_err(),
                "unknown crash ownership must fail closed"
            );
        } else {
            let recovered = super::acquire_lease(&root.0)
                .expect("kernel releases exclusion after actual process death");
            assert_ne!(fs::read(&marker).unwrap(), original);
            assert!(super::acquire_lease(&root.0).is_err());
            drop(recovered);
        }
    }
}

#[cfg(unix)]
#[test]
fn ordinary_and_rpi_native_workers_retain_lease_through_pre_run_gates() {
    use super::{BaseCaptureRunId, ObservationRecorderSet};
    use v2_market_observation::ObservationFamily;
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    struct Resume(super::RecorderTestGate);
    impl Drop for Resume {
        fn drop(&mut self) {
            self.0.release();
        }
    }
    let root = Root::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let base = BaseCaptureRunId::new("base-owned-lease").unwrap();
    let family = ObservationFamily::ExecutedTrade;
    let ordinary_root = ObservationRecorderSet::family_root(
        &root.0,
        settings.revision(),
        settings.fingerprint(),
        &base,
        family,
    );
    let (ordinary, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.0.clone(),
        settings.clone(),
        base.clone(),
        4,
        4,
        family,
    )
    .unwrap();
    let resume = Resume(gate);
    let refused = super::acquire_lease(&ordinary_root).is_err();
    drop(resume);
    let ordinary_closed = ordinary.close();
    assert!(refused);
    ordinary_closed.unwrap();
    drop(super::acquire_lease(&ordinary_root).unwrap());

    use super::rpi_depth::{RpiDepthRecorder, RpiDepthRecorderConfig};
    let rpi_root =
        RpiDepthRecorder::family_root(&root.0, settings.revision(), settings.fingerprint(), &base);
    let (rpi, gate) = RpiDepthRecorder::start_with_blocked_worker(
        root.0.clone(),
        settings,
        base,
        RpiDepthRecorderConfig {
            item_capacity: 2,
            byte_capacity: 4_096,
            segment_max_bytes: 2_048,
            retention_segments: 4,
            loss_lineage_capacity: 4,
        },
    )
    .unwrap();
    let resume = Resume(gate);
    let refused = super::acquire_lease(&rpi_root).is_err();
    drop(resume);
    let rpi_closed = rpi.close();
    assert!(refused);
    rpi_closed.unwrap();
    drop(super::acquire_lease(&rpi_root).unwrap());
}

#[cfg(all(unix, target_pointer_width = "64"))]
#[test]
fn actual_native_spawn_failure_drops_captured_write_authority() {
    let root = Root::new();
    let lease = super::acquire_lease(&root.0).unwrap();
    // Page-aligned, beyond the supported local address space. This exercises
    // a REAL native spawn failure without changing process limits or mocks.
    let impossible_stack = (isize::MAX as usize) & !0xffff;
    let result = std::thread::Builder::new()
        .stack_size(impossible_stack)
        .spawn(move || drop(lease));
    let failed = match result {
        Err(_) => true,
        Ok(worker) => {
            worker.join().unwrap();
            false
        }
    };
    assert!(
        failed,
        "platform unexpectedly accepted an impossible native stack"
    );
    assert!(!root.0.join(".writer.lock").exists());
    drop(super::acquire_lease(&root.0).unwrap());
}

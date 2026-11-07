use super::*;
use std::{
    fs,
    io::Read,
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const FIXTURE: &str = "observation::continuation::process_spec::partial_pipe_fixture";
const SCOPE_ENV: &str = "V2_CANDIDATE_PIPE_SCOPE";

struct OwnedChild {
    child: Child,
    reaped: bool,
}
impl OwnedChild {
    fn stop_and_wait(&mut self) -> Result<ExitStatus, String> {
        let _kill_attempt = self.child.kill();
        let result = self.child.wait().map_err(|e| e.to_string());
        self.reaped = result.is_ok();
        result
    }
    fn wait_bounded(&mut self) -> Result<ExitStatus, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.reaped = true;
                    return Ok(status);
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(1))
                }
                observed => {
                    let cleanup = self.stop_and_wait();
                    return Err(format!(
                        "candidate child wait failed: {observed:?}; cleanup={cleanup:?}"
                    ));
                }
            }
        }
    }
}
impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !self.reaped {
            let _cleanup_attempt = self.stop_and_wait();
        }
    }
}
fn read_bounded(path: &std::path::Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn actual_partial_io_is_sticky_and_drop_closes_its_last_pipe_writer() {
    let (root, _settings, _scope) = super::spec::fixture(0);
    let log = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("child.output"))
        .unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", FIXTURE, "--test-threads=1"])
        .env(SCOPE_ENV, &root)
        .stdout(Stdio::from(log.try_clone().unwrap()))
        .stderr(Stdio::from(log))
        .spawn()
        .expect("spawn exact isolated candidate pipe fixture");
    // No fallible bookkeeping between successful spawn and retained ownership.
    let mut owned = OwnedChild {
        child,
        reaped: false,
    };
    let pid = owned.child.id();
    let outcome = owned.wait_bounded();
    assert!(
        owned.reaped,
        "candidate child not reaped; proof={}",
        root.display()
    );
    let output = read_bounded(&root.join("child.output"), 16385).unwrap();
    assert!(
        output.len() <= 16384,
        "candidate child diagnostic output exceeds bound; proof={}",
        root.display()
    );
    let diagnostic = String::from_utf8_lossy(&output);
    let status = outcome
        .unwrap_or_else(|reason| panic!("{reason}; proof={}; output={diagnostic}", root.display()));
    assert!(
        status.success(),
        "candidate fixture exit={status}; proof={}; output={diagnostic}",
        root.display()
    );
    for (name, phase) in [("STARTED", "started"), ("COMPLETE", "complete")] {
        let expected = format!("{pid}:{phase}");
        let actual = read_bounded(&root.join(name), expected.len() as u64 + 1);
        assert!(
            actual.is_ok_and(|bytes| bytes == expected.as_bytes()),
            "candidate exact-child {phase} proof mismatch; PID={pid}; reaped={}; exit={status}; proof={}; output={diagnostic}",
            owned.reaped,
            root.display()
        );
    }
    for name in ["child.output", "STARTED", "COMPLETE"] {
        fs::remove_file(root.join(name)).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "internal exact owned subprocess fixture"]
fn partial_pipe_fixture() {
    use std::io::Write;
    let root = std::path::PathBuf::from(
        std::env::var_os(SCOPE_ENV).expect("owned candidate fixture scope"),
    );
    let mark = |name: &str, phase: &str| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(name))
            .unwrap()
            .write_all(format!("{}:{phase}", std::process::id()).as_bytes())
            .unwrap();
    };
    mark("STARTED", "started");
    partial_pipe_assertions();
    mark("COMPLETE", "complete");
}

fn partial_pipe_assertions() {
    use std::{
        io::{Read, Write},
        os::fd::FromRawFd,
    };
    let mut fds = [-1; 2];
    // Each descriptor is transferred once into File ownership, with no helper thread.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let mut input = unsafe { fs::File::from_raw_fd(fds[0]) };
    let mut output = unsafe { fs::File::from_raw_fd(fds[1]) };
    for fd in fds {
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) },
            0
        );
    }
    let block = [0x7c; 4096];
    let mut filled = 0;
    loop {
        match output.write(&block) {
            Ok(n) => {
                assert!(n > 0);
                filled += n;
                assert!(filled <= 1024 * 1024);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => panic!("pipe preload failed: {e}"),
        }
    }
    let mut discard = [0; 4096];
    input.read_exact(&mut discard).unwrap();
    let (root, settings, scope) = super::spec::fixture(0);
    let mut writer = CandidateWriter::open(&root, settings, scope).unwrap();
    drop(writer.replace_file_for_test(output));
    assert!(
        writer
            .append_state(CandidateFrameKind::OpenInterestState, &[9; 16330])
            .is_err()
    );
    let mut observed = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        match input.read(&mut chunk) {
            Ok(0) => panic!("writer closed before its owner dropped"),
            Ok(n) => observed.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => panic!("pipe read failed: {e}"),
        }
    }
    let partial = observed.len() - (filled - 4096);
    assert!(
        partial > 0 && partial < MAX_FRAME,
        "actual partial bytes={partial}"
    );
    assert!(writer.finish_candidate().is_err());
    assert!(
        writer
            .append_state(CandidateFrameKind::OpenInterestState, &[1])
            .is_err()
    );
    drop(writer);
    assert_eq!(
        input.read(&mut chunk).unwrap(),
        0,
        "EOF requires actual last write-handle closure"
    );
    drop(input);
    fs::remove_dir_all(root).unwrap();
}

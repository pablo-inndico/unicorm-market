//! Test-process ownership only; never production runtime recovery.

use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const CHILD: &str = "V2_LOAD_PROCESS_CHILD";
const PROOF: &str = "V2_LOAD_PROCESS_PROOF";
const PROBE: &str = "V2_LOAD_PROCESS_PROBE";
const PROBE_NAME: &str = "observation_pipeline_spec::load_process_spec::process_probe_fixture";

struct OwnedChild {
    child: Child,
    reaped: bool,
}

impl OwnedChild {
    fn spawn(command: &mut Command) -> io::Result<Self> {
        Ok(Self {
            child: command.spawn()?,
            reaped: false,
        })
    }

    fn wait(&mut self, timeout: Duration) -> io::Result<ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() >= deadline {
                self.terminate_and_reap();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "load child execution deadline exceeded",
                ));
            }
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.reaped = true;
                    return Ok(status);
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(error) => {
                    self.terminate_and_reap();
                    return Err(error);
                }
            }
        }
    }

    fn terminate_and_reap(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            // Always attempt wait, even after kill failed. Never panic in Drop.
            self.reaped = self.child.wait().is_ok();
        }
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        self.terminate_and_reap();
    }
}

struct ExecutionProof {
    root: PathBuf,
    test_name: String,
}

impl ExecutionProof {
    fn new(test_name: &str) -> io::Result<Self> {
        let root = super::unique_root("load-execution-proof");
        fs::create_dir(&root)?;
        Ok(Self {
            root,
            test_name: test_name.to_owned(),
        })
    }

    fn validate(&self) -> io::Result<()> {
        for name in ["STARTED", "COMPLETED"] {
            let path = self.root.join(name);
            if !fs::symlink_metadata(&path)?.file_type().is_file() {
                return Err(io::Error::other("execution proof must be a regular file"));
            }
            let mut bytes = Vec::with_capacity(self.test_name.len() + 1);
            fs::File::open(path)?
                .take(self.test_name.len() as u64 + 1)
                .read_to_end(&mut bytes)?;
            if bytes != self.test_name.as_bytes() {
                return Err(io::Error::other(
                    "load execution proof has wrong identity or excess bytes",
                ));
            }
        }
        Ok(())
    }

    fn mark(&self, name: &str) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.root.join(name))?
            .write_all(self.test_name.as_bytes())
    }

    fn remove_success(&self) -> io::Result<()> {
        fs::remove_file(self.root.join("STARTED"))?;
        fs::remove_file(self.root.join("COMPLETED"))?;
        fs::remove_dir(&self.root)
    }
}

pub(super) struct ChildExecution(ExecutionProof);

impl ChildExecution {
    fn begin(test_name: &str) -> io::Result<Self> {
        let root = std::env::var_os(PROOF)
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("missing child execution proof directory"))?;
        let proof = ExecutionProof {
            root,
            test_name: test_name.to_owned(),
        };
        proof.mark("STARTED")?;
        Ok(Self(proof))
    }

    pub fn complete(self) -> io::Result<()> {
        self.0.mark("COMPLETED")
    }
}

/// None means the supervised exact child completed; Some executes the inner
/// test once. The 90s limit covers execution, then termination/reaping follows.
pub(super) fn enter(test_name: &str) -> io::Result<Option<ChildExecution>> {
    if std::env::var(CHILD).as_deref() == Ok("1") {
        return ChildExecution::begin(test_name).map(Some);
    }
    run_exact(test_name, Duration::from_secs(90), None)?;
    Ok(None)
}

fn command(proof: &ExecutionProof, probe: Option<&str>) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["--ignored", "--exact", &proof.test_name, "--nocapture"])
        .env(CHILD, "1")
        .env(PROOF, &proof.root)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if let Some(mode) = probe {
        command.env(PROBE, mode);
    }
    Ok(command)
}

fn run_exact(test_name: &str, timeout: Duration, probe: Option<&str>) -> io::Result<()> {
    let proof = ExecutionProof::new(test_name)?;
    let result = (|| {
        let mut child = OwnedChild::spawn(&mut command(&proof, probe)?)?;
        let status = child.wait(timeout)?;
        if !status.success() {
            return Err(io::Error::other(format!("load child rejected: {status}")));
        }
        proof.validate()?;
        proof.remove_success()
    })();
    result.map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("{error}; execution proof: {}", proof.root.display()),
        )
    })
}

#[test]
fn zero_selected_tests_cannot_be_accepted_as_successful_execution() {
    let proof = ExecutionProof::new("missing-exact-test").unwrap();
    let rejected = proof.validate().is_err();
    fs::remove_dir(&proof.root).unwrap();
    assert!(
        rejected,
        "a successful child exit with no execution proof must fail"
    );
}

#[test]
fn execution_proof_requires_matching_start_and_explicit_completion() {
    let proof = ExecutionProof::new("expected-exact-test").unwrap();
    proof.mark("STARTED").unwrap();
    assert!(proof.validate().is_err());
    fs::write(proof.root.join("COMPLETED"), b"wrong-test").unwrap();
    assert!(proof.validate().is_err());
    fs::write(proof.root.join("COMPLETED"), vec![b'x'; 1_024]).unwrap();
    assert!(proof.validate().is_err());
    fs::remove_file(proof.root.join("COMPLETED")).unwrap();
    proof.mark("COMPLETED").unwrap();
    proof.validate().unwrap();
    assert!(
        proof.mark("STARTED").is_err(),
        "duplicate execution must not overwrite proof"
    );
    proof.remove_success().unwrap();
}

#[test]
#[ignore = "only executed by the owned child-process fixture"]
fn process_probe_fixture() {
    let mode = std::env::var(PROBE).expect("fixture mode");
    if mode == "no-proof" {
        return;
    }
    let execution = ChildExecution::begin(PROBE_NAME).unwrap();
    match mode.as_str() {
        "success" => execution.complete().unwrap(),
        "panic" => {
            super::MEASURE_LOAD_ALLOCATIONS.store(true, std::sync::atomic::Ordering::Release);
            std::thread::spawn(|| {
                loop {
                    std::thread::park();
                }
            });
            panic!("intentional child failure with live worker and dirty allocator flag");
        }
        "exit" => std::process::exit(23),
        "hang" => loop {
            std::thread::park();
        },
        _ => panic!("unknown fixture mode"),
    }
}

#[test]
fn actual_success_nonzero_panic_and_missing_proof_are_not_conflated() {
    use std::sync::atomic::Ordering;
    let before = super::MEASURE_LOAD_ALLOCATIONS.load(Ordering::Acquire);
    for mode in ["success", "panic", "exit", "no-proof"] {
        let result = run_exact(PROBE_NAME, Duration::from_secs(5), Some(mode));
        assert_eq!(result.is_ok(), mode == "success", "mode={mode}: {result:?}");
        assert_eq!(
            super::MEASURE_LOAD_ALLOCATIONS.load(Ordering::Acquire),
            before
        );
    }
    assert!(run_exact("zero-match-exact-test", Duration::from_secs(5), None).is_err());
}

fn assert_reaped(pid: u32) {
    let mut status = 0;
    // SAFETY: probe this fixture's known child PID only; no signal is sent.
    assert_eq!(
        unsafe { libc::waitpid(pid as i32, &mut status, libc::WNOHANG) },
        -1
    );
    assert_eq!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::ECHILD)
    );
}

#[test]
fn timeout_kills_and_actually_reaps_the_owned_child() {
    let proof = ExecutionProof::new(PROBE_NAME).unwrap();
    let mut child = OwnedChild::spawn(&mut command(&proof, Some("hang")).unwrap()).unwrap();
    let pid = child.child.id();
    let error = child.wait(Duration::from_millis(20)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(child.reaped);
    assert_reaped(pid);
}

#[test]
fn parent_unwind_kills_and_actually_reaps_the_owned_child() {
    let proof = ExecutionProof::new(PROBE_NAME).unwrap();
    let child = OwnedChild::spawn(&mut command(&proof, Some("hang")).unwrap()).unwrap();
    let pid = child.child.id();
    assert!(
        std::panic::catch_unwind(move || {
            let _owned = child;
            panic!("intentional parent unwind");
        })
        .is_err()
    );
    assert_reaped(pid);
}

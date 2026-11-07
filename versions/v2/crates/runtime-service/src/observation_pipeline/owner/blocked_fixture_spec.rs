//! Owned-process TEST controls; unknown cleanup never becomes a healthy receipt.
use super::{fixture, publish_trade, shutdown};
use crate::observation_pipeline::owner::state::OwnerPoint;
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

const NORMAL_CHILD: &str =
    "observation_pipeline::owner::shutdown_spec::blocked_fixture_spec::normal_blocked_owner_child";
const FAILURE_CHILD: &str =
    "observation_pipeline::owner::shutdown_spec::blocked_fixture_spec::before_b_failure_child";

pub(super) fn normal_wrapper() {
    crate::observation_pipeline_spec::diagnostic_unit_child(NORMAL_CHILD, || {
        panic!("parent must not execute blocked-owner workload")
    });
}
#[test]
#[ignore = "only executed by its owned exact fixture wrapper"]
fn normal_blocked_owner_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(NORMAL_CHILD, || run(Mode::Normal));
}
#[test]
fn before_b_failure_retains_actual_a_join_and_original_panic() {
    crate::observation_pipeline_spec::diagnostic_unit_child(FAILURE_CHILD, || {
        panic!("parent must not execute failed-setup workload")
    });
}
#[test]
#[ignore = "only executed by its owned exact failure wrapper"]
fn before_b_failure_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(FAILURE_CHILD, || run(Mode::BeforeB));
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Normal,
    BeforeB,
}
struct BeforeBFailure(Arc<()>);
struct Primary {
    entered: mpsc::SyncSender<()>,
    release: mpsc::Receiver<()>,
}
impl Drop for Primary {
    fn drop(&mut self) {
        let _ = self.entered.try_send(());
        let _ = self.release.recv();
    }
}
struct Release(Option<mpsc::SyncSender<()>>);
impl Release {
    fn release(&mut self) {
        if let Some(send) = self.0.take() {
            let _ = send.try_send(());
        }
    }
}
impl Drop for Release {
    fn drop(&mut self) {
        self.release();
    }
}
#[derive(Debug)]
struct Observed {
    entered: bool,
    admission_closed: bool,
    run_stopped: bool,
    prematurely_finished: bool,
}
fn panic_description(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("opaque original panic retained")
}
fn run(mode: Mode) {
    let (entered, wait_entered) = mpsc::sync_channel(1);
    let (release, wait_release) = mpsc::sync_channel(1);
    let mut release = Release(Some(release));
    let (mut a, _audit_a, root_a) = fixture("owner-blocked-drop", false);
    publish_trade(&a, 1);
    let ingress = a.ingress.clone();
    let running = a.running.clone();
    let actor = std::thread::spawn(move || {
        let mut payload = Some(Primary {
            entered,
            release: wait_release,
        });
        a.drive(&mut |point| {
            if point == OwnerPoint::BeforeOrdinary {
                std::panic::panic_any(payload.take().unwrap());
            }
        });
        (a.supervisor.is_finished(), a.failures.finish())
    });
    // Actual handle, release, failure and any returned B outlive the proof catch.
    let mut observed = None;
    let mut b = None;
    let marker = Arc::new(());
    let proof = catch_unwind(AssertUnwindSafe(|| {
        let entered = wait_entered.recv_timeout(Duration::from_secs(2));
        observed = Some(Observed {
            entered: entered.is_ok(),
            admission_closed: ingress.is_closed(),
            run_stopped: !running.load(Ordering::Acquire),
            prematurely_finished: actor.is_finished(),
        });
        if matches!(mode, Mode::BeforeB) {
            std::panic::panic_any(BeforeBFailure(marker.clone()));
        }
        b = Some(fixture("owner-independent-b", false));
        let (owner, _, _) = b.as_mut().unwrap();
        owner.running.store(false, Ordering::Release);
        owner.drive(&mut |_| {});
        owner.supervisor.is_finished() && owner.child_result.as_ref().is_some_and(Result::is_ok)
    }));
    release.release();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !actor.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_micros(1_000));
    }
    if !actor.is_finished() {
        eprintln!(
            "BLOCKED_FIXTURE cleanup=UNCONFIRMED mode={mode:?} original={:?} root_a={} b_returned={}; actual handle retained for owned-process protection",
            proof.as_ref().err().map(|p| panic_description(p.as_ref())),
            root_a.display(),
            b.is_some()
        );
        loop {
            std::hint::black_box((&actor, &proof, &b));
            std::thread::park();
        }
    }
    let a_outcome = actor.join(); // Only actual join yields a usable outcome.
    let b_cleanup = catch_unwind(AssertUnwindSafe(|| {
        b.as_mut().map(|(owner, _, _)| {
            if !owner.supervisor.is_finished() {
                owner.running.store(false, Ordering::Release);
                shutdown(owner);
            }
            (
                owner.supervisor.is_finished(),
                std::mem::take(&mut owner.failures).finish(),
            )
        })
    }));
    let b_cleanup = match b_cleanup {
        Ok(result) => result,
        Err(cleanup) => {
            eprintln!(
                "BLOCKED_FIXTURE cleanup=UNCONFIRMED mode={mode:?} original={:?} cleanup_failure={} root_a={}",
                proof.as_ref().err().map(|p| panic_description(p.as_ref())),
                panic_description(cleanup.as_ref()),
                root_a.display()
            );
            loop {
                std::hint::black_box((&a_outcome, &proof, &b, &cleanup));
                std::thread::park();
            }
        }
    };
    let (child_joined, result) = match a_outcome {
        Ok(outcome) => outcome,
        Err(payload) => {
            eprintln!(
                "BLOCKED_FIXTURE cleanup=UNCONFIRMED mode={mode:?} original={:?} a_thread_failure={} root_a={}",
                proof.as_ref().err().map(|p| panic_description(p.as_ref())),
                panic_description(payload.as_ref()),
                root_a.display()
            );
            loop {
                std::hint::black_box((&payload, &proof, &b));
                std::thread::park();
            }
        }
    };
    eprintln!(
        "BLOCKED_FIXTURE mode={mode:?} actual_a_joined=true a_child_joined={child_joined} observed={observed:?} b_returned={} b_cleanup={b_cleanup:?} original_failure={} root_a={} root_b={:?}",
        b.is_some(),
        proof.is_err(),
        root_a.display(),
        b.as_ref().map(|(_, _, root)| root)
    );
    // Original failure identity is returned/resumed only AFTER cleanup above.
    match (mode, proof) {
        (Mode::Normal, Err(payload)) => std::panic::resume_unwind(payload),
        (Mode::Normal, Ok(independent_joined)) => {
            assert!(independent_joined && child_joined);
            let (joined, b_result) = b_cleanup.expect("normal B was not returned");
            assert!(joined);
            b_result.unwrap();
        }
        (Mode::BeforeB, Err(payload)) => {
            assert!(
                payload
                    .downcast_ref::<BeforeBFailure>()
                    .is_some_and(|p| Arc::ptr_eq(&p.0, &marker)),
                "original before-B panic identity was replaced"
            );
            assert!(b.is_none() && b_cleanup.is_none());
            assert!(
                child_joined,
                "actual A child did not join after original setup failure"
            );
        }
        (Mode::BeforeB, Ok(_)) => panic!("before-B failure was swallowed"),
    }
    let observed = observed.expect("original blocked-disposal observation absent");
    assert!(observed.entered);
    assert!(observed.admission_closed && observed.run_stopped && !observed.prematurely_finished);
    assert!(result.unwrap_err().contains("owner loop panicked"));
    std::fs::remove_dir_all(root_a).unwrap();
    if let Some((_, _, root_b)) = b {
        std::fs::remove_dir_all(root_b).unwrap();
    }
}

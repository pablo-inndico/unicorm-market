use super::fixtures::Fixture;
use super::*;
use crate::observation_pipeline::owner::continuation::control_spec::{
    Fixture as ParentFixture, with_owner,
};

type Base = Arc<std::sync::RwLock<DatasetRecorderStatus>>;

#[cfg(unix)]
const MAXIMUM_CHILD: &str =
    "observation_pipeline::continuation_export::native_spec::maximum_regular_file_export_child";
#[test]
#[cfg(unix)]
fn maximum_regular_file_export_uses_owned_exact_native_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(MAXIMUM_CHILD, || {
        panic!("parent wrapper must not execute child workload")
    });
}
#[test]
#[cfg(unix)]
#[ignore = "only executed by the owned exact functional wrapper"]
fn maximum_regular_file_export_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(
        MAXIMUM_CHILD,
        super::native_fixture::run_maximum,
    );
}
fn component_session(
    fixture: &mut ParentFixture,
) -> (Box<session::Session>, Arc<Control>, Base, Arc<AtomicBool>) {
    fixture.apply(0, 1);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    let capture = fixture.capture();
    let (control, base, intent) = spec::component_control(
        fixture.settings().clone(),
        &fixture.capture_id(),
        fixture.running(),
    );
    let queued = Queued {
        intent,
        capture: Some(Box::new(capture)),
        panic: None,
        parent: fixture.running(),
        deadline,
    };
    let child = control.child.get().expect("bound component child").clone();
    (session::Session::new(queued), control, base, child)
}

#[test]
fn original_context_rejection_records_first_guard_and_only_evaluated_operands() {
    for (case, expected) in [
        "deadline",
        "parent-running",
        "child-running",
        "control-live",
        "cancel-authority",
        "child-capture",
        "settings",
    ]
    .into_iter()
    .enumerate()
    {
        let mut evidence = None;
        with_owner("original-context-rejection", |fixture| {
            let (mut session, control, _base, child) = component_session(fixture);
            assert!(control.rejection.enable());
            let capture = fixture.capture_id();
            let mut current = Some(&capture);
            let serial = session.intent.serial;
            match case {
                0 => session.deadline = Instant::now() - std::time::Duration::from_secs(1),
                1 => session.parent = Arc::new(AtomicBool::new(false)),
                2 => child.store(false, Ordering::Release),
                3 => control.stop(),
                4 => control.cancel(),
                5 => current = None,
                _ => {
                    session.intent = Arc::new(Intent {
                        serial,
                        capture: session.intent.capture.clone(),
                        settings: Arc::new((*session.intent.settings).clone()),
                    })
                }
            }
            let deadline = session.deadline;
            let result = session.valid(&control, current, &child);
            let first = control.rejection.snapshot();
            // A later rejection and generation change must not rewrite evidence.
            control.cancel();
            session.deadline = Instant::now() - std::time::Duration::from_secs(1);
            let _ = session.valid(&control, current, &child);
            let retained = control.rejection.snapshot();
            drop(session);
            let released = control.released(serial);
            evidence = Some((result, first, retained, deadline, serial, released));
        }); // Actual ordinary-child cleanup precedes all proof assertions below.
        let (result, first, retained, deadline, serial, released) = evidence.unwrap();
        assert_eq!(result, Err("export cancelled, expired or superseded"));
        let record = first
            .unwrap()
            .expect("original context guard was not recorded");
        assert_eq!(record.guard, expected);
        assert_eq!(record.serial, serial);
        assert_eq!(record.deadline, deadline);
        assert_eq!(record.checked_at >= deadline, case == 0);
        let cancellation = match case {
            0..=3 => None,
            4 => Some((true, Some(serial + 1))),
            _ => Some((true, Some(serial))),
        };
        assert_eq!(record.cancellation, cancellation, "case={case}");
        assert_eq!(
            retained,
            Ok(Some(record)),
            "later state replaced original evidence"
        );
        assert!(released);
    }
}

#[test]
fn original_context_rejection_stays_unarmed_in_ordinary_component_sessions() {
    let mut evidence = None;
    with_owner("unarmed-context-rejection", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        session.deadline = Instant::now() - std::time::Duration::from_secs(1);
        let result = session.valid(&control, Some(&fixture.capture_id()), &child);
        let snapshot = control.rejection.snapshot();
        let serial = session.intent.serial;
        drop(session);
        let released = control.released(serial);
        evidence = Some((result, snapshot, released));
    });
    let (result, snapshot, released) = evidence.unwrap();
    assert!(result.is_err() && snapshot.is_err() && released);
}

fn complete_data(
    fixture: &ParentFixture,
    session: &mut session::Session,
    control: &Control,
    child: &AtomicBool,
) {
    let current = fixture.capture_id();
    let mut complete = false;
    for _ in 0..16 {
        if session
            .step(control, fixture.root(), Some(&current), child)
            .unwrap()
        {
            complete = true;
            break;
        }
    }
    assert!(
        complete,
        "actual File/session did not reach end within its bounded phases"
    );
}

#[test]
fn incomplete_real_capture_is_rejected_without_panicking_at_data_seal() {
    with_owner("seal-incomplete", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        let current = fixture.capture_id();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            session.close_data(&control, Some(&current), &child)
        }));
        let serial = session.intent.serial;
        drop(session);
        control.released(serial);
        assert!(
            result.is_ok(),
            "an unfinished real capture panicked instead of rejecting sealing"
        );
        assert!(
            result.unwrap().is_err(),
            "an unfinished capture acquired sealed-data metadata"
        );
    });
}

#[test]
fn incomplete_seal_keeps_open_file_owned_and_latches_it_invalid_before_return() {
    with_owner("seal-partial-file", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        let current = fixture.capture_id();
        assert!(
            !session
                .step(&control, fixture.root(), Some(&current), &child)
                .unwrap()
        );
        let path = session.writer.as_ref().unwrap().path().to_owned();
        let before = std::fs::read(&path).unwrap();
        assert!(
            session
                .close_data(&control, Some(&current), &child)
                .is_err()
        );
        assert!(
            session.writer.is_some(),
            "incomplete guard closed the owned File before rejection"
        );
        assert!(session.writer.as_mut().unwrap().finish_candidate().is_err());
        assert_eq!(
            std::fs::read(path).unwrap(),
            before,
            "incomplete seal performed I/O"
        );
        let serial = session.intent.serial;
        drop(session);
        control.released(serial);
    });
}

#[test]
fn stopped_actual_child_flag_rejects_post_teardown_publication() {
    with_owner("seal-child-stop", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        complete_data(fixture, &mut session, &control, &child);
        let current = fixture.capture_id();
        let completed = session
            .close_data(&control, Some(&current), &child)
            .unwrap()
            .unwrap();
        drop(session); // Actual File/cursor/prefix/session teardown, not an end-byte flag.
        child.store(false, Ordering::Release);
        let result = control.commit(&completed, Some(&current), &child);
        let state = control.status().unwrap();
        control.released(completed.serial);
        assert!(
            matches!(result, status::Commit::Rejected),
            "stopped child published a real sealed File candidate"
        );
        assert_ne!(
            state.phase,
            Phase::Complete,
            "rejected stopped-child publication advertised Complete"
        );
    });
}

#[test]
fn child_liveness_published_file_status_disappears_when_bound_flag_stops() {
    with_owner("published-child-stop", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        complete_data(fixture, &mut session, &control, &child);
        let current = fixture.capture_id();
        let completed = session
            .close_data(&control, Some(&current), &child)
            .unwrap()
            .unwrap();
        drop(session);
        assert!(matches!(
            control.commit(&completed, Some(&current), &child),
            status::Commit::Published
        ));
        assert_eq!(control.status().unwrap().phase, Phase::Complete);
        let generation = control.cancel.generation();
        let before = std::fs::read(completed.path.as_ref()).unwrap();
        child.store(false, Ordering::Release);
        let advertised = control.status();
        control.released(completed.serial);
        assert_eq!(
            control.cancel.generation(),
            generation,
            "test did not isolate bound child stop"
        );
        assert!(
            advertised.is_none(),
            "stopped bound child still advertises current Complete status"
        );
        assert_eq!(std::fs::read(completed.path.as_ref()).unwrap(), before);
    });
}

#[test]
fn reset_after_end_and_during_deferred_close_prevents_data_sealing() {
    for defer_close in [false, true] {
        with_owner("seal-reset-before", |fixture| {
            let (mut session, control, base, child) = component_session(fixture);
            complete_data(fixture, &mut session, &control, &child);
            let current = fixture.capture_id();
            if defer_close {
                let held = base.write().unwrap();
                assert!(
                    session
                        .close_data(&control, Some(&current), &child)
                        .unwrap()
                        .is_none()
                );
                assert!(
                    session.writer.is_none(),
                    "File was not actually closed before context deferral"
                );
                drop(held);
            }
            fixture.apply(1, 2); // Actual RPI backing reset through a source-generation transition.
            assert_eq!(fixture.capture().as_ref().rpi.generation, 1);
            assert!(
                session
                    .close_data(&control, Some(&current), &child)
                    .is_err(),
                "a reset original cursor acquired sealed metadata after end/close"
            );
            assert_ne!(control.status().unwrap().phase, Phase::Complete);
            let serial = session.intent.serial;
            drop(session);
            control.released(serial);
        });
    }
}

#[test]
fn reset_after_real_data_seal_preserves_historical_file_and_advancing_parent() {
    with_owner("seal-reset-after", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        complete_data(fixture, &mut session, &control, &child);
        let current = fixture.capture_id();
        let completed = session
            .close_data(&control, Some(&current), &child)
            .unwrap()
            .unwrap();
        drop(session);
        let before = std::fs::read(completed.path.as_ref()).unwrap();
        fixture.apply(1, 2);
        let later = fixture.capture();
        assert_eq!(later.as_ref().rpi.generation, 1);
        assert!(later.as_ref().fence.ordinal() > completed.summary.scope.fence.ordinal());
        drop(later);
        assert!(matches!(
            control.commit(&completed, Some(&current), &child),
            status::Commit::Published
        ));
        assert_eq!(
            control.status().unwrap().fence,
            Some(completed.summary.scope.fence)
        );
        assert_eq!(std::fs::read(completed.path.as_ref()).unwrap(), before);
        let checked = v2_market_dataset::continuation::inspect_candidate_framing(
            completed.path.as_ref(),
            fixture.settings().clone(),
            &completed.summary.scope,
        )
        .unwrap();
        assert_eq!(checked, completed.summary);
        control.released(completed.serial);
    });
}

#[test]
fn sealed_data_never_overrides_cancel_parent_stop_or_scope_authority() {
    for action in 0..5 {
        with_owner("seal-request-authority", |fixture| {
            let (mut session, control, base, child) = component_session(fixture);
            complete_data(fixture, &mut session, &control, &child);
            let mut current = fixture.capture_id();
            let mut completed = session
                .close_data(&control, Some(&current), &child)
                .unwrap()
                .unwrap();
            drop(session);
            match action {
                0 => {
                    let held = control.state.lock().unwrap();
                    control.cancel();
                    drop(held);
                }
                1 => fixture.running().store(false, Ordering::Release),
                2 => base.write().unwrap().capture_run_id = "later-base".into(),
                3 => current = BaseCaptureRunId::new("wrong-child-capture").unwrap(),
                _ => completed.summary.settings = Arc::new((*completed.summary.settings).clone()),
            }
            assert!(
                matches!(
                    control.commit(&completed, Some(&current), &child),
                    status::Commit::Rejected
                ),
                "action={action}"
            );
            assert_ne!(
                control.status().unwrap().phase,
                Phase::Complete,
                "action={action}"
            );
            control.released(completed.serial);
        });
    }
}

#[test]
fn sealed_file_with_contended_base_defers_without_refreshing_or_reacquiring_cursor() {
    with_owner("seal-publish-contention", |fixture| {
        let (mut session, control, base, child) = component_session(fixture);
        complete_data(fixture, &mut session, &control, &child);
        let current = fixture.capture_id();
        let completed = session
            .close_data(&control, Some(&current), &child)
            .unwrap()
            .unwrap();
        drop(session);
        let deadline = completed.deadline;
        let held = base.write().unwrap();
        assert!(matches!(
            control.commit(&completed, Some(&current), &child),
            status::Commit::Deferred
        ));
        assert_ne!(control.status().unwrap().phase, Phase::Complete);
        drop(held);
        fixture.apply(1, 2);
        assert!(matches!(
            control.commit(&completed, Some(&current), &child),
            status::Commit::Published
        ));
        assert_eq!(completed.deadline, deadline);
        control.released(completed.serial);
    });
}

#[test]
fn sealed_metadata_keeps_original_deadline_after_actual_session_drop() {
    with_owner("seal-publish-expiry", |fixture| {
        let (mut session, control, _base, child) = component_session(fixture);
        complete_data(fixture, &mut session, &control, &child);
        let current = fixture.capture_id();
        let completed = session
            .close_data(&control, Some(&current), &child)
            .unwrap()
            .unwrap();
        drop(session);
        std::thread::sleep(std::time::Duration::from_millis(2050));
        assert!(Instant::now() >= completed.deadline);
        assert!(matches!(
            control.commit(&completed, Some(&current), &child),
            status::Commit::Rejected
        ));
        assert_ne!(control.status().unwrap().phase, Phase::Complete);
        control.released(completed.serial);
    });
}

#[test]
fn existing_custodied_child_produces_complete_regular_file_candidate() {
    let mut fixture = Fixture::start("empty");
    let observed = fixture.wait_empty_candidate();
    let completed = fixture.wait_complete_status();
    let joined_and_released = fixture.finish();
    assert!(
        joined_and_released,
        "actual owner/child/payload completion was not observed"
    );
    let path = observed.expect("missing actual existing-child candidate export");
    assert!(path.is_file());
    let completed = completed.expect("missing coherent post-teardown candidate status");
    assert!(std::sync::Arc::ptr_eq(
        &completed.settings,
        &fixture.settings
    ));
    assert_eq!(completed.capture.as_deref(), Some(&fixture.capture));
    assert_eq!(
        completed.path.unwrap().canonicalize().unwrap(),
        path.canonicalize().unwrap()
    );
    assert_eq!(completed.rows_written, 0);
    assert_eq!(completed.frames_completed, 4);
    assert!(completed.fence.is_some());
}

#[test]
fn actual_root_child_stop_revokes_the_bound_signal_and_finishes_native_custody() {
    let mut fixture = Fixture::start("actual-root-child-stop");
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let path = fixture.wait_empty_candidate().unwrap();
        let published = fixture.wait_complete_status().unwrap();
        let route = fixture
            .pipeline
            .cache
            .probe_for_test()
            .unwrap()
            .export_route_for_test()
            .unwrap();
        let monitor = fixture
            .pipeline
            .active
            .read()
            .unwrap()
            .as_ref()
            .unwrap()
            .active
            .as_ref()
            .unwrap()
            .child
            .clone();
        let bound = route.child.get().unwrap().clone();
        let running_before = monitor.is_running() && bound.load(Ordering::Acquire);
        let bytes = std::fs::read(&path).unwrap();
        // The actual root monitor stops its existing flag; no export helper stop.
        monitor.request_stop();
        let stopped = !monitor.is_running() && !bound.load(Ordering::Acquire);
        let unavailable = !route.is_live() && route.status().is_none();
        (path, published, bytes, running_before, stopped, unavailable)
    }));
    let joined_and_released = fixture.finish();
    assert!(
        joined_and_released,
        "actual root-stopped owner/child/payload did not finish"
    );
    let (path, published, bytes, before, stopped, unavailable) = proof.unwrap();
    assert!(
        before && stopped,
        "export bound a different flag from the actual root monitor"
    );
    assert!(
        unavailable,
        "root-stopped actual child still advertised current Complete"
    );
    assert_eq!(published.phase, Phase::Complete);
    assert_eq!(
        std::fs::read(path).unwrap(),
        bytes,
        "root stop reinterpreted historical bytes"
    );
}

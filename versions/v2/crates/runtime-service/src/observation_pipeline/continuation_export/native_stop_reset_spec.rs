//! Original cursor diagnostics and actual typed stop/reset functional controls.
use super::*;
use crate::observation_pipeline::owner::continuation::control_spec::with_owner;
use std::time::Duration;

const CHILD: &str = "observation_pipeline::continuation_export::native_stop_reset_spec::blocked_file_parent_stop_and_source_reset_child";

#[test]
fn blocked_file_parent_stop_and_source_reset_use_owned_exact_native_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        panic!("parent wrapper must not execute stop/reset workload")
    });
}

#[test]
#[ignore = "only executed by its owned exact functional wrapper"]
fn blocked_file_parent_stop_and_source_reset_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        backpressure_spec::run(backpressure_spec::Cause::ParentStop);
        backpressure_spec::run(backpressure_spec::Cause::SourceReset);
    });
}

pub(super) fn request_reset(
    fixture: &fixtures::Fixture,
    time_base: u64,
    sequence: u64,
) -> Result<(), String> {
    let mut input = native_fixture::input(fixture, sequence, time_base);
    input.header.sample.source.source_generation = 2;
    let expected_source = input.header.sample.source;
    let result = fixture
        .pipeline
        .try_publish_direct(input, &fixture.settings);
    if result != crate::observation_pipeline::ingress::IngressOutcome::Accepted {
        return Err(format!(
            "single reset input was refused without retry: {result:?}"
        ));
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(snapshot) = fixture.pipeline.cache.try_snapshot() {
            if snapshot.settings_revision != fixture.settings.revision()
                || snapshot.settings_fingerprint != fixture.settings.fingerprint()
            {
                return Err("source reset publication has wrong full Settings provenance".into());
            }
            if let Some(family) = snapshot
                .families
                .iter()
                .find(|f| f.family == v2_market_observation::ObservationFamily::ExecutedTrade)
            {
                if family.lost != 0
                    || family.telemetry.lineage_overflow != 0
                    || family.telemetry.recorder_drops != 0
                {
                    return Err("actual source reset lost observations".into());
                }
                if family.last_source == Some(expected_source)
                    && family.generation == 2
                    && family.observed == 1
                    && family.last_sequence == sequence
                    && family.coverage.is_some_and(|c| c.retained_samples == 1)
                {
                    return Ok(());
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("actual source-generation reset publication deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

type Diagnostic = Result<Option<native_support::FirstRejection>, &'static str>;
struct ComponentEvidence {
    result: Result<bool, &'static str>,
    first: Diagnostic,
    retained: Diagnostic,
    serial: u64,
    released: bool,
}

fn component(armed: bool, reset: bool, stop: bool) -> ComponentEvidence {
    let mut evidence = None;
    with_owner("original-cursor-reset-diagnostic", |fixture| {
        fixture.apply(0, 1);
        let deadline = Instant::now() + Duration::from_secs(2);
        let capture = fixture.capture();
        let parent = fixture.running();
        let capture_id = fixture.capture_id();
        let (control, _base, intent) =
            spec::component_control(fixture.settings().clone(), &capture_id, parent.clone());
        let serial = intent.serial;
        let session = session::Session::new(Queued {
            intent,
            capture: Some(Box::new(capture)),
            panic: None,
            parent,
            deadline,
        });
        let child = control.child.get().unwrap().clone();
        if armed {
            assert!(control.rejection.enable());
        }
        if reset {
            fixture.apply(1, 2);
        }
        if stop {
            session.parent.store(false, Ordering::Release);
        }
        let result = session.valid(&control, Some(&capture_id), &child);
        let first = control.rejection.snapshot();
        if reset && armed {
            control.cancel();
            let _ = session.valid(&control, Some(&capture_id), &child);
        }
        let retained = control.rejection.snapshot();
        drop(session);
        let released = control.released(serial);
        evidence = Some(ComponentEvidence {
            result,
            first,
            retained,
            serial,
            released,
        });
    }); // Actual ordinary component cleanup precedes assertions below.
    evidence.unwrap()
}

#[test]
fn original_cursor_reset_records_single_returned_error() {
    let e = component(true, true, false);
    assert!(e.released);
    assert_eq!(e.result, Err("original export cursor invalid"));
    let record = e
        .first
        .unwrap()
        .expect("original cursor error was not recorded");
    assert_eq!(record.guard, "cursor");
    assert_eq!(
        record.cursor,
        Some(v2_market_observation::RpiContinuationError::Reset)
    );
    assert_eq!(record.serial, e.serial);
    assert_eq!(record.cancellation, Some((true, Some(e.serial))));
    assert!(record.checked_at < record.deadline);
    assert_eq!(
        e.retained,
        Ok(Some(record)),
        "later guard replaced original error"
    );
}

#[test]
fn healthy_and_unarmed_cursor_paths_keep_diagnostic_authority_explicit() {
    let healthy = component(true, false, false);
    assert!(healthy.released);
    assert_eq!(healthy.result, Ok(true));
    assert_eq!(healthy.first, Ok(None));
    let unarmed = component(false, true, false);
    assert!(unarmed.released);
    assert_eq!(unarmed.result, Err("original export cursor invalid"));
    assert_eq!(unarmed.first, Err("rejection oracle unarmed"));
}

#[test]
fn earlier_parent_guard_keeps_precedence_over_original_cursor_reset() {
    let e = component(true, true, true);
    assert!(e.released);
    assert_eq!(e.result, Err("export cancelled, expired or superseded"));
    let record = e.first.unwrap().unwrap();
    assert_eq!(record.guard, "parent-running");
    assert_eq!(
        record.cursor, None,
        "earlier guard must not sample the cursor"
    );
    assert_eq!(record.cancellation, None);
    assert_eq!(e.retained, Ok(Some(record)));
}

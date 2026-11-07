//! Actual ordinary File-error isolation, not blocked-I/O or orphan custody proof.
use super::{fixtures::Fixture, native_fixture, *};
use crate::observation_pipeline::{
    linked_recorder::BaseCaptureProbe,
    owner::continuation::{ParentCaptureHeader, codec::StateFrameRequest},
};
use std::{fs, io::Write, time::Duration};
use v2_market_dataset::continuation::{
    CandidateFrameKind, CandidateScope, CandidateWriter, inspect_candidate_framing,
};
use v2_market_observation::{FamilySnapshot, ObservationFamily};

const CHILD: &str =
    "observation_pipeline::continuation_export::failure_spec::file_error_isolation_child";
const SENTINEL: &[u8] = b"read-only export fixture; ordinary recorder is separate";

#[test]
fn file_error_isolation_uses_actual_owned_native_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        panic!("parent wrapper must not execute native workload")
    });
}
#[test]
#[ignore = "only executed by its owned exact functional wrapper"]
fn file_error_isolation_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        run_case(false);
        run_case(true);
    });
}

struct Evidence {
    settings: SharedSettingsSnapshot,
    scope: CandidateScope,
    outcome: Status,
    later: Status,
    baseline: u64,
    family: FamilySnapshot,
    ordinary_live: bool,
    context: Result<Option<super::native_support::FirstRejection>, &'static str>,
    sentinel: Option<std::path::PathBuf>,
    errno: Option<i32>,
    codec_frames: usize,
    no_duplicate_capture: bool,
}
fn family(fixture: &Fixture) -> Option<FamilySnapshot> {
    fixture
        .pipeline
        .cache
        .try_snapshot()?
        .families
        .iter()
        .find(|f| f.family == ObservationFamily::ExecutedTrade)
        .cloned()
}
fn terminal(route: &Control, deadline: Instant) -> Result<Status, String> {
    loop {
        if !route.is_live() {
            return Err("ordinary child stopped during export outcome".into());
        }
        if let Some(status) = route.status() {
            if matches!(
                status.phase,
                Phase::Complete | Phase::Failed | Phase::Quarantined
            ) && !route.has_ownership()
            {
                return Ok(status);
            }
        }
        if Instant::now() >= deadline {
            return Err("native export outcome/retirement deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn validate_header(
    fixture: &Fixture,
    header: &ParentCaptureHeader,
    outcome: &Status,
) -> Result<CandidateScope, String> {
    if !Arc::ptr_eq(&header.settings, &fixture.settings)
        || !Arc::ptr_eq(&outcome.settings, &fixture.settings)
        || outcome.capture.as_deref() != Some(&fixture.capture)
        || outcome.fence != Some(header.fence)
        || header
            .rpi
            .domain
            .is_none_or(|d| d.retained_samples != 32 || d.last_sequence != Some(32))
    {
        return Err("actual failure/control scope differs from captured parent".into());
    }
    Ok(CandidateScope {
        capture: fixture.capture.clone(),
        fence: header.fence,
        admitted_at_us: header.admitted_at_us,
        expected_rpi_rows: 32,
    })
}
fn encoding_control(
    fixture: &Fixture,
    header: &ParentCaptureHeader,
    scope: &CandidateScope,
) -> Result<usize, String> {
    let anchor = fixture.root.join("encoding-control-only");
    fs::create_dir(&anchor).map_err(|e| e.to_string())?;
    let mut writer = CandidateWriter::open(&anchor, fixture.settings.clone(), scope.clone())?;
    let mut scratch = [0; CandidateWriter::MAX_STATE_PAYLOAD_BYTES];
    for kind in [
        CandidateFrameKind::OpenInterestState,
        CandidateFrameKind::ReferenceState,
        CandidateFrameKind::FamilyAdmissionState,
        CandidateFrameKind::ExecutedRpiState,
    ] {
        <()>::try_from(StateFrameRequest {
            header,
            kind,
            writer: &mut writer,
            scratch: &mut scratch,
        })
        .map_err(|e| format!("actual captured header cannot encode to healthy File: {e:?}"))?;
    }
    // Control-only partial file: no rows/End, never advertised as a candidate.
    drop(writer);
    Ok(4)
}
fn collect(fixture: &Fixture, fail: bool) -> Result<Evidence, String> {
    let route = native_fixture::await_live_route(
        &fixture.settings,
        Instant::now() + Duration::from_secs(2),
        || {
            fixture
                .pipeline
                .cache
                .probe_for_test()
                .and_then(|p| p.export_route_for_test())
        },
    )?;
    let mut errno = None;
    let sentinel = if fail {
        let path = fixture.root.join("read-only-target");
        fs::write(&path, SENTINEL).map_err(|e| e.to_string())?;
        let mut target = fs::File::open(&path).map_err(|e| e.to_string())?;
        errno = target
            .write_all(b"must reject positive write")
            .err()
            .and_then(|e| e.raw_os_error());
        if errno != Some(libc::EBADF) {
            return Err("same read-only descriptor did not reject with EBADF".into());
        }
        route.install_file_for_test(target).map_err(|returned| {
            drop(returned);
            "fresh File installation refused".to_string()
        })?;
        Some(path)
    } else {
        None
    };
    let time_base = crate::now_us()
        .checked_sub(1_000_000)
        .ok_or("invalid fixture time")?;
    native_fixture::send(fixture, 1..=32, time_base)?;
    native_fixture::observed(fixture, 32, Instant::now() + Duration::from_secs(2))?;
    fixture.activate_base();
    let outcome = terminal(&route, Instant::now() + Duration::from_secs(2))?;
    let probe = fixture
        .pipeline
        .cache
        .probe_for_test()
        .ok_or("missing actual parent probe")?;
    let header = probe
        .take_parent_header()?
        .ok_or("missing actual captured parent")?;
    let scope = validate_header(fixture, &header, &outcome)?;
    let codec_frames = encoding_control(fixture, &header, &scope)?;
    let baseline = family(fixture)
        .ok_or("missing ordinary recorder baseline")?
        .telemetry
        .recorder_records;
    native_fixture::send(fixture, 33..=64, time_base)?;
    native_fixture::observed(fixture, 64, Instant::now() + Duration::from_secs(2))?;
    let deadline = Instant::now() + Duration::from_secs(2);
    let family = loop {
        if let Some(family) = family(fixture) {
            if family.lost != 0
                || family.telemetry.lineage_overflow != 0
                || family.telemetry.recorder_drops != 0
            {
                return Err("ordinary recording acquired loss after export outcome".into());
            }
            if family.observed == 64
                && family.telemetry.recorder_available
                && family.telemetry.recorder_records
                    >= baseline.checked_add(32).ok_or("record counter overflow")?
            {
                break family;
            }
        }
        if Instant::now() >= deadline {
            return Err("ordinary bound records did not persist after export outcome".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let later = terminal(&route, Instant::now() + Duration::from_secs(2))?;
    let ordinary_live = route.is_live()
        && route.receipt.read().is_none()
        && !route.receipt.failure().has_failure()
        && !route.terminal_for_test()
        && route.probe() == BaseCaptureProbe::Ready(fixture.capture.clone());
    let context = route.rejection.snapshot();
    let no_duplicate_capture = probe.take_parent_header()?.is_none();
    drop(route); // No route alias survives into actual cleanup.
    Ok(Evidence {
        settings: fixture.settings.clone(),
        scope,
        outcome,
        later,
        baseline,
        family,
        ordinary_live,
        context,
        sentinel,
        errno,
        codec_frames,
        no_duplicate_capture,
    })
}
fn run_case(fail: bool) {
    let mut fixture = Fixture::start_deferred(if fail {
        "native-read-only"
    } else {
        "native-write-control"
    });
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| collect(&fixture, fail)));
    let joined = fixture.finish();
    assert!(
        joined,
        "actual File-error owner/child/payload cleanup unconfirmed; artifacts={}",
        fixture.root.display()
    );
    let e = proof
        .unwrap()
        .expect("actual File isolation characterization failed");
    assert!(e.ordinary_live && e.no_duplicate_capture);
    assert_eq!(
        e.context,
        Ok(None),
        "failure occurred in a different context guard"
    );
    assert_eq!(
        e.codec_frames, 4,
        "actual captured-header encoding was not validated"
    );
    assert_eq!(e.later.serial, e.outcome.serial);
    assert_eq!(e.later.phase, e.outcome.phase);
    assert_eq!(e.later.capture, e.outcome.capture);
    assert_eq!(e.later.failure, e.outcome.failure);
    assert_eq!(e.family.observed, 64);
    assert!(e.family.telemetry.recorder_records >= e.baseline + 32);
    let path = e.outcome.path.as_ref().expect("actual candidate path");
    let inspected = inspect_candidate_framing(path, e.settings.clone(), &e.scope);
    if fail {
        assert_eq!(e.errno, Some(libc::EBADF));
        assert_eq!(e.outcome.phase, Phase::Failed);
        assert_eq!(
            e.outcome.failure.unwrap().as_str(),
            "complete state encode/write failed"
        );
        assert_eq!((e.outcome.frames_completed, e.outcome.rows_written), (0, 0));
        assert!(
            inspected.is_err(),
            "redirected prefix was advertised as complete"
        );
        assert_eq!(
            fs::metadata(path.as_ref()).unwrap().len(),
            70 + fixture.capture.as_str().len() as u64
        );
        assert_eq!(fs::read(e.sentinel.unwrap()).unwrap(), SENTINEL);
    } else {
        assert_eq!(e.outcome.phase, Phase::Complete);
        assert!(e.outcome.failure.is_none());
        let summary = inspected.expect("healthy same-profile candidate failed framing");
        assert_eq!((summary.rpi_rows, summary.frame_count), (32, 5));
    }
    let candidate_count = fs::read_dir(fixture.root.join("companion"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join("state.candidate").is_file())
        .count();
    assert_eq!(
        candidate_count, 1,
        "same intent created another candidate prefix"
    );
    eprintln!(
        "NATIVE_FILE_ISOLATION fail={fail} observed=64 bound_persisted_delta={} codec_control_frames=4 ordinary_child_live=true joined=true artifacts={}",
        e.family.telemetry.recorder_records - e.baseline,
        fixture.root.display()
    );
}

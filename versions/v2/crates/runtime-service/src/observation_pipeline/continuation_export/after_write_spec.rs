//! Actual File-write unwind and actor-owned opaque disposal, not orphan proof.
use super::{fixtures::Fixture, native_fixture, *};
use crate::observation_pipeline::{
    completion::JoinDisposition,
    owner::continuation::{ParentCaptureHeader, codec::StateFrameRequest},
};
use std::{
    fs,
    io::Read,
    sync::{atomic::AtomicUsize, mpsc},
    thread::ThreadId,
    time::Duration,
};
use v2_market_dataset::continuation::{
    CandidateFrameKind, CandidateScope, CandidateWriter, inspect_candidate_framing,
};
use v2_market_observation::{FamilySnapshot, ObservationFamily};

const CHILD: &str =
    "observation_pipeline::continuation_export::after_write_spec::after_write_unwind_child";
#[test]
fn after_write_unwind_uses_actual_owned_native_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        panic!("parent must not execute unwind workload")
    });
}
#[test]
#[ignore = "only executed by its owned exact functional wrapper"]
fn after_write_unwind_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, run_case);
}
struct Release(Option<mpsc::Sender<()>>);
impl Release {
    fn release(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}
impl Drop for Release {
    fn drop(&mut self) {
        self.release();
    }
}
struct Payload {
    count: Arc<AtomicUsize>,
    entered: mpsc::SyncSender<(usize, ThreadId)>,
    release: mpsc::Receiver<()>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        let _ = self.entered.try_send((
            Arc::as_ptr(&self.count) as usize,
            std::thread::current().id(),
        ));
        let _ = self.release.recv();
        self.count.fetch_add(1, Ordering::SeqCst);
    }
}
struct Evidence {
    outcome: Status,
    header: Box<ParentCaptureHeader>,
    scope: CandidateScope,
    baseline: u64,
    persisted: u64,
}
fn wait<T>(
    deadline: Instant,
    mut read: impl FnMut() -> Result<Option<T>, String>,
) -> Result<T, String> {
    loop {
        if let Some(value) = read()? {
            return Ok(value);
        }
        if Instant::now() >= deadline {
            return Err("after-write native fixture deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn family(f: &Fixture) -> Option<FamilySnapshot> {
    f.pipeline
        .cache
        .try_snapshot()?
        .families
        .iter()
        .find(|v| v.family == ObservationFamily::ExecutedTrade)
        .cloned()
}
#[derive(Clone, Copy, Debug)]
enum Checkpoint {
    BeforeStop,
    DuringDrop,
    AfterCleanup,
}
fn compare_original(
    before: &Status,
    now: &Status,
    scope: &CandidateScope,
    settings: &SharedSettingsSnapshot,
    at: Checkpoint,
) -> Result<(), String> {
    let mut fields = Vec::new();
    macro_rules! check {
        ($condition:expr, $field:literal) => {
            if !$condition {
                fields.push($field);
            }
        };
    }
    check!(Arc::ptr_eq(&before.settings, settings), "baseline.settings");
    check!(Arc::ptr_eq(&now.settings, settings), "latest.settings");
    check!(
        before.phase == Phase::Quarantined && before.serial != 0,
        "baseline.phase_or_serial"
    );
    check!(
        before.capture.as_deref() == Some(&scope.capture),
        "baseline.fixture_capture"
    );
    check!(before.fence == Some(scope.fence), "baseline.fixture_fence");
    check!(
        before
            .path
            .as_ref()
            .is_some_and(|p| !p.as_os_str().is_empty()),
        "baseline.path"
    );
    check!(before.failure.is_some(), "baseline.first_cause");
    if let Some(t) = before.terminal.as_ref() {
        check!(t.intent.serial == before.serial, "terminal.intent_serial");
        check!(
            before
                .capture
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &t.intent.capture)),
            "terminal.intent_capture"
        );
        check!(
            Arc::ptr_eq(&t.intent.settings, settings),
            "terminal.intent_settings"
        );
        check!(t.fence == before.fence, "terminal.fence");
        check!(t.path == before.path, "terminal.path");
        check!(Some(t.failure) == before.failure, "terminal.first_cause");
        check!(t.quarantined, "terminal.quarantine");
    } else {
        fields.push("baseline.terminal_missing");
    }
    check!(
        matches!((&now.terminal, &before.terminal), (Some(a), Some(b)) if Arc::ptr_eq(a, b)),
        "terminal.identity"
    );
    if matches!(at, Checkpoint::BeforeStop) {
        check!(now.phase == before.phase, "latest.phase");
        check!(now.serial == before.serial, "latest.serial");
        check!(now.capture == before.capture, "latest.capture");
        check!(now.fence == before.fence, "latest.fence");
        check!(now.path == before.path, "latest.path");
        check!(now.failure == before.failure, "latest.first_cause");
        check!(
            (now.frames_completed, now.rows_written)
                == (before.frames_completed, before.rows_written),
            "latest.progress"
        );
    }
    if fields.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "checkpoint={at:?}; fields={fields:?}; latest_phase={:?}; latest_serial={}; original_serial={}",
            now.phase, now.serial, before.serial
        ))
    }
}
fn stopped_authority(
    live: bool,
    cancel_alive: bool,
    child_running: Option<bool>,
    uncertain: bool,
    receipt_failure: bool,
) -> bool {
    !live && !cancel_alive && child_running == Some(false) && !uncertain && !receipt_failure
}
struct Observation {
    status: Status,
    active: Option<(u64, Arc<AtomicBool>)>,
    deferrals: u64,
}
enum Probe {
    Ready(Box<Observation>),
    Contended,
    Poisoned,
}
/// Raw TEST metadata only; this cannot validate a production Complete view.
fn probe_metadata(route: &Control) -> Probe {
    let state = match route.state.try_lock() {
        Ok(state) => state,
        Err(std::sync::TryLockError::WouldBlock) => return Probe::Contended,
        Err(std::sync::TryLockError::Poisoned(_)) => return Probe::Poisoned,
    };
    let mut status = state.status.clone();
    status.terminal = state.terminal.clone();
    let active = state.active.as_ref().map(|v| (v.serial, v.parent.clone()));
    drop(state);
    Probe::Ready(Box::new(Observation {
        status,
        active,
        deferrals: 0,
    }))
}
fn acquire_metadata(
    at: Checkpoint,
    deadline: Instant,
    mut probe: impl FnMut() -> Probe,
) -> Result<Observation, String> {
    let mut deferrals = 0u64;
    loop {
        match probe() {
            Probe::Ready(mut value) => {
                value.deferrals = deferrals;
                // Logged before semantic validation, so a rejected accepted
                // snapshot cannot erase earlier acquisition refusals.
                eprintln!(
                    "NATIVE_AFTER_WRITE_ACQUISITION at={at:?} outcome=ready deferrals={deferrals}"
                );
                return Ok(*value);
            }
            Probe::Poisoned => {
                return Err(format!(
                    "checkpoint={at:?}; observation=poisoned deferrals={deferrals}"
                ));
            }
            Probe::Contended => {
                deferrals = deferrals
                    .checked_add(1)
                    .ok_or_else(|| format!("checkpoint={at:?}; observation_counter_exhausted"))?;
                if deferrals == 1 {
                    eprintln!("NATIVE_AFTER_WRITE_ACQUISITION at={at:?} outcome=first_contended");
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(format!(
                        "checkpoint={at:?}; observation_deadline deferrals={deferrals}"
                    ));
                }
                std::thread::sleep(remaining.min(Duration::from_millis(1)));
            }
        }
    }
}
fn original(
    route: &Control,
    before: &Status,
    scope: &CandidateScope,
    at: Checkpoint,
    deadline: Instant,
) -> Result<Status, String> {
    let observation = acquire_metadata(at, deadline, || probe_metadata(route))?;
    let now = observation.status;
    // Parent atomic is sampled OUTSIDE the single metadata guard; all remaining
    // stop/receipt observations are also explicitly sequential.
    let active = observation
        .active
        .map(|(serial, parent)| (serial, parent.load(Ordering::Acquire)));
    eprintln!(
        "NATIVE_AFTER_WRITE_ACQUISITION at={at:?} accepted=true deferrals={}",
        observation.deferrals
    );
    compare_original(before, &now, scope, &route.settings, at)?;
    // Sequential read-only observations, not a coherent atomic context snapshot.
    let owned = route.has_ownership();
    let receipt = route.receipt.read();
    let joined = matches!(receipt, Some(JoinDisposition::Joined(exit)) if exit.cleanup_complete());
    let live = route.is_live();
    let cancel_alive = route.cancel.epoch.alive.load(Ordering::SeqCst);
    let child_running = route.child.get().map(|v| v.load(Ordering::Acquire));
    let uncertain = route.uncertain.load(Ordering::Acquire);
    let receipt_failure = route.receipt.failure().has_failure();
    let valid = match at {
        Checkpoint::BeforeStop => {
            live && owned && receipt.is_none() && active == Some((before.serial, true))
        }
        Checkpoint::DuringDrop => {
            stopped_authority(
                live,
                cancel_alive,
                child_running,
                uncertain,
                receipt_failure,
            ) && owned
                && receipt.is_none()
                && active == Some((before.serial, false))
        }
        Checkpoint::AfterCleanup => !live && !owned && joined && active.is_none(),
    };
    if !valid {
        return Err(format!(
            "checkpoint={at:?}; sequential_context live={live} cancel_alive={cancel_alive} child_running={child_running:?} uncertain={uncertain} receipt_failure={receipt_failure} owned={owned} receipt_present={} cleanup_joined={joined} active={active:?}",
            receipt.is_some()
        ));
    }
    eprintln!(
        "NATIVE_AFTER_WRITE_CHECKPOINT at={at:?} original_terminal=true latest_phase={:?} latest_serial={} original_serial={} sequential_live={live} cancel_alive={cancel_alive} child_running={child_running:?} uncertain={uncertain} receipt_failure={receipt_failure} sequential_owned={owned} cleanup_joined={joined}",
        now.phase, now.serial, before.serial
    );
    Ok(now)
}
fn collect(
    f: &Fixture,
    pending: &mut Option<Panic>,
    retained: &mut Option<Arc<Control>>,
    count: &Arc<AtomicUsize>,
    entered: &mpsc::Receiver<(usize, ThreadId)>,
    baseline: &mut Option<(Status, Option<CandidateScope>)>,
) -> Result<Evidence, String> {
    *retained = Some(native_fixture::await_live_route(
        &f.settings,
        Instant::now() + Duration::from_secs(2),
        || f.pipeline.cache.probe_for_test()?.export_route_for_test(),
    )?);
    let route = retained.as_ref().unwrap();
    if let Err(payload) =
        route.install_after_write_for_test(pending.take().ok_or("payload missing")?)
    {
        *pending = Some(payload); // Retain owning refusal until controller release.
        return Err("after-write fixture installation refused".into());
    }
    let time_base = crate::now_us()
        .checked_sub(1_000_000)
        .ok_or("invalid clock")?;
    native_fixture::send(f, 1..=32, time_base)?;
    native_fixture::observed(f, 32, Instant::now() + Duration::from_secs(2))?;
    f.activate_base();
    let outcome = wait(Instant::now() + Duration::from_secs(2), || {
        let Some(s) = route.status() else {
            return Ok(None);
        };
        match s.phase {
            Phase::Quarantined => Ok(Some(s)),
            Phase::Failed | Phase::Complete => Err("wrong actual after-write outcome".into()),
            _ => Ok(None),
        }
    })?;
    *baseline = Some((outcome.clone(), None));
    let probe = f
        .pipeline
        .cache
        .probe_for_test()
        .ok_or("missing parent probe")?;
    let header = probe
        .take_parent_header()?
        .ok_or("missing original header")?;
    if outcome.failure.map(|v| v.as_str().to_owned()).as_deref()
        != Some("export operation panicked")
        || !outcome.terminal.as_ref().is_some_and(|v| v.quarantined)
        || (outcome.frames_completed, outcome.rows_written) != (0, 0)
        || !Arc::ptr_eq(&outcome.settings, &f.settings)
        || !Arc::ptr_eq(&header.settings, &f.settings)
        || outcome.capture.as_deref() != Some(&f.capture)
        || outcome.fence != Some(header.fence)
        || !route.has_ownership()
        || route.receipt.read().is_some()
        || !route.is_live()
        || count.load(Ordering::SeqCst) != 0
        || entered.try_recv().is_ok()
    {
        return Err("actual unwind did not retain original session/request/payload".into());
    }
    let scope = CandidateScope {
        capture: f.capture.clone(),
        fence: header.fence,
        admitted_at_us: header.admitted_at_us,
        expected_rpi_rows: 32,
    };
    baseline.as_mut().unwrap().1 = Some(scope.clone());
    compare_original(
        &outcome,
        &outcome,
        &scope,
        &f.settings,
        Checkpoint::BeforeStop,
    )?;
    if header
        .rpi
        .domain
        .is_none_or(|v| v.retained_samples != 32 || v.last_sequence != Some(32))
    {
        return Err("wrong original retained row range".into());
    }
    let baseline = family(f)
        .ok_or("missing recorder baseline")?
        .telemetry
        .recorder_records;
    let before_stop_deadline = Instant::now() + Duration::from_secs(2);
    native_fixture::send(f, 33..=64, time_base)?;
    native_fixture::observed(f, 64, before_stop_deadline)?;
    let persisted = wait(before_stop_deadline, || {
        let Some(s) = family(f) else {
            return Ok(None);
        };
        if s.lost != 0 || s.telemetry.lineage_overflow != 0 {
            return Err("ordinary input loss".into());
        }
        Ok((s.observed == 64
            && s.telemetry.recorder_available
            && s.telemetry.recorder_records >= baseline + 32)
            .then_some(s.telemetry.recorder_records))
    })?;
    original(
        route,
        &outcome,
        &scope,
        Checkpoint::BeforeStop,
        before_stop_deadline,
    )?;
    if !route.is_live()
        || route.receipt.read().is_some()
        || !route.has_ownership()
        || count.load(Ordering::SeqCst) != 0
        || probe.take_parent_header()?.is_some()
    {
        return Err("ordinary progress released/replaced original ownership".into());
    }
    let during_drop_deadline = Instant::now() + Duration::from_secs(2);
    f.request_stop()?;
    let (id, thread) = entered
        .recv_timeout(during_drop_deadline.saturating_duration_since(Instant::now()))
        .map_err(|e| e.to_string())?;
    // Existing retirement has already destroyed session data at this point.
    if id != Arc::as_ptr(count) as usize
        || thread == std::thread::current().id()
        || count.load(Ordering::SeqCst) != 0
        || !route.has_ownership()
        || route.receipt.read().is_some()
    {
        return Err("opaque disposal bypassed retained request or actual actor".into());
    }
    original(
        route,
        &outcome,
        &scope,
        Checkpoint::DuringDrop,
        during_drop_deadline,
    )?;
    Ok(Evidence {
        outcome,
        header,
        scope,
        baseline,
        persisted,
    })
}
fn bounded_bytes(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(16_583)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 16_582 {
        return Err("partial candidate exceeds one-frame bound".into());
    }
    Ok(bytes)
}
fn verify_partial(f: &Fixture, e: &Evidence) -> Result<usize, String> {
    let path = e.outcome.path.as_ref().ok_or("missing actual File path")?;
    let bytes = bounded_bytes(path)?;
    let anchor = f.root.join("same-header-encoding-control");
    fs::create_dir(&anchor).map_err(|e| e.to_string())?;
    let mut writer = CandidateWriter::open(&anchor, f.settings.clone(), e.scope.clone())?;
    let control_path = writer.path().to_owned();
    let mut scratch = [0; CandidateWriter::MAX_STATE_PAYLOAD_BYTES];
    <()>::try_from(StateFrameRequest {
        header: &e.header,
        kind: CandidateFrameKind::OpenInterestState,
        writer: &mut writer,
        scratch: &mut scratch,
    })?;
    drop(writer);
    let expected = bounded_bytes(&control_path)?;
    let prefix = 70 + f.capture.as_str().len();
    if bytes != expected
        || bytes.len() <= prefix + 54
        || &bytes[..8] != b"V2CONT01"
        || u32::from_le_bytes(bytes[prefix..prefix + 4].try_into().unwrap()) as usize + prefix + 4
            != bytes.len()
        || u16::from_le_bytes(bytes[prefix + 12..prefix + 14].try_into().unwrap()) != 1
    {
        return Err(
            "genuine prefix/first state frame differs from same-header encoding control".into(),
        );
    }
    // The existing reader must verify that checksum before reaching the absent
    // next frame. Generic rejection alone would not prove positive frame bytes.
    let error = inspect_candidate_framing(path, f.settings.clone(), &e.scope).unwrap_err();
    let expected_eof = std::io::empty()
        .read_exact(&mut [0; 4])
        .unwrap_err()
        .to_string();
    if error != expected_eof {
        return Err(format!(
            "partial candidate failed before verified first-frame EOF: {error}"
        ));
    }
    Ok(bytes.len())
}
fn run_case() {
    let mut f = Fixture::start_deferred("actual-after-write-unwind");
    let count = Arc::new(AtomicUsize::new(0));
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::channel();
    // Declaration order makes release Drop run before any unconsumed payload.
    let mut pending: Option<Panic> = Some(Box::new(Payload {
        count: count.clone(),
        entered: entered_tx,
        release: release_rx,
    }));
    let mut release = Release(Some(release_tx));
    let mut route = None;
    let mut baseline = None;
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        collect(
            &f,
            &mut pending,
            &mut route,
            &count,
            &entered_rx,
            &mut baseline,
        )
    }));
    release.release();
    drop(pending.take());
    let cleanup_deadline = Instant::now() + Duration::from_secs(2);
    let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.finish()));
    let joined = matches!(&cleanup, Ok(true));
    let actual_child_join = route.as_ref().is_some_and(|r| matches!(r.receipt.read(), Some(JoinDisposition::Joined(exit)) if exit.cleanup_complete()));
    let ownership_released = route.as_ref().is_some_and(|r| !r.has_ownership());
    let final_observation = match (&baseline, &route) {
        (Some((before, Some(scope))), Some(r)) => {
            original(r, before, scope, Checkpoint::AfterCleanup, cleanup_deadline).map(|_| ())
        }
        _ => Err("checkpoint=AfterCleanup; field=independent_original_scope_unavailable".into()),
    };
    eprintln!("NATIVE_AFTER_WRITE_FINAL_OBSERVATION {final_observation:?}");
    eprintln!(
        "NATIVE_AFTER_WRITE_CLEANUP joined={joined} actual_child_join={actual_child_join} ownership_released={ownership_released} disposed={} artifacts={}",
        count.load(Ordering::SeqCst),
        f.root.display()
    );
    if !joined || !actual_child_join {
        // Preserve original failure/payload ownership under the owned watchdog.
        loop {
            std::hint::black_box((&f, &proof, &cleanup, &route, &baseline, &final_observation));
            std::thread::park();
        }
    }
    drop(route);
    let e = match proof {
        Ok(e) => e.expect("actual after-write proof failed"),
        Err(payload) => std::panic::resume_unwind(payload),
    };
    assert!(ownership_released);
    final_observation.expect("original terminal/actual cleanup witness changed");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let bytes = verify_partial(&f, &e).expect("actual partial File evidence failed");
    eprintln!(
        "NATIVE_AFTER_WRITE observed=64 bound_persisted_delta={} first_frame_bytes={bytes} original_cause=true blocked_actor_disposal=true actual_join=true artifacts={}",
        e.persisted - e.baseline,
        f.root.display()
    );
}

#[cfg(test)]
mod oracle_spec {
    use super::*;
    use v2_market_observation::continuation::{ContinuationInstanceId, ProcessingFence};
    #[test]
    fn not_live_does_not_establish_stopped_authority() {
        assert!(stopped_authority(false, false, Some(false), false, false));
        for (live, cancel, child, uncertain, failure) in [
            (false, true, Some(false), false, false),
            (false, false, Some(true), false, false),
            (false, false, None, false, false),
            (false, false, Some(false), true, false),
            (false, false, Some(false), false, true),
            (true, false, Some(false), false, false),
        ] {
            assert!(
                !stopped_authority(live, cancel, child, uncertain, failure),
                "not-live conflated stop with cancel={cancel} child={child:?} uncertain={uncertain} failure={failure}"
            );
        }
    }
    pub(super) fn baseline() -> (Status, CandidateScope, SharedSettingsSnapshot) {
        let settings = v2_runtime_core::SettingsPort::new()
            .apply(v2_runtime_core::SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let capture = Arc::new(BaseCaptureRunId::new("original-capture").unwrap());
        let fence = ProcessingFence::new(ContinuationInstanceId::new(1, 2).unwrap(), 3);
        let path = Arc::new(PathBuf::from("original-candidate"));
        let failure = BoundedFailure::new("export operation panicked");
        let intent = Arc::new(Intent {
            serial: 7,
            capture: capture.clone(),
            settings: settings.clone(),
        });
        let terminal = Arc::new(TerminalOutcome {
            intent,
            failure,
            quarantined: true,
            fence: Some(fence),
            path: Some(path.clone()),
        });
        let mut status = Status::idle(settings.clone());
        status.serial = 7;
        status.capture = Some(capture.clone());
        status.phase = Phase::Quarantined;
        status.fence = Some(fence);
        status.path = Some(path);
        status.failure = Some(failure);
        status.terminal = Some(terminal);
        (
            status,
            CandidateScope {
                capture: capture.as_ref().clone(),
                fence,
                admitted_at_us: 4,
                expected_rpi_rows: 32,
            },
            settings,
        )
    }
    #[test]
    fn latest_reconciliation_after_stop_preserves_original_terminal_authority() {
        let (before, scope, settings) = baseline();
        let mut now = Status::idle(settings.clone());
        now.serial = 9;
        now.phase = Phase::CancelRequested;
        now.terminal = before.terminal.clone();
        for at in [Checkpoint::DuringDrop, Checkpoint::AfterCleanup] {
            assert!(
                compare_original(&before, &now, &scope, &settings, at).is_ok(),
                "{at:?}: latest metadata displaced original immutable authority"
            );
        }
        assert!(
            compare_original(&before, &now, &scope, &settings, Checkpoint::BeforeStop).is_err()
        );
    }
    #[test]
    fn missing_or_equal_replacement_terminal_is_never_original_custody() {
        let (before, scope, settings) = baseline();
        let original = before.terminal.as_ref().unwrap();
        for replaced in [false, true] {
            let mut now = before.clone();
            now.terminal = replaced.then(|| {
                Arc::new(TerminalOutcome {
                    intent: original.intent.clone(),
                    failure: original.failure,
                    quarantined: original.quarantined,
                    fence: original.fence,
                    path: original.path.clone(),
                })
            });
            assert!(
                compare_original(&before, &now, &scope, &settings, Checkpoint::AfterCleanup)
                    .is_err()
            );
        }
    }
    #[test]
    fn baseline_must_agree_with_terminal_keys_and_independent_fixture_scope() {
        let (baseline, scope, settings) = baseline();
        for field in [
            "serial",
            "capture",
            "settings",
            "fence",
            "path",
            "cause",
            "quarantine",
        ] {
            let t = baseline.terminal.as_ref().unwrap();
            let intent = Arc::new(Intent {
                serial: t.intent.serial + u64::from(field == "serial"),
                capture: if field == "capture" {
                    Arc::new(BaseCaptureRunId::new("wrong-capture").unwrap())
                } else {
                    t.intent.capture.clone()
                },
                settings: if field == "settings" {
                    Arc::new((*settings).clone())
                } else {
                    settings.clone()
                },
            });
            let terminal = Arc::new(TerminalOutcome {
                intent,
                failure: if field == "cause" {
                    BoundedFailure::new("wrong first cause")
                } else {
                    t.failure
                },
                quarantined: field != "quarantine",
                fence: if field == "fence" { None } else { t.fence },
                path: if field == "path" {
                    None
                } else {
                    t.path.clone()
                },
            });
            let mut before = baseline.clone();
            before.terminal = Some(terminal);
            // SAME terminal Arc in both values: pointer replacement cannot be
            // the reason these inconsistent-baseline controls reject.
            let now = before.clone();
            assert!(
                compare_original(&before, &now, &scope, &settings, Checkpoint::AfterCleanup)
                    .is_err(),
                "accepted inconsistent baseline field {field}"
            );
        }
        for field in ["capture", "fence"] {
            let mut wrong_scope = scope.clone();
            if field == "capture" {
                wrong_scope.capture = BaseCaptureRunId::new("wrong-fixture").unwrap();
            } else {
                wrong_scope.fence =
                    ProcessingFence::new(ContinuationInstanceId::new(8, 9).unwrap(), 10);
            }
            assert!(
                compare_original(
                    &baseline,
                    &baseline,
                    &wrong_scope,
                    &settings,
                    Checkpoint::AfterCleanup
                )
                .is_err(),
                "accepted wrong independent fixture {field}"
            );
        }
        let equal_settings = Arc::new((*settings).clone());
        assert!(
            compare_original(
                &baseline,
                &baseline,
                &scope,
                &equal_settings,
                Checkpoint::AfterCleanup
            )
            .is_err()
        );
    }
    #[test]
    fn before_stop_requires_each_latest_quarantine_scope_field() {
        let (before, scope, settings) = baseline();
        for field in [
            "phase", "serial", "capture", "fence", "path", "cause", "settings",
        ] {
            let mut now = before.clone();
            match field {
                "phase" => now.phase = Phase::CancelRequested,
                "serial" => now.serial += 1,
                "capture" => now.capture = None,
                "fence" => now.fence = None,
                "path" => now.path = None,
                "cause" => now.failure = None,
                "settings" => now.settings = Arc::new((*settings).clone()),
                _ => unreachable!(),
            }
            assert!(
                compare_original(&before, &now, &scope, &settings, Checkpoint::BeforeStop).is_err(),
                "accepted changed pre-stop {field}"
            );
        }
    }
}

#[cfg(test)]
mod acquisition_spec {
    use super::*;
    fn fixture() -> Arc<Control> {
        let (mut status, _, settings) = oracle_spec::baseline();
        let terminal = status.terminal.take();
        let (receipt, _publisher) = JoinReceipt::pair();
        let c = Control::new(settings, None, receipt, 128);
        {
            let mut meta = c.state.lock().unwrap();
            meta.status = status;
            meta.terminal = terminal;
            // Raw metadata fixture only; no native receipt or actor is created.
            meta.active = Some(Light {
                serial: 7,
                parent: Arc::new(AtomicBool::new(true)),
            });
        }
        c
    }
    #[test]
    fn refused_observation_defers_until_real_lock_release_then_accepts_one_snapshot() {
        let c = fixture();
        let terminal = c.state.lock().unwrap().terminal.clone().unwrap();
        let generation = c.cancel.generation();
        let mut held = Some(c.state.lock().unwrap());
        let mut calls = 0;
        let result = acquire_metadata(
            Checkpoint::BeforeStop,
            Instant::now() + Duration::from_secs(2),
            || {
                calls += 1;
                let value = probe_metadata(&c);
                if matches!(&value, Probe::Contended) {
                    drop(held.take());
                }
                value
            },
        );
        drop(held);
        assert!(
            result.is_ok(),
            "physical first-lock refusal discarded a later available observation"
        );
        let value = result.ok().unwrap();
        assert_eq!(calls, 2);
        assert_eq!(value.deferrals, 1);
        assert_eq!(value.status.serial, 7);
        assert!(Arc::ptr_eq(
            value.status.terminal.as_ref().unwrap(),
            &terminal
        ));
        assert!(matches!(value.active, Some((7, _))));
        assert_eq!(
            c.cancel.generation(),
            generation,
            "observation mutated cancellation"
        );
        assert!(!c.uncertain.load(Ordering::Acquire));
    }
    #[test]
    fn poison_is_fatal_without_clearing_mutation_or_retry() {
        let c = fixture();
        let generation = c.cancel.generation();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = c.state.lock().unwrap();
            panic!("controlled metadata observation poison");
        }));
        assert!(poisoned.is_err());
        let mut calls = 0;
        let result = acquire_metadata(
            Checkpoint::DuringDrop,
            Instant::now() + Duration::from_secs(2),
            || {
                calls += 1;
                probe_metadata(&c)
            },
        );
        assert!(result.err().unwrap().contains("poisoned"));
        assert_eq!(calls, 1);
        assert!(c.state.is_poisoned());
        assert_eq!(c.cancel.generation(), generation);
        assert!(
            !c.uncertain.load(Ordering::Acquire),
            "raw probe invoked runtime poison policy"
        );
    }
    #[test]
    fn expired_fixed_budget_refusal_is_timeout_without_another_probe() {
        let c = fixture();
        let held = c.state.lock().unwrap();
        let deadline = Instant::now();
        let mut calls = 0;
        let result = acquire_metadata(Checkpoint::BeforeStop, deadline, || {
            calls += 1;
            probe_metadata(&c)
        });
        drop(held);
        assert!(result.err().unwrap().contains("observation_deadline"));
        assert_eq!(
            calls, 1,
            "expired budget was restarted for another acquisition"
        );
    }
    #[test]
    fn accepted_semantic_rejection_is_not_an_acquisition_retry() {
        let c = fixture();
        let (before, scope, settings) = oracle_spec::baseline();
        let mut calls = 0;
        let result = acquire_metadata(
            Checkpoint::BeforeStop,
            Instant::now() + Duration::from_secs(2),
            || {
                calls += 1;
                probe_metadata(&c)
            },
        );
        // This separately allocated terminal/Settings is intentionally NOT the
        // independent baseline: Ready availability grants no semantic authority.
        let value = result.ok().unwrap();
        assert!(
            compare_original(
                &before,
                &value.status,
                &scope,
                &settings,
                Checkpoint::BeforeStop
            )
            .is_err()
        );
        assert_eq!(calls, 1);
    }
}

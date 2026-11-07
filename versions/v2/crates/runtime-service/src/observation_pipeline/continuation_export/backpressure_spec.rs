//! Actual pending File writes; scalar observer evidence never owns a cursor.
use super::{
    fixtures::Fixture,
    native_fixture,
    native_support::FirstRejection,
    pipe_fixture::{FrameLayout, PREFIX_DRAIN_LIMIT, Pipe, Witness},
    *,
};
use crate::observation_pipeline::owner::continuation::{
    ParentCaptureHeader, codec::StateFrameRequest,
};
use std::{fs, time::Duration};
use v2_market_dataset::continuation::{
    CandidateFrameKind, CandidateScope, CandidateWriter, inspect_candidate_framing,
};
use v2_market_observation::ObservationFamily;

const ROWS: u64 = 65_536;
const CHILD: &str = "observation_pipeline::continuation_export::backpressure_spec::blocked_file_cancel_and_expiry_child";
#[derive(Clone, Copy, Debug)]
pub(super) enum Cause {
    Cancel,
    Expiry,
    ParentStop,
    SourceReset,
}

#[test]
fn blocked_file_cancel_and_expiry_use_owned_exact_native_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        panic!("parent must not execute pipe workload")
    });
}
#[test]
#[ignore = "only executed by its owned exact functional wrapper"]
fn blocked_file_cancel_and_expiry_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CHILD, || {
        run(Cause::Cancel);
        run(Cause::Expiry);
    });
}
struct Evidence {
    original: Status,
    terminal: Arc<TerminalOutcome>,
    rejection: FirstRejection,
    before: Witness,
    during: Witness,
    after: Witness,
    scope: CandidateScope,
    wire_end: usize,
    persisted_delta: u64,
    original_retired: bool,
}
fn active(c: &Control, serial: u64, deadline: Instant) -> Result<(), String> {
    loop {
        if !c.is_live() || c.receipt.read().is_some() || c.receipt.failure().has_failure() {
            return Err("ordinary child lost live/nonfailed authority during backpressure".into());
        }
        if let Some(s) = c.lock() {
            if matches!(
                s.status.phase,
                Phase::Complete | Phase::Failed | Phase::Quarantined
            ) {
                return Err("terminal export cannot prove an outstanding native write".into());
            }
            if !c.has_ownership()
                || !s
                    .active
                    .as_ref()
                    .is_some_and(|a| a.serial == serial && a.parent.load(Ordering::Acquire))
            {
                return Err("original pending-write claim was released or replaced".into());
            }
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("original claim observation deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn stopped_claim(c: &Control, serial: u64, deadline: Instant) -> Result<(), String> {
    loop {
        if let Some(s) = c.lock() {
            if !c.has_ownership()
                || s.active.as_ref().is_none_or(|a| a.serial != serial)
                || matches!(
                    s.status.phase,
                    Phase::Complete | Phase::Failed | Phase::Quarantined
                )
            {
                return Err("actual parent stop released original pending-write claim".into());
            }
            if !s.active.as_ref().unwrap().parent.load(Ordering::Acquire) {
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err("actual parent stop signal deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn encoded_layout(
    f: &Fixture,
    h: &ParentCaptureHeader,
    scope: &CandidateScope,
) -> Result<FrameLayout, String> {
    let root = f.root.join("frame-boundary-control-only");
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let mut writer = CandidateWriter::open(&root, f.settings.clone(), scope.clone())?;
    let mut sizes = [0usize; 4];
    let mut scratch = [0; CandidateWriter::MAX_STATE_PAYLOAD_BYTES];
    for (i, kind) in [
        CandidateFrameKind::OpenInterestState,
        CandidateFrameKind::ReferenceState,
        CandidateFrameKind::FamilyAdmissionState,
        CandidateFrameKind::ExecutedRpiState,
    ]
    .into_iter()
    .enumerate()
    {
        let before = fs::metadata(writer.path())
            .map_err(|e| e.to_string())?
            .len();
        <()>::try_from(StateFrameRequest {
            header: h,
            kind,
            writer: &mut writer,
            scratch: &mut scratch,
        })
        .map_err(|e| format!("actual frame encoding: {e:?}"))?;
        let after = fs::metadata(writer.path())
            .map_err(|e| e.to_string())?
            .len();
        sizes[i] = usize::try_from(after.checked_sub(before).ok_or("frame length regressed")?)
            .map_err(|e| e.to_string())?;
    }
    drop(writer);
    FrameLayout::new(sizes, ROWS as usize)
}
fn wait_witness(
    p: &mut Pipe,
    layout: &FrameLayout,
    c: &Control,
    serial: u64,
) -> Result<Witness, String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        active(c, serial, deadline)?;
        if let Some(witness) = p.witness(layout)? {
            return Ok(witness);
        }
        if let Some(status) = c.status() {
            if matches!(
                status.phase,
                Phase::Complete | Phase::Failed | Phase::Quarantined
            ) {
                return Err("export finished/failed before real partial-frame witness".into());
            }
        }
        let buffered = p.available()?;
        let accepted = p
            .data
            .len()
            .checked_add(buffered)
            .ok_or("accepted-byte overflow")?;
        if buffered > 0 && layout.position(accepted).is_none() && p.data.len() < PREFIX_DRAIN_LIMIT
        {
            p.drain_prefix_page()?;
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "unsupported/missing partial-frame backpressure; accepted={accepted}; buffered={buffered}"
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn persisted(f: &Fixture) -> Option<(u64, u64, bool, u64, u64, u64)> {
    let snapshot = f.pipeline.cache.try_snapshot()?;
    let family = snapshot
        .families
        .iter()
        .find(|r| r.family == ObservationFamily::ExecutedTrade)?;
    Some((
        family.observed,
        family.telemetry.recorder_records,
        family.telemetry.recorder_available,
        family.lost,
        family.telemetry.lineage_overflow,
        family.telemetry.recorder_drops,
    ))
}
fn original_terminal(c: &Control, old: &Status) -> Result<(Arc<TerminalOutcome>, bool), String> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(s) = c.lock() {
            if let Some(terminal) = s.terminal.as_ref() {
                if terminal.intent.serial > old.serial {
                    return Err("newer terminal replaced original before observation".into());
                }
                let retired = s.active.as_ref().is_none_or(|a| a.serial != old.serial)
                    && s.queued
                        .as_ref()
                        .is_none_or(|q| q.intent.serial != old.serial);
                if terminal.intent.serial == old.serial && retired {
                    return Ok((terminal.clone(), retired));
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("original session retirement/terminal deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn collect(f: &Fixture, p: &mut Pipe, cause: Cause) -> Result<Evidence, String> {
    p.adapter_control()?;
    let c = native_fixture::await_live_route(
        &f.settings,
        Instant::now() + Duration::from_secs(2),
        || {
            f.pipeline
                .cache
                .probe_for_test()
                .and_then(|probe| probe.export_route_for_test())
        },
    )?;
    c.install_file_for_test(p.take_writer()?).map_err(|file| {
        drop(file);
        "fresh pipe File refused".to_string()
    })?;
    let time_base = crate::now_us()
        .checked_sub(1_000_000)
        .ok_or("invalid input origin")?;
    let seed_deadline = Instant::now() + Duration::from_secs(5);
    let mut sent = 0;
    while sent < ROWS {
        let last = (sent + 4096).min(ROWS);
        native_fixture::send(f, sent + 1..=last, time_base)?;
        native_fixture::observed(f, last, seed_deadline)?;
        sent = last;
    }
    f.activate_base();
    let deadline = Instant::now() + Duration::from_secs(2);
    let original = loop {
        if let Some(status) = c.status() {
            if status.phase == Phase::Streaming && status.path.is_some() {
                break status;
            }
            if matches!(
                status.phase,
                Phase::Complete | Phase::Failed | Phase::Quarantined
            ) {
                return Err("native export did not enter original streaming scope".into());
            }
        }
        if Instant::now() >= deadline {
            return Err("streaming setup deadline".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let probe = f
        .pipeline
        .cache
        .probe_for_test()
        .ok_or("missing parent probe")?;
    let header = probe
        .take_parent_header()?
        .ok_or("missing genuine first parent capture")?;
    if !Arc::ptr_eq(&header.settings, &f.settings)
        || !Arc::ptr_eq(&original.settings, &f.settings)
        || original.capture.as_deref() != Some(&f.capture)
        || original.fence != Some(header.fence)
        || header
            .rpi
            .domain
            .is_none_or(|d| d.retained_samples != ROWS as usize || d.last_sequence != Some(ROWS))
    {
        return Err("original pipe capture/Settings/F/retained range mismatch".into());
    }
    let scope = CandidateScope {
        capture: f.capture.clone(),
        fence: header.fence,
        admitted_at_us: header.admitted_at_us,
        expected_rpi_rows: ROWS as u32,
    };
    let layout = encoded_layout(f, &header, &scope)?;
    let before = wait_witness(p, &layout, &c, original.serial)?;
    let baseline = persisted(f)
        .ok_or("missing pre-progress recorder counter")?
        .1;
    native_fixture::send(f, ROWS + 1..=ROWS + 128, time_base)?;
    native_fixture::observed(f, ROWS + 128, Instant::now() + Duration::from_secs(2))?;
    let progress_deadline = Instant::now() + Duration::from_secs(2);
    let persisted_delta = loop {
        if let Some((observed, count, available, lost, overflow, drops)) = persisted(f) {
            if lost != 0 || overflow != 0 || drops != 0 {
                return Err(
                    "parent/ordinary persistence lost data while export was blocked".into(),
                );
            }
            if observed == ROWS + 128
                && available
                && count >= baseline.checked_add(128).ok_or("recorder count overflow")?
            {
                break count - baseline;
            }
        }
        if Instant::now() >= progress_deadline {
            return Err("ordinary persistence did not progress while blocked".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    active(&c, original.serial, Instant::now() + Duration::from_secs(2))?;
    let during = p
        .witness(&layout)?
        .ok_or("backpressure disappeared during parent progress")?;
    if before != during {
        return Err("pipe accepted bytes while witness interval was frozen".into());
    }
    match cause {
        Cause::Cancel => c.cancel(),
        Cause::Expiry => std::thread::sleep(Duration::from_millis(2050)),
        Cause::ParentStop => f.request_stop()?,
        Cause::SourceReset => {
            super::native_stop_reset_spec::request_reset(f, time_base, ROWS + 129)?;
        }
    }
    if matches!(cause, Cause::ParentStop) {
        stopped_claim(&c, original.serial, Instant::now() + Duration::from_secs(2))?;
    } else {
        active(&c, original.serial, Instant::now() + Duration::from_secs(2))?;
    }
    let after = p
        .witness(&layout)?
        .ok_or("original claim stopped facing backpressure")?;
    if after != before {
        return Err("pending write advanced before controlled unblock".into());
    }
    if probe.take_parent_header()?.is_some() {
        return Err("another parent prefix was constructed before original retirement".into());
    }
    let candidates = fs::read_dir(f.root.join("companion"))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join("state.candidate").is_file())
        .count();
    if candidates != 1 {
        return Err("second candidate prefix before actual original write returned".into());
    }
    p.drain_to_eof(Instant::now() + Duration::from_secs(2))?;
    let (terminal, original_retired) = original_terminal(&c, &original)?;
    let rejection = c
        .rejection
        .snapshot()?
        .ok_or("original first rejection was not recorded")?;
    if (!matches!(cause, Cause::ParentStop) && !c.is_live()) || c.receipt.failure().has_failure() {
        return Err("ordinary child failed during original session retirement".into());
    }
    drop(c);
    Ok(Evidence {
        original,
        terminal,
        rejection,
        before,
        during,
        after,
        scope,
        wire_end: layout.end,
        persisted_delta,
        original_retired,
    })
}
pub(super) fn run(cause: Cause) {
    let mut fixture = Fixture::start_deferred(match cause {
        Cause::Cancel => "pipe-cancel",
        Cause::Expiry => "pipe-expiry",
        Cause::ParentStop => "pipe-parent-stop",
        Cause::SourceReset => "pipe-source-reset",
    });
    let mut pipe = None;
    let proof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pipe = Some(Pipe::new()?);
        collect(&fixture, pipe.as_mut().unwrap(), cause)
    }));
    // Retained outside proof catch: every error/unwind unblocks before finish.
    let drain = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pipe.as_mut().map_or(Ok(()), |p| {
            p.drain_to_eof(Instant::now() + Duration::from_secs(2))
        })
    }));
    let normal = matches!(&drain, Ok(Ok(())));
    if !normal {
        if let Some(p) = pipe.as_mut() {
            p.emergency_release();
        }
    }
    let joined = fixture.finish();
    let primary = match &proof {
        Ok(Err(reason)) => Some(reason.as_str()),
        Err(_) => Some("original proof panic retained"),
        Ok(Ok(_)) => None,
    };
    let cleanup_error = match &drain {
        Ok(Err(reason)) => Some(reason.as_str()),
        Err(_) => Some("drain panic retained"),
        Ok(Ok(())) => None,
    };
    eprintln!(
        "NATIVE_BACKPRESSURE_CLEANUP cause={cause:?} primary={primary:?} drain={cleanup_error:?} normal={normal} joined={joined} retained_bytes={} artifacts={}",
        pipe.as_ref().map_or(0, |p| p.data.len()),
        fixture.root.display()
    );
    if let Some(p) = pipe.as_ref() {
        fs::write(fixture.root.join("actual-pipe-frames.partial"), &p.data)
            .expect("retain actual partial frame evidence");
    }
    assert!(
        joined,
        "actual native cleanup unconfirmed after pipe unblock; normal={normal}; artifacts={}",
        fixture.root.display()
    );
    assert!(
        normal,
        "emergency endpoint release is not normal cleanup proof; artifacts={}",
        fixture.root.display()
    );
    let e = proof
        .unwrap()
        .expect("actual backpressure characterization failed");
    let p = pipe.as_ref().unwrap();
    assert!(!p.emergency && e.original_retired);
    assert_eq!(e.before, e.during);
    assert_eq!(e.before, e.after);
    assert!(e.before.frame.0 < e.before.accepted && e.before.accepted < e.before.frame.1);
    assert!(p.data.len() >= e.before.accepted && p.data.len() < e.wire_end);
    assert_eq!(e.terminal.intent.serial, e.original.serial);
    assert_eq!(e.terminal.fence, e.original.fence);
    assert_eq!(e.terminal.path, e.original.path);
    assert_eq!(e.terminal.intent.capture, e.original.capture.unwrap());
    assert!(Arc::ptr_eq(&e.terminal.intent.settings, &fixture.settings));
    assert_eq!(
        e.terminal.failure.as_str(),
        if matches!(cause, Cause::SourceReset) {
            "original export cursor invalid"
        } else {
            "export cancelled, expired or superseded"
        }
    );
    assert_eq!(e.rejection.serial, e.original.serial);
    match cause {
        Cause::Cancel => {
            assert_eq!(e.rejection.guard, "cancel-authority");
            assert_eq!(e.rejection.cursor, None);
            assert!(
                e.rejection.checked_at < e.rejection.deadline,
                "expiry cannot stand in for cancellation"
            );
            assert!(
                e.rejection
                    .cancellation
                    .is_some_and(|(alive, generation)| alive
                        && generation.is_some_and(|g| g > e.original.serial))
            );
        }
        Cause::Expiry => {
            assert_eq!(e.rejection.guard, "deadline");
            assert!(e.rejection.checked_at >= e.rejection.deadline);
            assert_eq!(e.rejection.cancellation, None);
            assert_eq!(e.rejection.cursor, None);
        }
        Cause::ParentStop => {
            assert_eq!(e.rejection.guard, "parent-running");
            assert!(e.rejection.checked_at < e.rejection.deadline);
            assert_eq!(e.rejection.cancellation, None);
            assert_eq!(e.rejection.cursor, None);
        }
        Cause::SourceReset => {
            assert_eq!(e.rejection.guard, "cursor");
            assert!(e.rejection.checked_at < e.rejection.deadline);
            assert_eq!(
                e.rejection.cancellation,
                Some((true, Some(e.original.serial)))
            );
            assert_eq!(
                e.rejection.cursor,
                Some(v2_market_observation::RpiContinuationError::Reset)
            );
        }
    }
    let path = e.original.path.unwrap();
    assert!(
        inspect_candidate_framing(&path, fixture.settings.clone(), &e.scope).is_err(),
        "redirected prefix is never a healthy candidate"
    );
    eprintln!(
        "NATIVE_BACKPRESSURE cause={cause:?} original_serial={} accepted={} partial_frame={:?} calibrated={} drained_prefix={} wire_bytes={} parent_progress=128 persisted_delta={} original_retired=true normal_eof=true joined=true artifacts={}",
        e.rejection.serial,
        e.before.accepted,
        e.before.frame,
        p.calibrated,
        e.before.accepted - e.before.buffered,
        p.data.len(),
        e.persisted_delta,
        fixture.root.display()
    );
}

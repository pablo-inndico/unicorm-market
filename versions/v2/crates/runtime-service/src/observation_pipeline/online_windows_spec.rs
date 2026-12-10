//! Actual online-owner characterization with no recording or old-session restore.
use super::completion::JoinDisposition;
use super::*;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    path::Path,
    time::{Duration, Instant},
};
use v2_market_observation::{LimitationCode, ObservationFamily, OpenInterestObservationSnapshot};
use v2_runtime_core::{SettingsCandidate, SettingsPort};
type OiSource = crate::market_worker_open_interest::slot::CurrentOiSource<()>;
static NEXT: AtomicU64 = AtomicU64::new(1);
fn until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready() {
        assert!(Instant::now() < deadline, "online fixture phase expired");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn with_online(
    root: &Path,
    proof: impl FnOnce(&ObservationPipeline, &SharedSettingsSnapshot, &OiSource),
) {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    crate::online_settings::stage_memory_only(&mut candidate);
    candidate.observation_policy.current_open_interest_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    let settings = port.apply(candidate).unwrap();
    let base = CaptureFixture::new(
        &settings,
        Arc::new(RwLock::new(
            crate::evidence_recorder::empty_recorder_status(),
        )),
    );
    let mut pipeline =
        ObservationPipeline::with_recording_root_and_status(root.to_owned(), base.link());
    assert!(pipeline.enable_publication_probe_for_test(settings.clone()));
    let mut retained = None;
    let result = catch_unwind(AssertUnwindSafe(|| {
        until(|| {
            let _ = pipeline.apply_settings(settings.clone());
            if let Ok(current) = pipeline.active.try_read()
                && let Some(active) = current.as_ref().and_then(|p| p.active.as_ref())
                && retained.is_none()
            {
                retained = Some((
                    active.completion.clone(),
                    active.actor.receipt().clone(),
                    active.child.receipt().clone(),
                ));
            }
            pipeline.ordinary_ready_for_test(&settings)
        });
        let (_, _, child) = retained.as_ref().unwrap();
        until(|| matches!(child.read(), Some(JoinDisposition::NotSpawned(Ok(())))));
        assert!(
            pipeline
                .cache
                .probe_for_test()
                .unwrap()
                .export_route_for_test()
                .is_none(),
            "recording-disabled owner created a File export route"
        );
        assert!(Arc::ptr_eq(
            &pipeline.active.read().unwrap().as_ref().unwrap().settings,
            &settings
        ));
        let source = crate::market_worker_open_interest::slot::start_source(
            settings.clone(),
            || Ok(()),
            || pipeline.advance_current_open_interest_generation(),
        )
        .unwrap()
        .unwrap();
        proof(&pipeline, &settings, &source);
    }));
    // Retain exact completion metadata outside proof catches; stop the actual owner.
    let cleanup = catch_unwind(AssertUnwindSafe(|| {
        let mut disabled = SettingsCandidate::minimal("BTCUSDT");
        crate::online_settings::stage_memory_only(&mut disabled);
        let disabled = port.apply(disabled).unwrap();
        until(|| {
            let _ = pipeline.apply_settings(disabled.clone());
            retained
                .as_ref()
                .is_none_or(|(completion, _, _)| completion.finished())
        });
        if let Some((completion, parent, child)) = retained.as_ref() {
            assert!(completion.finished());
            assert!(
                matches!(parent.read(), Some(JoinDisposition::Joined(exit)) if exit.cleanup_complete())
            );
            assert!(matches!(
                child.read(),
                Some(JoinDisposition::NotSpawned(Ok(())))
            ));
        }
    }));
    if let Err(payload) = cleanup {
        resume_unwind(payload);
    }
    if let Err(payload) = result {
        resume_unwind(payload);
    }
}
fn oi(
    p: &ObservationPipeline,
    s: &SharedSettingsSnapshot,
    producer: &OiSource,
    sequence: u64,
    time: u64,
    value: f64,
) {
    let parsed = crate::observation_pipeline_spec::online_point_fixture_spec::open_interest(
        s, sequence, time, value,
    );
    let captured = producer.capture_with_time(parsed).unwrap();
    let time = captured.time_evidence();
    let (event, binding) = captured.into_parts();
    assert_eq!(
        p.try_publish_accepted_open_interest(&event, binding, time, s),
        ingress::IngressOutcome::Accepted
    );
}
fn current(p: &ObservationPipeline, sequence: u64) -> OpenInterestObservationSnapshot {
    let mut result = None;
    until(|| {
        result = p.snapshot().and_then(|s| s.open_interest);
        result.is_some_and(|v| {
            v.current
                .is_some_and(|c| c.identity.provider_sequence == sequence)
        })
    });
    result.unwrap()
}
#[test]
fn memory_windows_compute_current_oi_and_restart_without_restoring_old_session_state() {
    let root = std::env::temp_dir().join(format!(
        "v2-memory-windows-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let sentinel = root.join("state.candidate");
    fs::write(&sentinel, b"old invalid archive must not seed online state").unwrap();
    with_online(&root, |p, s, producer| {
        assert!(!s.candidate().dataset_policy.enabled);
        assert!(!s.candidate().observation_policy.companion_recording_enabled);
        let time = crate::now_us() - 10_000;
        let mark = crate::observation_pipeline_spec::online_point_fixture_spec::mark(s, time);
        assert_eq!(
            p.try_publish_accepted_mark(&mark.event, mark.mark, mark.source_time, s),
            ingress::IngressOutcome::Accepted
        );
        // Different family lanes need an actual completed mark unit, not an
        // assumption that provider timestamps impose parent scheduling order.
        until(|| {
            p.snapshot().is_some_and(|snapshot| {
                snapshot
                    .families
                    .iter()
                    .any(|f| f.family == ObservationFamily::ReferencePrice && f.observed == 1)
            })
        });
        oi(p, s, producer, 1, time, 100.0);
        assert!(current(p, 1).relative_change.value.is_none());
        oi(p, s, producer, 2, time + 1_000, 110.0);
        let view = current(p, 2);
        assert!((view.relative_change.value.unwrap() - 0.1).abs() < 1e-12);
        assert_eq!(view.marked_quote_amount.value, Some(11_000.0));
        assert!(view.marked_inputs.is_some());
        let fact = view.current.unwrap();
        assert_eq!(fact.identity.source.settings_revision, s.revision());
        assert_eq!(fact.identity.source.settings_fingerprint, s.fingerprint());
        assert_eq!(
            fact.identity.receive_time_us - fact.identity.event_time_us,
            5
        );
        assert!(
            fact.limitations
                .contains(LimitationCode::ProviderUnitNotExplicit)
        );
        let snap = p.snapshot().unwrap();
        let family = snap
            .families
            .iter()
            .find(|f| f.family == ObservationFamily::CurrentOpenInterest)
            .unwrap();
        assert_eq!(family.observed, 2);
        assert!(!family.telemetry.recorder_available);
    });
    with_online(&root, |p, s, producer| {
        until(|| p.snapshot().is_some());
        assert!(
            p.snapshot()
                .unwrap()
                .open_interest
                .is_none_or(|v| v.current.is_none())
        );
        oi(p, s, producer, 1, crate::now_us() - 10_000, 50.0);
        let fresh = current(p, 1);
        assert_eq!(fresh.current.unwrap().open_interest_base, 50.0);
        assert!(fresh.relative_change.value.is_none());
        assert!(
            fresh.marked_quote_amount.value.is_none(),
            "old mark survived cold start"
        );
    });
    assert_eq!(
        fs::read(&sentinel).unwrap(),
        b"old invalid archive must not seed online state"
    );
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        1,
        "online path wrote an archive"
    );
    // No reader/recorder/export actor is constructed on this path: child is
    // actually NotSpawned and export route absent, rather than inferred from bytes.
}

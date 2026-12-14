use super::*;
use crate::fixture::Harness;
use std::sync::{Arc, Mutex, RwLock};
use v2_analysis_contracts::*;
use v2_runtime_core::*;
#[test]
fn owner_publication_is_bounded_and_never_guesses_old_window_generation() {
    let raw = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
    let reader = analysis_provider::NativeReader::new(raw);
    let mut owner = analysis_provider::NativeOwner::new(reader.clone());
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.book_analysis.enabled = true;
    let s = SettingsPort::new().apply(c).unwrap();
    owner.invalidate();
    assert!(reader.read(&s, 1000).is_none());
    assert!(reader.token() > 0);
}
#[test]
fn disabled_existing_lane_does_not_create_an_alternative_pipeline() {
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let raw = Arc::new(RwLock::new(EvidenceSnapshot::unavailable()));
    let reader = analysis_provider::NativeReader::new(raw);
    let mut lane = composition::CompositionLane::new(cache.clone(), reader);
    lane.tick(lane::Capture::Disabled, 1000, || None);
    let c = cache.lock().unwrap();
    assert!(c.analysis.is_none());
    assert_eq!(c.status, "DISABLED");
}

#[test]
fn actual_native_owners_feed_one_shared_result_and_certify_only_purged_history() {
    let mut h = Harness::new();
    h.step(0);
    let early = h.reader.read(&h.settings, h.now).unwrap();
    assert_eq!(
        early
            .input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .window_generation,
        None
    );
    let i = h.warm();
    let native = h.reader.read(&h.settings, h.now).unwrap();
    assert_eq!(
        native
            .input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .window_generation,
        Some(i.market.source_generation)
    );
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let authority = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(authority.clone()));
    let c = cache.lock().unwrap();
    let result = c.analytical(&authority, h.now).unwrap();
    assert!(Arc::ptr_eq(&result.settings, &h.settings));
    assert!(Arc::ptr_eq(&result.thesis.selection.input, &result.input));
    assert!(Arc::ptr_eq(&result.explanation.input, &result.input));
    assert!(Arc::ptr_eq(result.opportunity.settings(), &h.settings));
    assert_eq!(result.thesis.agreement, ThesisAgreement::BidHeavyWithBuys);
    assert_eq!(result.opportunity.reason(), InputReason::NotAdmitted);
    assert!(result.opportunity.estimate().is_none());
}

#[test]
fn publication_and_loss_fences_revoke_old_cache_without_waiting_for_worker() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i.clone()), h.now, || Some(a.clone()));
    h.owner.begin();
    assert!(h.reader.read(&h.settings, h.now).is_none());
    assert!(
        cache
            .lock()
            .unwrap()
            .analytical(&h.authority(&i), h.now)
            .is_err()
    );
    h.owner.finish(&h.stage, h.now, true);
    let held = h.reader.revoke();
    assert!(h.reader.read(&h.settings, h.now).is_none());
    drop(held);
    assert!(h.reader.read(&h.settings, h.now).is_none());
    assert!(
        cache
            .lock()
            .unwrap()
            .analytical(&h.authority(&i), h.now)
            .is_err()
    );
}

#[test]
fn late_panicked_and_superseded_work_never_commits_or_revives_as_a_duplicate() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    lane.tick_with(
        lane::Capture::Input(i.clone()),
        h.now,
        v2_market_analysis::compose_unadmitted,
        || 20001,
        || Some(a.clone()),
    );
    assert!(cache.lock().unwrap().analysis.is_none());
    lane.tick(lane::Capture::Input(i.clone()), h.now + 1, || {
        Some(a.clone())
    });
    assert!(
        cache.lock().unwrap().analysis.is_none(),
        "a late identical frame must not revive"
    );
    let i = h.step(1000);
    let a = h.authority(&i);
    lane.tick_with(
        lane::Capture::Input(i.clone()),
        h.now,
        |_, _| panic!("injected composition fault"),
        || 1,
        || Some(a.clone()),
    );
    assert_eq!(cache.lock().unwrap().analysis_status, "FAULT");
    let i = h.step(1001);
    let mut a = h.authority(&i);
    a.source.sequence += 1;
    lane.tick(lane::Capture::Input(i), h.now, || Some(a));
    assert!(cache.lock().unwrap().analysis.is_none());
}

#[test]
fn cache_contention_and_settings_replacement_do_not_retain_wrong_authority() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let held = cache.lock().unwrap();
    let start = std::time::Instant::now();
    lane.tick(lane::Capture::Input(i.clone()), h.now, || {
        Some(h.authority(&i))
    });
    assert!(start.elapsed().as_millis() < 100);
    drop(held);
    let a = h.authority(&i);
    lane.tick(lane::Capture::Input(i), h.now, || Some(a.clone()));
    let mut different = a.clone();
    different.settings = Arc::new((*a.settings).clone());
    assert_eq!(
        cache
            .lock()
            .unwrap()
            .analytical(&different, h.now)
            .unwrap_err(),
        InputReason::ForeignSettings
    );
    lane.tick(lane::Capture::Disabled, h.now + 1, || None);
    assert!(cache.lock().unwrap().analysis.is_none());
}

#[test]
fn a_blocked_analytical_job_does_not_block_real_canonical_ingestion_or_supervision() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let a = h.authority(&i);
    let now = h.now;
    let (started, ready) = std::sync::mpsc::sync_channel(1);
    let (release, blocked) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        lane.tick_with(
            lane::Capture::Input(i),
            now,
            |input, c| {
                started.send(()).unwrap();
                blocked
                    .recv_timeout(std::time::Duration::from_secs(2))
                    .unwrap();
                v2_market_analysis::compose_unadmitted(input, c)
            },
            || 20001,
            || Some(a),
        )
    });
    ready
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    let mut runtime = SessionRuntime::new(SettingsPort::new(), 1);
    let start = std::time::Instant::now();
    for n in 1..=500 {
        runtime.accept_market_event(n, n, n).unwrap();
        runtime.supervise_open_positions_at(n);
    }
    assert_eq!(runtime.canonical_revision(), 500);
    assert_eq!(runtime.supervision().ticks, 500);
    eprintln!(
        "COMPOSITION_ISOLATION canonical=500 supervision=500 wall_us={}",
        start.elapsed().as_micros()
    );
    release.send(()).unwrap();
    worker.join().unwrap();
    assert!(cache.lock().unwrap().analysis.is_none());
}

#[test]
fn completion_clock_and_existing_cache_metrics_are_bounded() {
    let mut h = Harness::new();
    let i = h.warm();
    let cache = Arc::new(Mutex::new(cache::LaneCache::default()));
    let mut lane = composition::CompositionLane::new(cache.clone(), h.reader.clone());
    let mut a = h.authority(&i);
    a.assessed_at_us = h.now - 1;
    lane.tick(lane::Capture::Input(i), h.now, || Some(a));
    assert!(
        cache.lock().unwrap().analysis.is_none(),
        "completion cannot precede dispatch"
    );
    let start = std::time::Instant::now();
    let mut durations = v2_runtime_core::LatencyWindow::new(128);
    for k in 1000..1128 {
        let i = h.step(k);
        let a = h.authority(&i);
        let now = h.now;
        let t = std::time::Instant::now();
        lane.tick(lane::Capture::Input(i), now, || Some(a.clone()));
        durations.observe(t.elapsed().as_micros() as u64);
        let c = cache.lock().unwrap();
        let v = c.analytical(&a, now).unwrap();
        assert!(c.analysis_owned_bytes <= ANALYSIS_TOTAL_BYTES);
        assert!(c.analysis_owned_bytes >= v.requested_bytes);
        assert_eq!(c.dispatch_age_us, Some(0));
        assert!(c.analysis_latency.count <= 64);
    }
    assert!(start.elapsed().as_secs() < 20);
    let c = cache.lock().unwrap();
    assert_eq!(c.analysis_latency.count, 64);
    let d = durations.distribution();
    eprintln!(
        "COMPOSITION_COHORT turns=128 p50_us={} p95_us={} p99_us={} max_us={} wall_us={} ownership_bytes={}",
        d.p50_us.unwrap(),
        d.p95_us.unwrap(),
        d.p99_us.unwrap(),
        d.max_us.unwrap(),
        start.elapsed().as_micros(),
        c.analysis_owned_bytes
    );
}

#[test]
fn full_settings_rebind_revokes_native_certificates_without_resetting_base() {
    let mut h = Harness::new();
    h.warm();
    let old = h.settings.clone();
    h.settings = Arc::new((*old).clone());
    let stage_revision = h.stage.snapshot().revision;
    h.stage.apply_settings_snapshot(h.settings.clone());
    h.context.apply_settings_snapshot(h.settings.clone());
    h.step(1000);
    let n = h.reader.read(&h.settings, h.now).unwrap();
    assert!(h.reader.read(&old, h.now).is_none());
    assert!(Arc::ptr_eq(&n.input.settings, &h.settings));
    assert!(
        n.input
            .context
            .as_ref()
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .window_generation
            .is_none()
    );
    assert!(h.stage.snapshot().revision >= stage_revision);
}

#[test]
fn overlarge_native_copy_is_refused_before_cloning_or_retention() {
    let mut h = Harness::new();
    h.warm();
    h.raw.write().unwrap().executed_flow.limitation = "x".repeat(128 * 1024 + 1);
    assert!(h.reader.read(&h.settings, h.now).is_none());
}

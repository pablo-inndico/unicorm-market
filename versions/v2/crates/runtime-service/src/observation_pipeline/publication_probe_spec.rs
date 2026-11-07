use super::super::status::ObservationCache;
use super::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap()
}

#[test]
fn real_cache_read_preserves_delayed_instead_of_collapsing_it_to_empty() {
    let pipeline = ObservationPipeline::new();
    assert!(matches!(
        pipeline.snapshot_read_for_test(),
        SnapshotRead::Empty
    ));
    let delayed = pipeline.with_cache_write_lock(|| {
        matches!(pipeline.snapshot_read_for_test(), SnapshotRead::Delayed)
    });
    drop(pipeline);
    assert!(delayed, "a busy cache is not an empty cache");
}

#[test]
fn real_cache_publication_updates_the_shared_probe_after_commit() {
    let s = settings();
    let mut cache = ObservationCache::new();
    let probe = cache.attach_probe(s.clone()).unwrap();
    let actor = cache.begin_activation(1);
    assert!(actor.publish(Arc::new(ObservationSnapshot::empty(
        s.revision(),
        s.fingerprint(),
        1
    ))));
    let stats = probe.statistics().unwrap();
    assert_eq!((stats.attempts, stats.publications), (1, 1));
}

#[test]
fn progress_observation_never_locks_the_note_sink_or_fabricates_an_attempt() {
    let s = settings();
    let probe = PublicationProbe::new(s.clone());
    probe.attempt(
        1,
        &ObservationSnapshot::empty(s.revision(), s.fingerprint(), 1),
    );
    let held = probe.data.lock().unwrap();
    let observed = probe.attempt_progress.load(Ordering::Acquire);
    drop(held);
    assert_eq!(
        observed, 1,
        "mirror represents a successfully recorded attempt"
    );
    assert_eq!(probe.faults.load(Ordering::Relaxed), 0);
    let held = probe.data.lock().unwrap();
    probe.attempt(
        1,
        &ObservationSnapshot::empty(s.revision(), s.fingerprint(), 1),
    );
    drop(held);
    assert_eq!(probe.attempt_progress.load(Ordering::Acquire), 1);
    assert_eq!(probe.faults.load(Ordering::Relaxed), 1);
}

fn poll<T>(mut read: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if let Some(value) = read() {
            return Some(value);
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn trade(s: &SharedSettingsSnapshot) -> v2_runtime_core::MarketEvent {
    use v2_runtime_core::*;
    MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: SourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence: 77,
            event_time_us: 1000,
            receive_time_us: 1005,
            source_revision: s.revision(),
            source_fingerprint: s.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 100.25,
        quantity: 2.5,
    })
}

#[test]
fn actual_ordinary_completes_while_a_retained_reader_prevents_publication() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    let s = SettingsPort::new().apply(candidate).unwrap();
    let mut pipeline = ObservationPipeline::new();
    assert!(pipeline.enable_publication_probe_for_test(s.clone()));
    let probe = pipeline.cache.probe_for_test().unwrap();
    assert!(pipeline.apply_settings(s.clone()));
    assert!(poll(|| pipeline.snapshot()).is_some(), "initial snapshot");
    let (admission, held) = pipeline.cache.with_read_lock_for_test(|| {
        let admission = pipeline.try_publish_accepted_with_companion(&trade(&s), None, &s);
        let before = probe.attempt_progress.load(Ordering::Acquire);
        let attempts = poll(|| {
            let value = probe.attempt_progress.load(Ordering::Acquire);
            // A single owner has already returned from a prior unsuccessful
            // attempt before entering its second publication after admission.
            before.checked_add(2).filter(|n| value >= *n).map(|_| value)
        });
        (admission, attempts)
    });
    let published = poll(|| {
        let snapshot = pipeline.snapshot()?;
        snapshot
            .families
            .iter()
            .any(|f| f.family == ObservationFamily::ExecutedTrade && f.observed == 1)
            .then_some(())
    })
    .is_some();
    let completion = pipeline.active_completion();
    drop(pipeline);
    let joined = poll(|| completion.finished().then_some(())).is_some();
    assert!(
        joined && published,
        "release must permit publication and actual cleanup"
    );
    assert_eq!(admission, super::super::ingress::IngressOutcome::Accepted);
    let attempts = held.expect("actual unsuccessful publication attempts under a retained reader");
    // No observer locks the note sink until the actual owner is joined.
    let held = probe.statistics().unwrap();
    assert!(held.attempts >= attempts && held.publications >= 2);
    assert!(!held.mixed && !held.saturated);
    assert!(
        held.ordinary_units >= 1,
        "whole ordinary completion is independently recorded: {held:?}"
    );
    assert!(held.last_fence.is_some(), "actual completed parent fence");
    assert_eq!(
        probe.faults.load(Ordering::Relaxed),
        0,
        "controlled evidence must be complete"
    );
}

#[test]
fn attachment_rejects_old_aliases_and_installed_plans_but_new_clones_share_the_full_arc() {
    let s = settings();
    let mut cache = ObservationCache::new();
    let old = cache.clone();
    assert!(cache.attach_probe(s.clone()).is_none());
    drop(old);
    let probe = cache.attach_probe(s.clone()).unwrap();
    assert!(Arc::ptr_eq(&probe.settings, &s));
    assert!(Arc::ptr_eq(
        &cache.clone().probe_for_test().unwrap(),
        &probe
    ));
    let mut pipeline = ObservationPipeline::new();
    assert!(pipeline.cache.probe_for_test().is_none());
    let old = pipeline.clone();
    assert!(!pipeline.enable_publication_probe_for_test(s.clone()));
    drop(old);
    assert!(pipeline.apply_settings(s.clone()));
    assert!(!pipeline.enable_publication_probe_for_test(s));
}

#[test]
fn read_trace_keeps_empty_busy_missing_family_zero_and_one_separate() {
    let s = settings();
    let mut trace = ReadTrace::default();
    trace.record(&SnapshotRead::Delayed);
    trace.record(&SnapshotRead::Empty);
    trace.record(&SnapshotRead::Snapshot(Arc::new(
        ObservationSnapshot::empty(1, 1, 1),
    )));
    let mut snapshot = ObservationSnapshot::empty(s.revision(), s.fingerprint(), 1);
    snapshot.families = super::super::initial_families(&s).into_boxed_slice();
    trace.record(&SnapshotRead::Snapshot(Arc::new(snapshot.clone())));
    assert_eq!(trace.last_observed, Some(0));
    snapshot
        .families
        .iter_mut()
        .find(|f| f.family == ObservationFamily::ExecutedTrade)
        .unwrap()
        .observed = 1;
    trace.record(&SnapshotRead::Snapshot(Arc::new(snapshot)));
    assert_eq!((trace.counts, trace.last_observed), ([1, 1, 1, 2], Some(1)));
}

#[test]
fn mixed_settings_or_epoch_never_merge_progress_and_missing_clock_stays_unknown() {
    let s = settings();
    let probe = PublicationProbe::new(s.clone());
    probe.ordinary(1, &s, None);
    let stats = probe.statistics().unwrap();
    assert_eq!(stats.ordinary_units, 1);
    assert!(stats.last_fence.is_none());
    probe.ordinary(1, &Arc::new((*s).clone()), None);
    assert!(probe.statistics().unwrap().mixed);
    assert_eq!(probe.statistics().unwrap().ordinary_units, 1);
    let probe = PublicationProbe::new(s.clone());
    let snapshot = ObservationSnapshot::empty(s.revision(), s.fingerprint(), 1);
    probe.attempt(1, &snapshot);
    probe.attempt(2, &snapshot);
    let stats = probe.statistics().unwrap();
    assert!(stats.mixed);
    assert_eq!(stats.attempts, 1);
}

#[test]
fn busy_and_poisoned_probe_are_incomplete_and_never_block_actual_cache_commit() {
    let s = settings();
    let mut cache = ObservationCache::new();
    let probe = cache.attach_probe(s.clone()).unwrap();
    let actor = cache.begin_activation(1);
    let snapshot = Arc::new(ObservationSnapshot::empty(s.revision(), s.fingerprint(), 1));
    let held = probe.data.lock().unwrap();
    let committed = actor.publish(snapshot.clone());
    drop(held);
    assert!(committed && Arc::ptr_eq(&cache.try_snapshot().unwrap(), &snapshot));
    assert_eq!(probe.faults.load(Ordering::Relaxed), 1);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _held = probe.data.lock().unwrap();
        panic!("controlled probe poison");
    }));
    assert!(actor.publish(snapshot));
    assert!(probe.statistics().is_none());
    assert_eq!(probe.faults.load(Ordering::Relaxed), 3);
}

#[test]
fn saturation_and_escaped_failure_output_keep_their_declared_bounds() {
    let s = settings();
    let probe = PublicationProbe::new(s.clone());
    probe.data.lock().unwrap().attempts = u64::MAX;
    probe.attempt(
        1,
        &ObservationSnapshot::empty(s.revision(), s.fingerprint(), 1),
    );
    let stats = probe.statistics().unwrap();
    assert!(stats.saturated);
    assert_eq!(stats.attempts, u64::MAX);
    let reason = super::super::completion::BoundedFailure::new(&"\u{7f}".repeat(2048));
    let active = PlanEvidence::Active {
        closed: false,
        finished: false,
        failures: Box::new([FailureRead::Ready(reason); 3]),
    };
    let output = bounded(format_args!("{active:?}"));
    assert!(output.len() <= 16_384 && output.ends_with("...[TRUNCATED]"));
    assert!(std::mem::size_of::<PublicationProbe>() + std::mem::size_of::<Statistics>() <= 512);
}

#[test]
fn evidence_preserves_no_plan_pending_busy_and_wrong_settings_without_inventing_progress() {
    let s = settings();
    let mut pipeline = ObservationPipeline::new();
    assert!(pipeline.enable_publication_probe_for_test(s.clone()));
    let empty = pipeline.publication_evidence_for_test(&ReadTrace::default());
    assert!(empty.contains("plan=Empty") && empty.contains("epoch: None"));
    let delayed = {
        let _held = pipeline.active.write().unwrap();
        pipeline.publication_evidence_for_test(&ReadTrace::default())
    };
    assert!(delayed.contains("plan=Delayed"));
    let mut active = pipeline.active.write().unwrap();
    *active = Some(super::super::InstalledPlan {
        settings: s,
        active: None,
        acknowledgements: 0,
        gap_mask: 0,
        pending_reason: None,
    });
    drop(active);
    let pending = pipeline.publication_evidence_for_test(&ReadTrace::default());
    assert!(pending.contains("plan=Pending") && pending.contains("epoch: None"));
    pipeline.active.write().unwrap().as_mut().unwrap().settings = settings();
    assert!(
        pipeline
            .publication_evidence_for_test(&ReadTrace::default())
            .contains("mixed: true")
    );
}

use super::*;

#[test]
#[ignore = "lifecycle diagnostic: std main completion is not native thread teardown"]
fn native_join_after_main_finish_can_wait_on_thread_local_drop() {
    use std::{cell::RefCell, sync::mpsc};
    struct HeldDrop {
        entered: mpsc::SyncSender<()>,
        release: mpsc::Receiver<()>,
    }
    impl Drop for HeldDrop {
        fn drop(&mut self) {
            let _ = self.entered.send(());
            let _ = self.release.recv();
        }
    }
    thread_local! {
        static TEARDOWN: RefCell<Option<HeldDrop>> = const { RefCell::new(None) };
    }
    let (entered, wait_entered) = mpsc::sync_channel(1);
    let (release, wait_release) = mpsc::sync_channel(1);
    struct Release(mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    let worker = std::thread::spawn(move || {
        TEARDOWN.with(|slot| {
            *slot.borrow_mut() = Some(HeldDrop {
                entered,
                release: wait_release,
            });
        });
    });
    wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
    let main_finished = worker.is_finished();
    let (joined, wait_joined) = mpsc::sync_channel(1);
    let joiner = std::thread::spawn(move || joined.send(worker.join().is_ok()).unwrap());
    let before_release = wait_joined.recv_timeout(Duration::from_millis(50));
    drop(release);
    let completed = before_release
        .unwrap_or_else(|_| wait_joined.recv_timeout(Duration::from_secs(2)).unwrap());
    let deadline = Instant::now() + Duration::from_secs(2);
    while !joiner.is_finished() {
        assert!(
            Instant::now() < deadline,
            "diagnostic joiner did not finish after release"
        );
        std::thread::yield_now();
    }
    joiner.join().unwrap();
    assert!(completed);
    assert!(
        main_finished,
        "installed std is_finished must expose this main/native boundary"
    );
    assert!(
        before_release.is_err(),
        "native join unexpectedly completed through held TLS drop"
    );
}

#[test]
fn supervisor_finalization_propagates_real_writer_failure_and_preserves_repeated_result() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.dataset_policy.segment_rows = 1;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-linked-finalization-write-failure-{}",
        std::process::id()
    ));
    let base = Arc::new(RwLock::new(base_status(&settings, "failed-close-a")));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings.clone(),
        Some(base),
        CaptureBindingAuthority::default(),
    );
    let mut active = wait_for_capture(&supervisor, "failed-close-a");
    let family = v2_market_observation::ObservationFamily::ExecutedTrade;
    let event =
        v2_runtime_core::MarketEvent::AggressorTrade(v2_runtime_core::AggressorTradeEvent {
            source: v2_runtime_core::SourceIdentity {
                venue: v2_runtime_core::SourceVenue::FuturesPerpetual,
                instrument: "BTCUSDT".to_owned(),
                sequence: 1,
                event_time_us: 1,
                receive_time_us: 2,
                source_revision: settings.revision(),
                source_fingerprint: settings.fingerprint(),
            },
            side: v2_runtime_core::AggressorSide::Buy,
            price: 100.0,
            quantity: 1.0,
        });
    let item = crate::observation_pipeline::mapper::map_accepted_event(&event, &settings).unwrap();
    let recorder = active.recorder.as_ref().unwrap();
    assert_eq!(
        recorder.try_record(item.observation, settings.clone()),
        v2_market_dataset::ObservationAdmission::Accepted
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while recorder.status(family).records == 0 {
        assert!(
            Instant::now() < deadline,
            "test writer did not reach its durable idle point"
        );
        std::thread::yield_now();
    }
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &BaseCaptureRunId::new("failed-close-a").unwrap(),
        family,
    );
    fs::remove_dir_all(&family_root).unwrap();
    fs::write(&family_root, b"force exact test family writer failure").unwrap();
    active.recorder = None;
    let first = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(
        first.is_err(),
        "actual recorder close failure must reach supervisor join"
    );
    assert_eq!(
        supervisor.stop_and_join(Duration::from_secs(2)),
        first,
        "taking the join handle cannot erase a failure"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn supervisor_finalization_requires_an_actual_joined_receipt_before_reporting_finished() {
    use crate::observation_pipeline::completion::{ActorExit, RecoveryWitness};
    let (release, wait) = std::sync::mpsc::sync_channel(1);
    let supervisor = LinkedRecorderSupervisor::from_test_handle(std::thread::spawn(move || {
        let _ = wait.recv_timeout(Duration::from_secs(2));
        ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
    }));
    assert!(
        !supervisor.is_finished(),
        "live native role has no joined receipt"
    );
    assert!(supervisor.monitor.receipt().read().is_none());
    let _ = release.try_send(());
    supervisor.stop_and_join(Duration::from_secs(2)).unwrap();
    assert!(supervisor.is_finished());
}

#[test]
fn supervisor_finalization_retains_failed_a_after_a_healthy_b_rotation() {
    let settings = settings();
    let root = std::env::temp_dir().join(format!(
        "v2-linked-finalization-rotation-{}",
        std::process::id()
    ));
    let base = Arc::new(RwLock::new(base_status(&settings, "failed-a")));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings.clone(),
        Some(base.clone()),
        CaptureBindingAuthority::default(),
    );
    let mut active = wait_for_capture(&supervisor, "failed-a");
    let mut invalid = v2_market_dataset::ObservationLossLineage::legacy(1, 1, 1, 2);
    invalid.cause_code = 99;
    assert_eq!(
        active
            .recorder
            .as_ref()
            .unwrap()
            .try_record_loss_accounted(
                v2_market_observation::ObservationFamily::HistoricalOpenInterest,
                invalid
            )
            .retention,
        v2_market_dataset::ObservationLossRetention::Unaccounted
    );
    active.recorder = None;
    *base.write().unwrap() = base_status(&settings, "healthy-b");
    let mut next = wait_for_capture(&supervisor, "healthy-b");
    next.recorder = None;
    let result = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(
        result.is_err(),
        "healthy B cannot erase A's failed finalization"
    );
    assert!(result.unwrap_err().contains("failed-a"));
    fs::remove_dir_all(root).unwrap();
}

const PANIC_RESULT_CHILD: &str = "observation_pipeline::linked_recorder_supervisor::tests::finalization_spec::panicked_worker_result_owned_child";

#[test]
fn supervisor_finalization_retains_panicked_worker_result_after_join() {
    crate::observation_pipeline_spec::diagnostic_unit_child(PANIC_RESULT_CHILD, || {
        panic!("parent wrapper must not execute intentional quarantine control")
    });
}

#[test]
#[ignore = "only executed by its owned exact fault-control wrapper"]
fn panicked_worker_result_owned_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(
        PANIC_RESULT_CHILD,
        supervisor_finalization_retains_panicked_worker_result_after_join_body,
    );
}

fn supervisor_finalization_retains_panicked_worker_result_after_join_body() {
    let supervisor = LinkedRecorderSupervisor::from_test_handle(std::thread::spawn(|| {
        panic!("controlled supervisor test panic")
    }));
    let first = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(first.is_err());
    assert_eq!(
        supervisor.stop_and_join(Duration::from_secs(2)),
        first,
        "actual joined panic must remain failed on repeated observation"
    );
}

const CONCURRENT_JOIN_CHILD: &str = "observation_pipeline::linked_recorder_supervisor::tests::finalization_spec::concurrent_join_result_owned_child";

#[test]
fn supervisor_finalization_concurrent_observers_share_one_actual_join_outcome() {
    crate::observation_pipeline_spec::diagnostic_unit_child(CONCURRENT_JOIN_CHILD, || {
        panic!("parent wrapper must not execute intentional quarantine control")
    });
}

#[test]
#[ignore = "only executed by its owned exact fault-control wrapper"]
fn concurrent_join_result_owned_child() {
    crate::observation_pipeline_spec::diagnostic_unit_child(
        CONCURRENT_JOIN_CHILD,
        supervisor_finalization_concurrent_observers_share_one_actual_join_outcome_body,
    );
}

fn supervisor_finalization_concurrent_observers_share_one_actual_join_outcome_body() {
    let supervisor = Arc::new(LinkedRecorderSupervisor::from_test_handle(
        std::thread::spawn(|| panic!("controlled concurrent join failure")),
    ));
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let callers: Vec<_> = (0..2)
        .map(|_| {
            let supervisor = supervisor.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                supervisor.stop_and_join(Duration::from_secs(2))
            })
        })
        .collect();
    let mut results = Vec::new();
    for caller in callers {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !caller.is_finished() {
            assert!(
                Instant::now() < deadline,
                "concurrent receipt observer did not finish"
            );
            std::thread::yield_now();
        }
        results.push(caller.join().unwrap());
    }
    assert!(
        results.iter().all(Result::is_err),
        "observers disagreed with native failure: {results:?}"
    );
    assert_eq!(results[0], results[1]);
    assert!(supervisor.is_finished());
}

#[test]
fn supervisor_finalization_reports_ordinary_start_failure_even_if_marker_write_succeeds() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.executed_trade_bridge = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-linked-finalization-ordinary-start-{}",
        std::process::id()
    ));
    let capture = BaseCaptureRunId::new("ordinary-start-failure").unwrap();
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &capture,
        v2_market_observation::ObservationFamily::ExecutedTrade,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(
        family_root.join(".writer.lock"),
        std::process::id().to_string(),
    )
    .unwrap();
    let base = Arc::new(RwLock::new(base_status(&settings, capture.as_str())));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings,
        Some(base),
        CaptureBindingAuthority::default(),
    );
    let mut active = wait_for_capture(&supervisor, capture.as_str());
    assert_eq!(
        active
            .recorder
            .as_ref()
            .unwrap()
            .status(v2_market_observation::ObservationFamily::ExecutedTrade)
            .lifecycle,
        v2_market_dataset::ObservationRecorderLifecycle::NeverStarted
    );
    fs::remove_file(family_root.join(".writer.lock")).unwrap();
    active.recorder = None;
    let result = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(
        result.is_err(),
        "writing an incomplete marker must not turn a never-started ordinary family into successful finalization"
    );
    assert!(family_root.join("INCOMPLETE.json").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn supervisor_finalization_retains_initial_start_failure_after_family_recovery() {
    let settings = settings();
    let root = std::env::temp_dir().join(format!(
        "v2-linked-finalization-start-recovery-{}",
        std::process::id()
    ));
    let capture = BaseCaptureRunId::new("recovered-start").unwrap();
    let family = v2_market_observation::ObservationFamily::HistoricalOpenInterest;
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &capture,
        family,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(
        family_root.join(".writer.lock"),
        std::process::id().to_string(),
    )
    .unwrap();
    let base = Arc::new(RwLock::new(base_status(&settings, capture.as_str())));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings,
        Some(base),
        CaptureBindingAuthority::default(),
    );
    let mut active = wait_for_capture(&supervisor, capture.as_str());
    let deadline = Instant::now() + Duration::from_secs(2);
    while active.recorder.as_ref().unwrap().status(family).lifecycle
        != v2_market_dataset::ObservationRecorderLifecycle::NeverStarted
    {
        assert!(
            Instant::now() < deadline,
            "failed start did not return from retry"
        );
        std::thread::yield_now();
    }
    fs::remove_file(family_root.join(".writer.lock")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !active.recorder.as_ref().unwrap().status(family).available {
        assert!(Instant::now() < deadline, "family retry did not recover");
        std::thread::yield_now();
    }
    active.recorder = None;
    let result = supervisor.stop_and_join(Duration::from_secs(2));
    assert!(
        result.is_err(),
        "later recovery cannot erase the initial recording failure"
    );
    assert!(result.unwrap_err().contains("recovered-start"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn supervisor_finalization_timeout_is_not_cached_as_a_joined_result() {
    use crate::observation_pipeline::completion::{ActorExit, BoundedFailure, RecoveryWitness};
    let (release, wait) = std::sync::mpsc::sync_channel(1);
    let supervisor = LinkedRecorderSupervisor::from_test_handle(std::thread::spawn(move || {
        let _ = wait.recv_timeout(Duration::from_secs(2));
        ActorExit::after_cleanup(
            Err(BoundedFailure::new("actual late worker failure")),
            RecoveryWitness::for_test(),
        )
    }));
    struct Release(std::sync::mpsc::SyncSender<()>);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let release = Release(release);
    assert!(
        supervisor
            .stop_and_join(Duration::ZERO)
            .unwrap_err()
            .contains("timed out")
    );
    assert!(supervisor.monitor.receipt().read().is_none());
    assert!(!supervisor.is_finished());
    drop(release);
    let result = supervisor.stop_and_join(Duration::from_secs(2));
    assert_eq!(result, Err("actual late worker failure".to_owned()));
    assert_eq!(supervisor.stop_and_join(Duration::ZERO), result);
    assert!(supervisor.is_finished());
}

#[test]
fn supervisor_finalization_does_not_start_a_disabled_historical_writer() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.executed_trade_bridge = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let root = std::env::temp_dir().join(format!(
        "v2-linked-finalization-disabled-history-{}",
        std::process::id()
    ));
    let family = v2_market_observation::ObservationFamily::HistoricalOpenInterest;
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &BaseCaptureRunId::new("history-disabled").unwrap(),
        family,
    );
    let base = Arc::new(RwLock::new(base_status(&settings, "history-disabled")));
    let supervisor = LinkedRecorderSupervisor::start(
        Some(root.clone()),
        settings,
        Some(base),
        CaptureBindingAuthority::default(),
    );
    let mut active = wait_for_capture(&supervisor, "history-disabled");
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(snapshot) = supervisor.try_snapshot()
            && snapshot.state == LinkedRecorderState::Ready
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "enabled ordinary capture did not become ready"
        );
        std::thread::yield_now();
    }
    // Cross the supervisor's 100-ms family-retry opportunity, not just startup.
    let retry_opportunity = Instant::now() + Duration::from_millis(150);
    while Instant::now() < retry_opportunity {
        assert_eq!(
            active.recorder.as_ref().unwrap().status(family).lifecycle,
            v2_market_dataset::ObservationRecorderLifecycle::NeverStarted,
            "disabled history cannot acquire a writer during ordinary capture"
        );
        assert!(
            !family_root.exists(),
            "disabled family created writer artifacts"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    active.recorder = None;
    supervisor.stop_and_join(Duration::from_secs(2)).unwrap();
    assert!(
        !family_root.exists(),
        "shutdown created disabled writer artifacts"
    );
    fs::remove_dir_all(root).unwrap();
}

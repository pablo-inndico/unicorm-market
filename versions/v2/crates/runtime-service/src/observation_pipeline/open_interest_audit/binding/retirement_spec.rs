use super::*;
use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
};
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(1);

fn fixture_input(label: &str) -> (PathBuf, SharedSettingsSnapshot) {
    let root = std::env::temp_dir().join(format!(
        "v2-retained-epoch-{label}-{}-{}",
        std::process::id(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed),
    ));
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    (root, settings)
}

fn recorder(label: &str) -> (Arc<ObservationRecorderSet>, PathBuf) {
    let (root, settings) = fixture_input(label);
    let recorder = ObservationRecorderSet::start(
        root.clone(),
        settings,
        BaseCaptureRunId::new(label).unwrap(),
        2,
        2,
    )
    .unwrap();
    (Arc::new(recorder), root)
}

#[test]
fn contended_current_state_is_not_proof_of_quiescence() {
    let authority = CaptureBindingAuthority::default();
    assert!(authority.is_quiescent());
    let held = authority.current.write().unwrap();
    assert!(
        !authority.is_quiescent(),
        "busy state was interpreted as an empty capture"
    );
    drop(held);
    assert!(authority.is_quiescent());
}

#[test]
fn poisoned_current_epoch_is_owned_until_retired_and_cannot_close_cleanly() {
    let (recorder, root) = recorder("poison-original");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _owned = authority.current.write().unwrap();
            panic!("controlled current-epoch poison");
        }))
        .is_err()
    );
    let premature = authority.is_quiescent();
    authority.publish(None);
    let retained = authority
        .current
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    let silently_stranded = retained.is_some();
    drop(retained);
    let result = Arc::try_unwrap(recorder)
        .ok()
        .expect("retiring epoch still owns recorder")
        .close();
    fs::remove_dir_all(root).unwrap();
    assert!(
        !silently_stranded,
        "poisoned epoch remained stranded after publication retired it"
    );
    assert!(!premature, "poison was interpreted as an empty capture");
    assert!(result.is_err(), "poisoned epoch claimed durable success");
}

#[test]
fn retained_binding_keeps_retirement_pending_across_controller_replacement() {
    let (recorder, root) = recorder("held-binding");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let binding = authority.bind();
    binding.note_family_lineage_overflow(ObservationFamily::ExecutedTrade);
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(!controller.poll().unwrap());
    assert!(
        authority.bind().id().is_none(),
        "new admission survived retirement start"
    );
    assert!(!authority.is_quiescent());
    drop(controller);
    assert!(
        !authority.is_quiescent(),
        "dropping control abandoned the retiring epoch"
    );
    drop(binding);
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(controller.poll().unwrap());
    assert!(
        !authority.is_quiescent(),
        "publisher interval is not complete yet"
    );
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    assert!(Arc::ptr_eq(destination.as_ref().unwrap(), &recorder));
    drop(controller);
    assert!(authority.is_quiescent());
    assert_eq!(
        recorder
            .status(ObservationFamily::ExecutedTrade)
            .lineage_overflow,
        1
    );
    drop(destination);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn retirement_control_and_state_contention_are_pending_not_empty() {
    let authority = CaptureBindingAuthority::default();
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(authority.try_retirement_control().is_none());
    assert!(!authority.is_quiescent());
    let busy = authority.retiring.lock().unwrap();
    assert!(!controller.poll().unwrap());
    assert!(!authority.is_quiescent());
    drop(busy);
    assert!(controller.poll().unwrap());
    drop(controller);
    assert!(authority.is_quiescent());
}

#[test]
fn owned_retirement_poison_stays_with_a_while_b_remains_clean() {
    let (a, root_a) = recorder("retiring-a");
    let (b, root_b) = recorder("retiring-b");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(a.clone()));
    let binding = authority.bind();
    binding.note_family_lineage_overflow(ObservationFamily::ExecutedTrade);
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(!controller.poll().unwrap());
    drop(controller);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _owned = authority.retiring.lock().unwrap();
            panic!("controlled retiring-state poison");
        }))
        .is_err()
    );
    assert!(!authority.is_quiescent());
    drop(binding);
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(controller.poll().unwrap_err().ready);
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    assert!(Arc::ptr_eq(destination.as_ref().unwrap(), &a));
    drop(controller);
    drop(destination);
    assert!(authority.is_quiescent());
    authority.publish(Some(b.clone()));
    assert_eq!(authority.bind().id(), Some(b.base_capture_run_id()));
    authority.publish(None);
    assert_eq!(
        a.status(ObservationFamily::ExecutedTrade).lineage_overflow,
        1
    );
    assert_eq!(
        b.status(ObservationFamily::ExecutedTrade).lineage_overflow,
        0
    );
    assert!(Arc::try_unwrap(a).ok().unwrap().close().is_err());
    Arc::try_unwrap(b).ok().unwrap().close().unwrap();
    fs::remove_dir_all(root_a).unwrap();
    fs::remove_dir_all(root_b).unwrap();
}

#[test]
fn unwind_before_and_after_transfer_retains_progress_without_duplicate_accounting() {
    use super::retirement::TransferPoint;
    for after in [false, true] {
        let (recorder, root) = recorder(if after {
            "after-transfer"
        } else {
            "before-transfer"
        });
        let authority = CaptureBindingAuthority::default();
        authority.publish(Some(recorder.clone()));
        let binding = authority.bind();
        binding.note_family_lineage_overflow(ObservationFamily::ExecutedTrade);
        for _ in 0..2 {
            binding.note_family_lineage_overflow(ObservationFamily::ReferencePrice);
        }
        drop(binding);
        let mut controller = authority.try_retirement_control().unwrap();
        let point = if after {
            TransferPoint::After(ObservationFamily::ExecutedTrade)
        } else {
            TransferPoint::Before(ObservationFamily::ExecutedTrade)
        };
        assert!(
            catch_unwind(AssertUnwindSafe(|| controller.poll_observed(|observed| {
                if observed == point {
                    panic!("controlled accounting-transfer unwind");
                }
            })))
            .is_err()
        );
        assert_eq!(
            recorder
                .status(ObservationFamily::ExecutedTrade)
                .lineage_overflow,
            u64::from(after)
        );
        assert!(!authority.is_quiescent());
        drop(controller);
        let mut controller = authority.try_retirement_control().unwrap();
        assert!(controller.poll().unwrap_err().ready);
        assert!(controller.poll().unwrap_err().ready);
        assert_eq!(
            recorder
                .status(ObservationFamily::ExecutedTrade)
                .lineage_overflow,
            1
        );
        assert_eq!(
            recorder
                .status(ObservationFamily::ReferencePrice)
                .lineage_overflow,
            2
        );
        let mut destination = None;
        assert!(controller.take_completed(&mut destination));
        drop(controller);
        drop(destination);
        assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn completed_handoff_never_overwrites_an_existing_owned_actor_slot() {
    let (a, root_a) = recorder("slot-a");
    let (b, root_b) = recorder("slot-b");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(a.clone()));
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(controller.poll().unwrap());
    let mut destination = Some(b.clone());
    assert!(!controller.take_completed(&mut destination));
    assert!(Arc::ptr_eq(destination.as_ref().unwrap(), &b));
    assert!(!authority.is_quiescent());
    drop(destination.take());
    assert!(controller.take_completed(&mut destination));
    assert!(Arc::ptr_eq(destination.as_ref().unwrap(), &a));
    drop(controller);
    drop(destination);
    Arc::try_unwrap(a).ok().unwrap().close().unwrap();
    Arc::try_unwrap(b).ok().unwrap().close().unwrap();
    fs::remove_dir_all(root_a).unwrap();
    fs::remove_dir_all(root_b).unwrap();
}

#[test]
fn live_and_retiring_binding_paths_keep_zero_allocations() {
    let (recorder, root) = recorder("binding-allocation");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (_, calls) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        drop(authority.bind());
        drop(authority.bind_exact("binding-allocation"));
        drop(authority.bind_exact("foreign-capture"));
    });
    assert_eq!(calls, 0);
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(controller.poll().unwrap());
    let (_, calls) = crate::observation_pipeline_spec::count_local_handoff_allocations(|| {
        assert!(authority.bind().id().is_none());
    });
    assert_eq!(calls, 0);
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    drop(controller);
    drop(destination);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn last_binding_failure_after_early_mask_read_cannot_return_clean_retirement() {
    use super::retirement::TransferPoint;
    let (recorder, root) = recorder("late-final-failure");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let mut last_binding = Some(authority.bind());
    let mut controller = authority.try_retirement_control().unwrap();
    let result = controller.poll_observed(|point| {
        if point == TransferPoint::BeforeQuiescence {
            // The first failure-mask read has already seen zero. Publish the
            // failure before releasing the final consumer, then let the
            // authoritative producer/consumer-zero scan proceed.
            let binding = last_binding.take().unwrap();
            binding.note_accounting_failed(ObservationFamily::ExecutedTrade);
            drop(binding);
        }
    });
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    drop(controller);
    drop(destination);
    assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
    fs::remove_dir_all(root).unwrap();
    assert!(
        result.is_err(),
        "post-quiescence quality failure returned clean retirement"
    );
    assert!(result.unwrap_err().ready);
}

#[test]
fn every_historical_disposition_overflow_transfers_once_to_its_original_recorder() {
    use v2_market_dataset::read_observation_family;
    let (root, settings) = fixture_input("all-disposition-kinds");
    let mut candidate = settings.candidate().clone();
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let base = BaseCaptureRunId::new("all-disposition-kinds").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), base.clone(), 2, 2).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let binding = authority.bind();
    binding.note_lineage_overflow();
    for code in 1..=4 {
        for _ in 0..code {
            binding.note_disposition_overflow(code);
        }
    }
    drop(binding);
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(controller.poll().unwrap());
    assert!(controller.poll().unwrap());
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    drop(controller);
    drop(destination);
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    let stored = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    assert!(stored.incomplete.is_none());
    assert_eq!(stored.lineage_overflow, 1);
    assert_eq!(
        [
            stored.duplicate_disposition_overflow,
            stored.changed_tuple_disposition_overflow,
            stored.temporal_regression_disposition_overflow,
            stored.settings_mismatch_disposition_overflow
        ],
        [1, 2, 3, 4]
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn poisoned_publisher_ownership_is_recovered_only_through_explicit_control() {
    let (recorder, root) = recorder("publisher-poison");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _owned = authority.publisher.lock().unwrap();
            panic!("controlled publisher-ownership poison");
        }))
        .is_err()
    );
    assert!(!authority.is_quiescent());
    let mut controller = authority.try_retirement_control().unwrap();
    assert!(controller.poll().unwrap_err().ready);
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    drop(controller);
    drop(destination);
    assert!(authority.is_quiescent());
    assert!(Arc::try_unwrap(recorder).ok().unwrap().close().is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn selected_epoch_is_registered_before_retirement_can_pass_its_fence() {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    let (recorder, root) = recorder("selected-before-registration");
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(recorder.clone()));
    let (entered, wait_entered) = mpsc::sync_channel(1);
    let (resume, wait_resume) = mpsc::sync_channel(1);
    struct Resume(std::sync::mpsc::SyncSender<()>);
    impl Drop for Resume {
        fn drop(&mut self) {
            let _ = self.0.try_send(());
        }
    }
    let resume = Resume(resume);
    let source_authority = authority.clone();
    let source = std::thread::spawn(move || {
        source_authority.bind_observed(|| {
            entered.send(()).unwrap();
            wait_resume.recv_timeout(Duration::from_secs(2)).unwrap();
        })
    });
    wait_entered.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut controller = authority.try_retirement_control().unwrap();
    let premature = controller.poll().unwrap();
    drop(resume);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !source.is_finished() {
        assert!(
            Instant::now() < deadline,
            "selected binding did not finish registration"
        );
        std::thread::yield_now();
    }
    let binding = source.join().unwrap();
    let exact = binding.id() == Some(recorder.base_capture_run_id());
    let passed_binding = controller.poll().unwrap();
    binding.note_family_lineage_overflow(ObservationFamily::ExecutedTrade);
    drop(binding);
    assert!(controller.poll().unwrap());
    let mut destination = None;
    assert!(controller.take_completed(&mut destination));
    drop(controller);
    drop(destination);
    let transferred = recorder
        .status(ObservationFamily::ExecutedTrade)
        .lineage_overflow;
    Arc::try_unwrap(recorder).ok().unwrap().close().unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(
        !premature,
        "retirement passed a selected but unregistered binding"
    );
    assert!(
        exact,
        "selected original A was downgraded to an unbound capture"
    );
    assert!(!passed_binding);
    assert_eq!(transferred, 1);
}

#[test]
fn already_detected_poison_is_reported_even_while_the_other_state_is_busy() {
    for publisher_poison in [false, true] {
        let authority = CaptureBindingAuthority::default();
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                if publisher_poison {
                    let _owned = authority.publisher.lock().unwrap();
                    panic!("controlled publisher poison before contention");
                } else {
                    let _owned = authority.retiring.lock().unwrap();
                    panic!("controlled retiring poison before contention");
                }
            }))
            .is_err()
        );
        let mut controller = authority.try_retirement_control().unwrap();
        let pending = if publisher_poison {
            let _busy = authority.retiring.lock().unwrap();
            controller.poll()
        } else {
            let _busy = authority.current.read().unwrap();
            controller.poll()
        };
        assert!(controller.poll().unwrap_err().ready);
        drop(controller);
        assert!(authority.is_quiescent());
        assert!(
            pending.is_err(),
            "known poison disappeared behind unrelated contention"
        );
        assert!(!pending.unwrap_err().ready);
    }
}

#[cfg(unix)]
#[test]
fn sole_recorder_owner_is_handed_off_without_running_close_in_retirement_poll() {
    use std::{sync::mpsc, time::Duration};
    use v2_market_dataset::{ObservationAdmission, ObservationLossLineage};
    let authority = CaptureBindingAuthority::default();
    let (root, settings) = fixture_input("sole-handoff");
    let base = BaseCaptureRunId::new("sole-handoff").unwrap();
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), base.clone(), 2, 2).unwrap(),
    );
    let blocked = crate::observation_pipeline_spec::block_first_observation_segment(
        &root,
        &settings,
        &base,
        ObservationFamily::ExecutedTrade,
    );
    assert_eq!(
        recorder.try_record_loss(
            ObservationFamily::ExecutedTrade,
            ObservationLossLineage::legacy(7, 9, 10, 11)
        ),
        ObservationAdmission::Accepted
    );
    authority.publish(Some(recorder));
    let (events, observed) = mpsc::channel();
    let (close, wait_close) = mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        // Every recorder-owning value remains outside catch_unwind. The main
        // test owns only scalar events and can ALWAYS release/drain the FIFO.
        let mut destination = None;
        let mut owned = None;
        let mut controller = authority.try_retirement_control();
        let trial = catch_unwind(AssertUnwindSafe(|| {
            let controller_ref = controller.as_mut().unwrap();
            let ready = controller_ref.poll().unwrap();
            let transferred = controller_ref.take_completed(&mut destination);
            events
                .send(FifoEvent::Handoff(
                    ready && transferred && destination.is_some(),
                ))
                .unwrap();
            wait_close.recv_timeout(Duration::from_secs(2)).unwrap();
            drop(controller.take());
            events.send(FifoEvent::Closing).unwrap();
            owned = Some(
                Arc::try_unwrap(destination.take().unwrap())
                    .ok()
                    .expect("sole ownership"),
            );
            let recorder = owned.as_mut().unwrap();
            let _recording_result = recorder.close_in_place();
            events
                .send(FifoEvent::Done(recorder.shutdown_complete()))
                .unwrap();
        }));
        if trial.is_err() {
            let _ = events.send(FifoEvent::Failed);
        }
        drop(controller.take());
        // Explicit actor-side cleanup, after reporting failure/release need.
        authority.publish(None);
        drop(owned);
        drop(destination);
    });
    let mut cleanup = FifoCleanup {
        path: blocked.path,
        reader: None,
        worker: Some(worker),
        close: Some(close),
    };
    let handoff = observed.recv_timeout(Duration::from_secs(2));
    cleanup.start_close();
    let closing = observed.recv_timeout(Duration::from_secs(2));
    let premature = observed.recv_timeout(Duration::from_millis(100));
    cleanup.release().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let done = premature.clone().unwrap_or_else(|_| {
        loop {
            cleanup.pump();
            if let Ok(event) = observed.try_recv() {
                break event;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "actor close never completed after release"
            );
            std::thread::yield_now();
        }
    });
    assert!(
        cleanup.finish(),
        "controlled recorder actor was not actually joined"
    );
    fs::remove_dir_all(root).unwrap();
    assert!(
        matches!(handoff, Ok(FifoEvent::Handoff(true))),
        "poll did not hand off the sole recorder before release"
    );
    assert!(matches!(closing, Ok(FifoEvent::Closing)));
    assert!(
        premature.is_err(),
        "explicit close bypassed its blocked native writer"
    );
    assert!(matches!(done, FifoEvent::Done(true)));
}

#[cfg(unix)]
#[derive(Clone, Debug)]
enum FifoEvent {
    Handoff(bool),
    Closing,
    Done(bool),
    Failed,
}

#[cfg(unix)]
struct FifoCleanup {
    path: PathBuf,
    reader: Option<fs::File>,
    worker: Option<std::thread::JoinHandle<()>>,
    close: Option<std::sync::mpsc::SyncSender<()>>,
}

#[cfg(unix)]
impl FifoCleanup {
    fn start_close(&mut self) {
        if let Some(close) = self.close.take() {
            let _ = close.try_send(());
        }
    }
    fn release(&mut self) -> std::io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        if self.reader.is_none() {
            self.reader = Some(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(&self.path)?,
            );
        }
        Ok(())
    }
    fn pump(&mut self) {
        use std::io::Read;
        if let Some(reader) = &mut self.reader {
            let mut buffer = [0_u8; 8192];
            for _ in 0..16 {
                if !matches!(reader.read(&mut buffer), Ok(n) if n > 0) {
                    break;
                }
            }
        }
    }
    fn finish(&mut self) -> bool {
        self.start_close();
        if self.release().is_err() {
            return false;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
        {
            self.pump();
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::yield_now();
        }
        self.worker
            .take()
            .is_none_or(|worker| worker.join().is_ok())
    }
}
#[cfg(unix)]
impl Drop for FifoCleanup {
    fn drop(&mut self) {
        // Non-panicking cleanup; reader stays open through actor termination.
        let _ = self.finish();
    }
}

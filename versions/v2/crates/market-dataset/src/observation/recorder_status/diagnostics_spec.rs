use super::{EXHAUSTED, RecorderStatus, UNAVAILABLE};
use crate::observation::{
    BaseCaptureRunId, HistoricalDispositionAdmission, HistoricalOpenInterestDisposition,
    ObservationAdmission, ObservationLossRetention, ObservationRecorderLifecycle,
    ObservationRecorderSet, OpenInterestRecordContext, RecorderTestGate,
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Fixture {
    recorder: Option<ObservationRecorderSet>,
    gate: RecorderTestGate,
    root: PathBuf,
}

impl Fixture {
    fn failed_start() -> (Self, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "v2-error-retry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate.observation_policy.companion_recording_enabled = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let base = BaseCaptureRunId::new("retry").unwrap();
        let family_root = ObservationRecorderSet::family_root(
            &root,
            settings.revision(),
            settings.fingerprint(),
            &base,
            ObservationFamily::ExecutedTrade,
        );
        // A test-owned nonregular marker refuses startup without a worker.
        fs::create_dir_all(family_root.join(".writer.lock")).unwrap();
        let recorder = ObservationRecorderSet::start(root.clone(), settings, base, 1, 2).unwrap();
        (
            Self {
                recorder: Some(recorder),
                gate: RecorderTestGate::blocked(),
                root,
            },
            family_root,
        )
    }

    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "v2-error-publication-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate.observation_policy.current_open_interest_bridge = true;
        candidate.observation_policy.companion_recording_enabled = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
            root.clone(),
            settings,
            BaseCaptureRunId::new("diagnostics").unwrap(),
            1,
            2,
            ObservationFamily::ExecutedTrade,
        )
        .unwrap();
        Self {
            recorder: Some(recorder),
            gate,
            root,
        }
    }

    fn recorder(&self) -> &ObservationRecorderSet {
        self.recorder.as_ref().unwrap()
    }
}

// Release the mutex and join the actual caller before any semantic assertion,
// including the expected OLD blocked behavior used as RED evidence.
fn while_text_locked<T: Send>(
    status: &RecorderStatus,
    call: impl FnOnce() -> T + Send,
) -> (bool, T) {
    thread::scope(|scope| {
        let guard = status.last_error.lock().unwrap();
        let (started, start) = mpsc::sync_channel(1);
        let (sent, received) = mpsc::sync_channel(1);
        let worker = scope.spawn(move || {
            started.send(()).unwrap();
            sent.send(call()).unwrap();
        });
        let entered = start.recv_timeout(Duration::from_secs(2));
        let premature = received.recv_timeout(Duration::from_millis(500));
        drop(guard);
        let (completed, outcome) = match premature {
            Ok(value) => (true, Some(value)),
            Err(_) => (false, received.recv_timeout(Duration::from_secs(2)).ok()),
        };
        let joined = worker.join();
        entered.unwrap();
        joined.unwrap();
        (
            completed,
            outcome.expect("controlled caller did not finish after release"),
        )
    })
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.gate.release();
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.close();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn trade(settings: &SharedSettingsSnapshot) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(source, 1, 1, 2).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: f64::NAN,
            total_quantity: 1.0,
        },
    )
}

#[test]
fn actual_invalid_ordinary_admission_does_not_wait_for_error_text_mutex() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let status = &recorder.families[0].status;
    let observation = trade(&recorder.settings);
    let (completed, outcome) = while_text_locked(status, || {
        recorder.try_record(observation, recorder.settings.clone())
    });
    assert!(
        completed,
        "invalid ordinary admission blocked on diagnostic text"
    );
    assert_eq!(outcome, ObservationAdmission::Unavailable);
    let after = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(
        (after.depth, after.bytes, after.drops, after.records),
        (0, 0, 0, 0)
    );
    assert!(!after.available);
    assert!(
        after.last_error.is_some(),
        "fault must survive text-lock release"
    );
}

#[test]
fn actual_invalid_oi_admission_does_not_wait_for_error_text_mutex() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let family = ObservationFamily::CurrentOpenInterest;
    let mut observation = trade(&recorder.settings);
    observation.header.family = family;
    observation.payload = ObservationPayload::CurrentOpenInterest {
        open_interest_base: f64::NAN,
        requested_cadence_us: 1_000_000,
        observed_cadence_us: None,
        rate_limited: false,
    };
    let context = OpenInterestRecordContext {
        outcome: OpenInterestApplyOutcome::Ignored,
        freshness_us: 1,
        max_join_skew_us: 1,
        metric_window_us: 1,
        relative_inputs: None,
        marked_inputs: None,
    };
    let status = &recorder.families[usize::from(family.code() - 1)].status;
    let (completed, outcome) = while_text_locked(status, || {
        recorder.try_record_open_interest(
            observation,
            Box::new([]),
            context,
            recorder.settings.clone(),
        )
    });
    assert!(completed, "invalid OI admission blocked on diagnostic text");
    assert_eq!(outcome, ObservationAdmission::Unavailable);
    let after = recorder.status(family);
    assert_eq!(
        (after.depth, after.bytes, after.drops, after.records),
        (0, 0, 0, 0)
    );
    assert!(!after.available);
    assert!(after.last_error.is_some());
}

#[test]
fn actual_invalid_disposition_does_not_wait_for_error_text_mutex() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let family = ObservationFamily::HistoricalOpenInterest;
    let status = &recorder.families[usize::from(family.code() - 1)].status;
    let disposition = HistoricalOpenInterestDisposition {
        schema_version: 1,
        kind_code: u16::MAX,
        pair: "BTCUSDT".to_owned(),
        period: "5m".to_owned(),
        period_end_us: 1,
        open_interest_bits: 1.0f64.to_bits(),
        provider_value_bits: 1.0f64.to_bits(),
        source_generation: 1,
        request_sequence: 1,
        source_revision: recorder.settings.revision(),
        source_fingerprint: recorder.settings.fingerprint(),
        receive_time_us: 2,
    };
    let (completed, outcome) = while_text_locked(status, || {
        recorder.try_record_historical_disposition_accounted(disposition)
    });
    assert!(completed, "invalid disposition blocked on diagnostic text");
    assert_eq!(
        outcome.admission,
        HistoricalDispositionAdmission::Unavailable
    );
    assert_eq!(outcome.retention, ObservationLossRetention::Unaccounted);
    assert_eq!(status.metadata_state.load(Ordering::Acquire), 2);
    let after = recorder.status(family);
    assert_eq!(
        (after.depth, after.bytes, after.drops, after.records),
        (0, 0, 0, 0)
    );
    assert!(after.last_error.is_some());
}

fn status() -> RecorderStatus {
    RecorderStatus::new(2, 2, 1024, false)
}

#[test]
fn exact_text_and_clear_preserve_uncontended_semantics() {
    let status = status();
    assert_eq!(status.error_snapshot(), None);
    status.error("exact original reason".to_owned());
    assert_eq!(
        status.error_snapshot().as_deref(),
        Some("exact original reason")
    );
    assert!(status.clear_error());
    assert_eq!(status.error_snapshot(), None);
}

#[test]
fn contended_publication_remains_faulted_after_release_and_busy_clear_acknowledges_nothing() {
    let status = status();
    let guard = status.last_error.lock().unwrap();
    status.error("cannot store text".to_owned());
    assert!(!status.clear_error());
    assert_eq!(status.text_revision.load(Ordering::Acquire), 0);
    assert_eq!(
        status.error_snapshot().as_deref(),
        Some("observation recorder status contended")
    );
    drop(guard);
    assert_eq!(status.error_snapshot().as_deref(), Some(UNAVAILABLE));
    assert!(status.clear_error());
    assert_eq!(status.error_snapshot(), None);
}

#[test]
fn simulated_reversed_publications_cannot_overwrite_newer_text() {
    let status = status();
    let old = status.reserve_error_revision().unwrap();
    status.error("newer".to_owned());
    status.publish_error_revision(old, "old".to_owned());
    assert_eq!(status.error_snapshot().as_deref(), Some("newer"));
}

#[test]
fn simulated_late_publisher_cannot_resurrect_acknowledged_fault() {
    let status = status();
    let old = status.reserve_error_revision().unwrap();
    assert!(status.clear_error());
    status.publish_error_revision(old, "acknowledged".to_owned());
    assert_eq!(status.error_snapshot(), None);
}

#[test]
fn simulated_old_clear_cannot_erase_newer_text_or_regress_ack() {
    let status = status();
    status.error("old".to_owned());
    let old = status.fault_revision.load(Ordering::Acquire);
    status.error("new".to_owned());
    assert!(!status.clear_error_through(old));
    assert_eq!(status.error_snapshot().as_deref(), Some("new"));
    assert!(status.clear_error());
    assert!(!status.clear_error_through(old));
    assert_eq!(status.text_revision.load(Ordering::Acquire), old + 1);
    assert_eq!(status.error_snapshot(), None);
}

#[test]
fn simulated_new_fault_during_clear_lock_is_not_acknowledged() {
    let status = status();
    status.error("baseline".to_owned());
    let baseline = status.fault_revision.load(Ordering::Acquire);
    let mut text = status.last_error.lock().unwrap();
    status.error("new fault during owned clear".to_owned());
    assert!(!status.acknowledge_error(&mut text, baseline));
    drop(text);
    assert_eq!(status.error_snapshot().as_deref(), Some(UNAVAILABLE));
}

#[test]
fn simulated_snapshot_rechecks_authority_after_capturing_text_revision_pair() {
    let status = status();
    let candidate = {
        let text = status.last_error.lock().unwrap();
        (text.clone(), status.text_revision.load(Ordering::Relaxed))
    };
    status.error("arrived after candidate".to_owned());
    assert_eq!(
        status.check_error_snapshot(candidate).as_deref(),
        Some(UNAVAILABLE)
    );
    assert_eq!(
        status.error_snapshot().as_deref(),
        Some("arrived after candidate")
    );
}

#[test]
fn poisoned_diagnostic_slot_never_blocks_or_reports_healthy() {
    let status = status();
    assert!(
        std::panic::catch_unwind(|| {
            let _guard = status.last_error.lock().unwrap();
            panic!("controlled diagnostic poison");
        })
        .is_err()
    );
    status.error("fault through poison".to_owned());
    assert!(!status.clear_error());
    assert_eq!(status.fault_revision.load(Ordering::Acquire), 1);
    assert_eq!(
        status.error_snapshot().as_deref(),
        Some("observation recorder status contended")
    );
}

#[test]
fn simulated_revision_exhaustion_fails_closed_before_flag_and_never_wraps() {
    let status = status();
    status.fault_revision.store(u64::MAX - 1, Ordering::Release);
    status.error("last representable revision".to_owned());
    assert_eq!(status.fault_revision.load(Ordering::Acquire), u64::MAX);
    assert!(!status.revision_exhausted.load(Ordering::Acquire));
    assert_eq!(status.error_snapshot().as_deref(), Some(EXHAUSTED));
    assert!(!status.clear_error());
    status.error("cannot reserve".to_owned());
    assert!(status.revision_exhausted.load(Ordering::Acquire));
    assert_eq!(status.fault_revision.load(Ordering::Acquire), u64::MAX);
    assert!(!status.clear_error());
    assert_eq!(status.error_snapshot().as_deref(), Some(EXHAUSTED));
}

#[test]
fn retry_defers_without_starting_when_error_clear_is_contended() {
    let (fixture, family_root) = Fixture::failed_start();
    let recorder = fixture.recorder();
    let status = &recorder.families[0].status;
    fs::remove_dir(family_root.join(".writer.lock")).unwrap();
    let (completed, outcome) = while_text_locked(status, || {
        recorder.try_start_missing_family(ObservationFamily::ExecutedTrade)
    });
    assert!(completed, "retry clear blocked on diagnostic text");
    assert_eq!(outcome, Ok(false));
    assert_eq!(
        status.lifecycle(),
        ObservationRecorderLifecycle::NeverStarted
    );
    let lifecycle = recorder.families[0].lifecycle.read().unwrap();
    assert!(lifecycle.sender.is_none() && lifecycle.handle.is_none());
    assert!(status.error_snapshot().is_some());
}

#[test]
fn actual_failed_retry_publishes_new_error_after_preclear() {
    let (fixture, _) = Fixture::failed_start();
    let recorder = fixture.recorder();
    let status = &recorder.families[0].status;
    let before = status.fault_revision.load(Ordering::Acquire);
    let reason = recorder
        .try_start_missing_family(ObservationFamily::ExecutedTrade)
        .unwrap_err();
    assert_eq!(status.fault_revision.load(Ordering::Acquire), before + 1);
    assert_eq!(status.error_snapshot(), Some(reason));
    assert_eq!(
        status.lifecycle(),
        ObservationRecorderLifecycle::NeverStarted
    );
}

#[test]
fn actual_fresh_worker_failure_survives_successful_retry() {
    let (mut fixture, family_root) = Fixture::failed_start();
    let recorder = fixture.recorder();
    let status = recorder.families[0].status.clone();
    fs::remove_dir(family_root.join(".writer.lock")).unwrap();
    let before = status.fault_revision.load(Ordering::Acquire);
    let result = recorder.try_start_missing_family_internal(
        ObservationFamily::ExecutedTrade,
        Some(fixture.gate.clone()),
        || {
            // Real filesystem fault in this test's isolated root; the native
            // worker is held before run-root creation, not replaced by a mock.
            fs::rename(&family_root, fixture.root.join("saved-family")).unwrap();
            fs::write(&family_root, b"controlled non-directory").unwrap();
            fixture.gate.release();
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                if status.lifecycle() == ObservationRecorderLifecycle::Terminal
                    && status.fault_revision.load(Ordering::Acquire) > before
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "actual worker fault was not published"
                );
                thread::yield_now();
            }
        },
    );
    // Do not poll the diagnostic mutex while the publisher needs its single
    // try_lock. Actual handle completion proves publication finished first.
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !recorder.families[0]
        .lifecycle
        .read()
        .unwrap()
        .handle
        .as_ref()
        .unwrap()
        .is_finished()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "actual worker did not finish"
        );
        thread::yield_now();
    }
    let after = recorder.status(ObservationFamily::ExecutedTrade);
    let joined = fixture.recorder.take().unwrap().close();
    assert_eq!(result, Ok(true));
    let worker_reason = status
        .error_snapshot()
        .expect("fresh worker error was erased");
    assert_ne!(worker_reason, UNAVAILABLE);
    assert_ne!(worker_reason, "observation recorder status contended");
    assert!(!after.available);
    assert_eq!(after.last_error, Some(worker_reason));
    assert!(
        joined.is_err(),
        "actual worker failure must also survive join"
    );
}

#[test]
fn retry_callback_unwind_retains_actual_worker_handle_in_lifecycle_custody() {
    let (mut fixture, family_root) = Fixture::failed_start();
    fs::remove_dir(family_root.join(".writer.lock")).unwrap();
    let recorder = fixture.recorder();
    let status = recorder.families[0].status.clone();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        recorder.try_start_missing_family_internal(
            ObservationFamily::ExecutedTrade,
            Some(fixture.gate.clone()),
            || {
                panic!("controlled callback unwind after custody");
            },
        )
    }));
    fixture.gate.release();
    let custody = recorder.families[0]
        .lifecycle
        .read()
        .err()
        .unwrap()
        .into_inner();
    let owned = custody.sender.is_some() && custody.handle.is_some();
    drop(custody);
    let result = fixture.recorder.take().unwrap().close();
    assert!(panic.is_err());
    assert!(owned);
    assert!(result.unwrap_err().contains("recorder lifecycle poisoned"));
    assert_eq!(status.lifecycle(), ObservationRecorderLifecycle::Terminal);
}

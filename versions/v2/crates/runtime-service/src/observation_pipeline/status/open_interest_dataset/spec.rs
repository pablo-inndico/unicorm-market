use super::*;
use v2_market_observation::ObservationFamily;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

fn settings() -> SharedSettingsSnapshot {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    SettingsPort::new().apply(candidate).unwrap()
}
fn with_recorder(id: &str, check: impl FnOnce(&ObservationRecorderSet, &SharedSettingsSnapshot)) {
    with_recorder_settings(id, settings(), check)
}
fn with_recorder_settings(
    id: &str,
    settings: SharedSettingsSnapshot,
    check: impl FnOnce(&ObservationRecorderSet, &SharedSettingsSnapshot),
) {
    let root = std::env::temp_dir().join(format!(
        "v2-oi-dataset-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    let recorder = ObservationRecorderSet::start(
        root,
        settings.clone(),
        BaseCaptureRunId::new(id).unwrap(),
        1,
        2,
    )
    .unwrap();
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&recorder, &settings)));
    recorder.close().expect("actual recorder close/join");
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic)
    }
}
#[test]
fn actual_retained_capture_keeps_full_settings_and_reports_zero_persisted_honestly() {
    with_recorder("capture-a", |recorder, settings| {
        assert!(Arc::ptr_eq(recorder.settings_snapshot(), settings));
        let status = recorder.status(ObservationFamily::HistoricalOpenInterest);
        let metadata = HistoricalDatasetMetadata::observe(
            settings,
            Some(recorder),
            LinkedRecorderState::Ready,
        );
        assert!(Arc::ptr_eq(&metadata.settings, settings));
        assert_eq!(
            metadata.capture.as_ref().map(BaseCaptureRunId::as_str),
            Some("capture-a")
        );
        assert_eq!(metadata.persisted, status.market_records);
        assert_eq!(metadata.dropped, status.drops);
        assert_eq!(
            metadata.persisted, 0,
            "writer readiness never invents persisted rows"
        );
        assert_eq!(metadata.available, status.available);
    });
}
#[test]
fn missing_or_foreign_settings_recorder_never_supplies_an_identity() {
    with_recorder("capture-a", |recorder, settings| {
        let same_values = SettingsPort::new()
            .apply(settings.candidate().clone())
            .unwrap();
        assert_eq!(same_values.fingerprint(), settings.fingerprint());
        let foreign = HistoricalDatasetMetadata::observe(
            &same_values,
            Some(recorder),
            LinkedRecorderState::Ready,
        );
        assert!(foreign.capture.is_none());
        assert_eq!(foreign.state, DatasetRecorderState::RecorderUnavailable);
        for state in [
            LinkedRecorderState::BaseCaptureUnavailable,
            LinkedRecorderState::RecorderStartFailed,
            LinkedRecorderState::RecorderSaturated,
            LinkedRecorderState::Ready,
        ] {
            let absent = HistoricalDatasetMetadata::observe(settings, None, state);
            assert!(absent.capture.is_none());
            assert_eq!((absent.persisted, absent.dropped), (0, 0));
            assert!(absent.lifecycle.is_none());
            assert!(!absent.available);
            assert_ne!(absent.state, DatasetRecorderState::Ready);
        }
    });
}
#[test]
fn applied_recording_off_and_source_off_detach_a_retained_recorder() {
    with_recorder("capture-a", |recorder, settings| {
        let mut candidate = settings.candidate().clone();
        candidate.observation_policy.companion_recording_enabled = false;
        let off = SettingsPort::new().apply(candidate).unwrap();
        let metadata =
            HistoricalDatasetMetadata::observe(&off, Some(recorder), LinkedRecorderState::Ready);
        assert!(metadata.capture.is_none());
        assert_eq!(metadata.state, DatasetRecorderState::RecordingDisabled);
        let mut candidate = settings.candidate().clone();
        candidate
            .observation_policy
            .historical_open_interest_sampler = false;
        let off = SettingsPort::new().apply(candidate).unwrap();
        let metadata =
            HistoricalDatasetMetadata::observe(&off, Some(recorder), LinkedRecorderState::Ready);
        assert_eq!(metadata.state, DatasetRecorderState::SourceDisabled);
        assert!(metadata.capture.is_none());
    });
}

fn persist_one(recorder: &ObservationRecorderSet, settings: &SharedSettingsSnapshot) {
    use v2_market_dataset::{ObservationAdmission, OpenInterestRecordContext};
    let row = v2_market_data_binance::HistoricalOpenInterestRow {
        symbol: "BTCUSDT".into(),
        period: "5m".into(),
        open_interest_compatibility_base: 2.0,
        provider_reported_value: 20.0,
        period_end_us: 1_000,
        request_started_us: 1_050,
        received_at_us: 1_100,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
        sampler_generation: 1,
        request_sequence: 1,
    };
    let observation =
        crate::observation_pipeline::open_interest_source::map_historical_open_interest(
            &row, settings,
        )
        .unwrap();
    let context = OpenInterestRecordContext {
        outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
        freshness_us: settings.candidate().open_interest_freshness_us,
        max_join_skew_us: settings.candidate().max_cross_source_skew_us,
        metric_window_us: settings.candidate().open_interest_poll_us,
        relative_inputs: None,
        marked_inputs: None,
    };
    assert_eq!(
        recorder.try_record_open_interest(observation, Box::new([]), context, settings.clone()),
        ObservationAdmission::Accepted
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while recorder
        .status(ObservationFamily::HistoricalOpenInterest)
        .market_records
        != 1
    {
        assert!(
            std::time::Instant::now() < deadline,
            "actual historical row not persisted"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn actual_same_settings_capture_a_to_b_then_detach_keeps_capture_counts_scoped() {
    with_recorder("capture-a", |a, settings| {
        persist_one(a, settings);
        let old = HistoricalDatasetMetadata::observe(settings, Some(a), LinkedRecorderState::Ready);
        assert_eq!(old.persisted, 1);
        with_recorder_settings("capture-b", settings.clone(), |b, same| {
            assert!(Arc::ptr_eq(settings, same));
            let next =
                HistoricalDatasetMetadata::observe(same, Some(b), LinkedRecorderState::Ready);
            assert_eq!(next.capture.as_ref().unwrap().as_str(), "capture-b");
            assert_eq!(next.persisted, 0);
            let detached = HistoricalDatasetMetadata::observe(
                same,
                None,
                LinkedRecorderState::BaseCaptureUnavailable,
            );
            assert!(detached.capture.is_none());
            assert_eq!((detached.persisted, detached.dropped), (0, 0));
            assert_eq!(old.capture.as_ref().unwrap().as_str(), "capture-a");
            assert_eq!(old.persisted, 1);
        });
    });
}

#[test]
fn producer_schema_three_keeps_legacy_prefix_and_reports_capture_saturation() {
    with_recorder("-", |recorder, settings| {
        let metadata = HistoricalDatasetMetadata::observe(
            settings,
            Some(recorder),
            LinkedRecorderState::RecorderSaturated,
        );
        let mut reducer = v2_market_observation::OpenInterestReducer::new(
            v2_market_observation::OpenInterestPolicy {
                freshness_us: 1_000,
                max_join_skew_us: 1_000,
                metric_window_us: 1_000,
            },
        )
        .unwrap();
        let mut history = v2_market_observation::HistoricalOpenInterestDatasetStatus::disabled();
        history.enabled = true;
        reducer.set_history_status(history);
        let oi = reducer.snapshot();
        let mut old = String::new();
        let mut new = String::new();
        let append = crate::observation_pipeline::open_interest_operator::append_section;
        append(
            &mut old,
            &oi,
            100,
            settings.revision(),
            settings.fingerprint(),
            None,
        )
        .unwrap();
        append(
            &mut new,
            &oi,
            100,
            settings.revision(),
            settings.fingerprint(),
            Some(&metadata),
        )
        .unwrap();
        let fields = new.trim_start_matches(';').split(',').collect::<Vec<_>>();
        assert_eq!(fields.len(), 82);
        assert_eq!(fields[1], "3");
        assert_eq!(fields[75], "5");
        assert_eq!(fields[76], "-");
        assert_eq!(
            old.replacen("oi1,2", "oi1,3", 1),
            format!(";{}", fields[..74].join(","))
        );
    });
}

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};
use v2_market_observation::{
    DataClass, IdentityProvenance, LimitationCode, LimitationSet, MarketFamily, Observation,
    ObservationAvailability, ObservationFamily, ObservationHeader, ObservationPayload,
    OpenInterestLatencyQuality, OpenInterestPolicy, OpenInterestReducer, OpenInterestSourceQuality,
    PairIdentity, ProviderSampleIdentity, RpiExecutedReducer, RpiExecutedTrade, SourceIdentity,
    SourceRoute, TradeSide, TypedObservation, VenueId,
};
use v2_runtime_core::{EvidenceSnapshot, SettingsCandidate, SettingsPort};

use crate::{
    AsyncDatasetRecorder, BaseCaptureRunId, DatasetRecord, ObservationAdmission,
    ObservationRecorderSet, OpenInterestRecordContext, read_observation_family,
    replay_with_observations,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "v2-observation-{label}-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

fn settings() -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.high_rate_queue_capacity = 8;
    candidate.observation_policy.reference_queue_capacity = 8;
    port.apply(candidate).expect("valid recorder settings")
}

fn sampled_settings(capacity: usize) -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.funding_policy_sampler_enabled = true;
    candidate.observation_policy.sampled_queue_capacity = capacity;
    port.apply(candidate).expect("valid sampled settings")
}

fn funding_observation(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    sequence: u64,
) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FundingPolicy,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let sample = ProviderSampleIdentity::new(source, sequence, sequence, sequence + 1).unwrap();
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::FundingPolicy,
            sample,
            [],
        ),
        ObservationPayload::FundingPolicy {
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
        },
    )
}

fn funding_context(sequence: u64) -> crate::ReferenceRecordContext {
    crate::ReferenceRecordContext::new(
        v2_market_observation::ReferenceAdmission::new(sequence + 2, sequence).unwrap(),
        900_000_000,
        20,
    )
}

fn test_base_id() -> BaseCaptureRunId {
    BaseCaptureRunId::new("run-test-base").unwrap()
}

fn observation(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: ObservationFamily,
    sequence: u64,
    receive_time_us: u64,
) -> v2_market_observation::TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        if family == ObservationFamily::ExecutedTrade {
            SourceRoute::FuturesPublicTrade
        } else {
            SourceRoute::MarkPrice
        },
        IdentityProvenance::CompatibilityRoute,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let sample = ProviderSampleIdentity::new(
        source,
        sequence,
        receive_time_us.saturating_sub(5),
        receive_time_us,
    )
    .unwrap();
    let payload = if family == ObservationFamily::ExecutedTrade {
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.25,
            total_quantity: 2.5,
        }
    } else {
        ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: Some(99.9),
            estimated_settle_price: None,
            funding_rate: Some(0.0001),
            next_funding_time_us: Some(receive_time_us + 1_000),
        }
    };
    Observation::new(
        ObservationHeader::new(
            if family == ObservationFamily::ExecutedTrade {
                DataClass::DirectMarketEvent
            } else {
                DataClass::ProviderAggregateSample
            },
            family,
            sample,
            [],
        ),
        payload,
    )
}

fn historical_observation(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    sequence: u64,
    receive_time_us: u64,
) -> TypedObservation {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let sample = ProviderSampleIdentity::new(
        source,
        sequence,
        receive_time_us.saturating_sub(1),
        receive_time_us,
    )
    .unwrap();
    Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            sample,
            [LimitationCode::DatasetOnly],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: sequence as f64,
            provider_reported_value: (sequence * 10) as f64,
            provider_value_unit: v2_market_observation::ProviderReportedValueUnit::Unspecified,
            period: v2_market_observation::HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: receive_time_us.saturating_sub(1),
            request_sequence: sequence,
            late_by_us: 0,
        },
    )
}

fn run_root(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: ObservationFamily,
) -> PathBuf {
    let family_root = ObservationRecorderSet::family_root(
        root,
        settings.revision(),
        settings.fingerprint(),
        &test_base_id(),
        family,
    );
    let mut runs = fs::read_dir(family_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    runs.sort();
    runs.pop().expect("family run exists")
}

fn run_root_for_base(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
) -> PathBuf {
    let family_root = ObservationRecorderSet::family_root(
        root,
        settings.revision(),
        settings.fingerprint(),
        base_capture_run_id,
        family,
    );
    let mut runs = fs::read_dir(family_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    runs.sort();
    runs.pop().expect("linked family run exists")
}

fn wait_for_records(recorder: &ObservationRecorderSet, family: ObservationFamily, count: u64) {
    let deadline = Instant::now() + Duration::from_secs(1);
    while recorder.status(family).records < count {
        assert!(Instant::now() < deadline, "recorder did not flush");
        std::thread::yield_now();
    }
}

fn complete_base_run(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    _sequence: u64,
) -> (BaseCaptureRunId, PathBuf) {
    let recorder = AsyncDatasetRecorder::start(settings.clone(), root.to_path_buf()).unwrap();
    let capture_run_id = BaseCaptureRunId::new(recorder.status().capture_run_id).unwrap();
    recorder.try_record(DatasetRecord::from_evidence(
        &EvidenceSnapshot::unavailable(),
    ));
    drop(recorder);
    let run = root.join(capture_run_id.as_str());
    (capture_run_id, run)
}

#[test]
fn generic_observation_payload_codes_and_bytes_remain_frozen() {
    let settings = settings();
    let cases = [
        (
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            SourceRoute::FuturesPublicTrade,
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 100.25,
                total_quantity: 2.5,
            },
        ),
        (
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            SourceRoute::MarkPrice,
            ObservationPayload::ReferencePrice {
                mark_price: 100.0,
                index_price: Some(99.9),
                estimated_settle_price: None,
                funding_rate: Some(0.0001),
                next_funding_time_us: Some(9_000),
            },
        ),
        (
            DataClass::ProviderAggregateSample,
            ObservationFamily::CurrentOpenInterest,
            SourceRoute::CurrentOpenInterest,
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: 42.0,
                requested_cadence_us: 1_000_000,
                observed_cadence_us: Some(1_050_000),
                rate_limited: false,
            },
        ),
        (
            DataClass::DirectMarketEvent,
            ObservationFamily::ForcedLiquidation,
            SourceRoute::ForcedLiquidation,
            ObservationPayload::ForcedLiquidation {
                side: TradeSide::Sell,
                price: 99.5,
                original_quantity: 3.0,
                filled_quantity: 2.0,
                partial_coverage: true,
            },
        ),
        (
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            SourceRoute::FuturesPublicTrade,
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 100.25,
                total_quantity: 2.0,
                non_rpi_quantity: Some(1.0),
            },
        ),
    ];
    let records = cases
        .into_iter()
        .enumerate()
        .map(|(index, (data_class, family, route, payload))| {
            let source = SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::UsdM,
                PairIdentity::new("BTCUSDT").unwrap(),
                route,
                IdentityProvenance::CompatibilityRoute,
                1,
                settings.revision(),
                settings.fingerprint(),
            );
            let sequence = index as u64 + 1;
            let sample =
                ProviderSampleIdentity::new(source, sequence, 1_000 + sequence, 1_005 + sequence)
                    .unwrap();
            crate::observation::ObservationRecord::from(Observation::new(
                ObservationHeader::new(data_class, family, sample, []),
                payload,
            ))
        })
        .collect::<Vec<_>>();
    let bytes = crate::observation::encode_segment(&records).unwrap();
    let fingerprint = format!("{:x}", Sha256::digest(bytes));
    assert_eq!(
        fingerprint,
        "ace448edfd369ae6d560a0d263098e1f2526489d70bf63df146e8ac3bb3b5413"
    );
}

#[test]
fn companion_recorder_round_trips_typed_family_segments_and_completion() {
    let root = root("round-trip");
    let settings = settings();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 2, 4)
            .expect("recorder set");
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 2, 2_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    recorder.close().expect("clean close");

    let rows = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .expect("verified family");
    assert_eq!(rows.records.len(), 2);
    assert_eq!(
        rows.records[0].observation,
        observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005)
    );
    assert_eq!(
        rows.records[1].observation,
        observation(&settings, ObservationFamily::ExecutedTrade, 2, 2_005)
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rich_trade_and_same_update_metrics_round_trip_as_one_companion_record() {
    let root = root("rich-trade-metrics");
    let settings = settings();
    let mut rich = observation(&settings, ObservationFamily::ExecutedTrade, 7, 1_005);
    rich.payload = ObservationPayload::ExecutedTradeRpi {
        side: TradeSide::Buy,
        buyer_is_maker: false,
        price: 100.25,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    };
    let window = settings.operation_profile().policy.fast_window_us;
    let mut reducer = RpiExecutedReducer::new(window, 8).unwrap();
    assert_eq!(
        reducer.apply(RpiExecutedTrade {
            sequence: 7,
            receive_time_us: 1_005,
            total_quantity: 2.0,
            non_rpi_quantity: Some(1.0),
        }),
        v2_market_observation::RpiReducerOutcome::Applied
    );
    let metrics = reducer.snapshot();
    let expected_metrics = vec![metrics.quantity, metrics.share].into_boxed_slice();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .unwrap();
    assert_eq!(
        recorder.try_record_with_metrics(rich, expected_metrics.clone(), settings.clone(),),
        ObservationAdmission::Accepted
    );
    recorder.close().unwrap();

    let capture = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    assert_eq!(capture.records.len(), 1);
    assert_eq!(capture.records[0].observation, rich);
    assert_eq!(capture.records[0].metrics, expected_metrics);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn zero_total_rich_trade_round_trips_and_replays_without_inventing_share() {
    let base_root = root("zero-rich-base");
    let root = root("zero-rich");
    let settings = settings();
    let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
    let mut rich = observation(&settings, ObservationFamily::ExecutedTrade, 7, 1_005);
    rich.payload = ObservationPayload::ExecutedTradeRpi {
        side: TradeSide::Buy,
        buyer_is_maker: false,
        price: 100.25,
        total_quantity: 0.0,
        non_rpi_quantity: Some(0.0),
    };
    let mut reducer =
        RpiExecutedReducer::new(settings.operation_profile().policy.fast_window_us, 8).unwrap();
    assert_eq!(
        reducer.apply(RpiExecutedTrade {
            sequence: 7,
            receive_time_us: 1_005,
            total_quantity: 0.0,
            non_rpi_quantity: Some(0.0),
        }),
        v2_market_observation::RpiReducerOutcome::Applied
    );
    let metrics = reducer.snapshot();
    assert_eq!(metrics.quantity.value, Some(0.0));
    assert_eq!(metrics.share.value, None);
    let expected_metrics = vec![metrics.quantity, metrics.share].into_boxed_slice();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 4)
            .unwrap();
    assert_eq!(
        recorder.try_record_with_metrics(rich, expected_metrics.clone(), settings.clone()),
        ObservationAdmission::Accepted
    );
    recorder.close().unwrap();

    let capture = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .expect("zero-total rich record remains readable");
    assert_eq!(capture.records.len(), 1);
    assert_eq!(capture.records[0].observation, rich);
    assert_eq!(capture.records[0].metrics, expected_metrics);

    let replay = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .expect("zero-total rich record remains replayable");
    assert_eq!(replay.observation_records, 1);
    let replayed = replay.items.iter().find_map(|item| match item {
        crate::CausalReplayItem::Observation(record) => Some(record),
        _ => None,
    });
    assert_eq!(replayed.unwrap().observation, rich);
    assert_eq!(replayed.unwrap().metrics, expected_metrics);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn metric_suffix_is_optional_for_old_rows_and_unknown_metric_codes_fail_closed() {
    let settings = settings();
    let old = crate::observation::ObservationRecord::from(observation(
        &settings,
        ObservationFamily::ExecutedTrade,
        1,
        1_005,
    ));
    let old_bytes = crate::observation::encode_segment(std::slice::from_ref(&old)).unwrap();
    let old_round_trip = crate::observation::decode_segment(&old_bytes).unwrap();
    assert!(old_round_trip[0].metrics.is_empty());

    let mut rich = old.observation;
    rich.payload = ObservationPayload::ExecutedTradeRpi {
        side: TradeSide::Buy,
        buyer_is_maker: false,
        price: 100.25,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    };
    let mut reducer =
        RpiExecutedReducer::new(settings.operation_profile().policy.fast_window_us, 8).unwrap();
    reducer.apply(RpiExecutedTrade {
        sequence: 1,
        receive_time_us: 1_005,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    });
    let metrics = reducer.snapshot();
    let record = crate::observation::ObservationRecord::with_metrics(
        rich,
        vec![metrics.quantity, metrics.share].into_boxed_slice(),
    );
    let mut bytes = crate::observation::encode_segment(&[record]).unwrap();
    let marker = bytes
        .windows(2)
        .position(|window| window == b"M1")
        .expect("metric suffix marker");
    bytes[marker + 3] = 0xff;
    bytes[marker + 4] = 0xff;
    assert!(
        crate::observation::decode_segment(&bytes)
            .unwrap_err()
            .contains("metric identity")
    );
}

fn assert_checksum_valid_record_is_rejected(
    label: &str,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    observation: TypedObservation,
    metrics: Box<[v2_market_observation::MetricSnapshot]>,
) {
    let root = root(label);
    let recorder = ObservationRecorderSet::start(
        root.clone(),
        settings.clone(),
        BaseCaptureRunId::new(format!("run-{label}")).unwrap(),
        1,
        4,
    )
    .unwrap();
    assert_eq!(
        recorder.try_record_with_metrics(observation, metrics, settings.clone()),
        ObservationAdmission::Unavailable
    );
    let status = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(status.depth, 0);
    assert_eq!(status.bytes, 0);
    assert_eq!(status.drops, 0);
    assert_eq!(status.records, 0);
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn checksum_valid_rich_records_reject_impossible_payload_and_metric_values() {
    let settings = settings();
    let mut rich = observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005);
    rich.payload = ObservationPayload::ExecutedTradeRpi {
        side: TradeSide::Buy,
        buyer_is_maker: false,
        price: 100.25,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    };
    let mut reducer =
        RpiExecutedReducer::new(settings.operation_profile().policy.fast_window_us, 8).unwrap();
    reducer.apply(RpiExecutedTrade {
        sequence: 1,
        receive_time_us: 1_005,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    });
    let valid = reducer.snapshot();
    let metrics = || vec![valid.quantity, valid.share].into_boxed_slice();

    for (label, price, total_quantity, non_rpi_quantity) in [
        ("zero-price", 0.0, 2.0, Some(1.0)),
        ("negative-total", 100.25, -1.0, Some(0.0)),
        ("negative-non-rpi", 100.25, 2.0, Some(-0.1)),
        ("non-rpi-over-total", 100.25, 2.0, Some(2.1)),
    ] {
        let mut invalid = rich;
        invalid.payload = ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price,
            total_quantity,
            non_rpi_quantity,
        };
        assert_checksum_valid_record_is_rejected(label, &settings, invalid, metrics());
    }

    let mut negative_quantity = metrics();
    negative_quantity[0].value = Some(-0.1);
    assert_checksum_valid_record_is_rejected(
        "negative-rpi-quantity",
        &settings,
        rich,
        negative_quantity,
    );

    let mut oversized_share = metrics();
    oversized_share[1].value = Some(1.01);
    assert_eq!(
        oversized_share[1].availability,
        v2_market_observation::ObservationAvailability::Authoritative
    );
    assert_checksum_valid_record_is_rejected(
        "oversized-rpi-share",
        &settings,
        rich,
        oversized_share,
    );
}

#[test]
fn one_unavailable_family_writer_does_not_block_another_family() {
    let root = root("isolated-writer");
    let settings = settings();
    let blocked = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &test_base_id(),
        ObservationFamily::ExecutedTrade,
    );
    fs::create_dir_all(&blocked).unwrap();
    fs::write(blocked.join(".writer.lock"), std::process::id().to_string()).unwrap();

    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .expect("other families remain available");
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
            settings.clone(),
        ),
        ObservationAdmission::Unavailable
    );
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ReferencePrice, 2, 2_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    fs::remove_file(blocked.join(".writer.lock")).unwrap();
    recorder
        .close()
        .expect("healthy family closes after the synthetic blocker is released");
    let reference = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ReferencePrice,
    )
    .expect("reference family");
    assert_eq!(reference.records.len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_writer_lease_is_recovered_without_overwriting_prior_artifacts() {
    let root = root("stale-lease");
    let settings = settings();
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &test_base_id(),
        ObservationFamily::ExecutedTrade,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(family_root.join(".writer.lock"), u32::MAX.to_string()).unwrap();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .unwrap();
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    recorder.close().unwrap();
    assert!(fs::read_dir(&family_root).unwrap().flatten().any(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with(".writer.abandoned-")
    }));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn one_blocked_family_worker_saturates_without_delaying_another_family() {
    let root = root("blocked-worker");
    let settings = settings();
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        test_base_id(),
        1,
        5,
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    for sequence in 1..=8 {
        assert_eq!(
            recorder.try_record(
                observation(
                    &settings,
                    ObservationFamily::ExecutedTrade,
                    sequence,
                    sequence * 1_000 + 5,
                ),
                settings.clone(),
            ),
            ObservationAdmission::Accepted
        );
    }
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 9, 9_005),
            settings.clone(),
        ),
        ObservationAdmission::Full
    );
    let materialized = AtomicBool::new(false);
    assert_eq!(
        recorder.try_record_with_metrics_lazy(
            observation(&settings, ObservationFamily::ExecutedTrade, 10, 10_005),
            settings.clone(),
            || {
                materialized.store(true, Ordering::Relaxed);
                Box::new([])
            },
        ),
        ObservationAdmission::Full
    );
    assert!(
        !materialized.load(Ordering::Relaxed),
        "ordinary full admission must stay lazy; complete prevalidation is the OI exception"
    );
    let started = Instant::now();
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ReferencePrice, 3, 3_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    assert!(started.elapsed() < Duration::from_millis(50));
    wait_for_records(&recorder, ObservationFamily::ReferencePrice, 1);
    gate.release();
    recorder.close().unwrap();

    let trade = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let reference = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ReferencePrice,
    )
    .unwrap();
    assert_eq!((trade.records.len(), trade.losses.len()), (4, 2));
    assert_eq!(trade.losses[0].source_generation, 1);
    assert_eq!(trade.losses[0].provider_sequence, 9);
    assert_eq!(trade.losses[1].provider_sequence, 10);
    assert_eq!(reference.records.len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn slice_c_recorder_uses_fixed_item_and_byte_budgets() {
    let root = root("sampled-byte-budget");
    let settings = sampled_settings(8_192);
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        test_base_id(),
        1_000,
        1,
        ObservationFamily::FundingPolicy,
    )
    .unwrap();
    for sequence in 1..=32 {
        assert_eq!(
            recorder.try_record_with_context_lazy(
                funding_observation(&settings, sequence),
                settings.clone(),
                Some(funding_context(sequence)),
                || Box::new([]),
            ),
            ObservationAdmission::Accepted
        );
    }
    assert_eq!(
        recorder.try_record_with_context_lazy(
            funding_observation(&settings, 33),
            settings.clone(),
            Some(funding_context(33)),
            || Box::new([]),
        ),
        ObservationAdmission::Full
    );
    let status = recorder.status(ObservationFamily::FundingPolicy);
    assert_eq!(status.capacity, 32);
    assert_eq!(status.byte_capacity, 512 * 1024);
    assert!(status.bytes <= status.byte_capacity);
    assert!(status.byte_high_water <= status.byte_capacity);
    assert_eq!(status.depth, status.capacity);
    gate.release();
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn sampled_recorder_flushes_a_partial_batch_after_one_second() {
    let root = root("sampled-time-flush");
    let settings = sampled_settings(32);
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1_000, 2)
            .unwrap();
    let started = Instant::now();
    assert_eq!(
        recorder.try_record_with_context_lazy(
            funding_observation(&settings, 1),
            settings.clone(),
            Some(funding_context(1)),
            || Box::new([]),
        ),
        ObservationAdmission::Accepted
    );
    let deadline = started + Duration::from_secs(3);
    while recorder.status(ObservationFamily::FundingPolicy).records < 1 {
        assert!(Instant::now() < deadline, "one-second flush did not run");
        std::thread::yield_now();
    }
    assert!(started.elapsed() >= Duration::from_millis(700));
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recorder_rejects_an_invalid_oversized_row_before_enqueue() {
    let root = root("record-byte-cap");
    let settings = settings();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 1)
            .unwrap();
    let mut rich = observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005);
    rich.payload = ObservationPayload::ExecutedTradeRpi {
        side: TradeSide::Buy,
        buyer_is_maker: false,
        price: 100.25,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    };
    let mut reducer = RpiExecutedReducer::new(120_000_000, 8).unwrap();
    reducer.apply(RpiExecutedTrade {
        sequence: 1,
        receive_time_us: 1_005,
        total_quantity: 2.0,
        non_rpi_quantity: Some(1.0),
    });
    let mut oversized_metric = reducer.snapshot().quantity;
    oversized_metric.limitations = LimitationSet::from_codes(LimitationCode::ALL);
    let oversized = vec![oversized_metric; 255].into_boxed_slice();

    assert_eq!(
        recorder.try_record_with_metrics(rich, oversized, settings.clone()),
        ObservationAdmission::Unavailable
    );
    let status = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(status.depth, 0);
    assert_eq!(status.bytes, 0);
    assert_eq!(
        status.last_error.as_deref(),
        Some("invalid observation record payload")
    );
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn observation_replay_is_causal_and_does_not_fabricate_missing_families() {
    let base_root = root("replay-base");
    let root = root("replay");
    let settings = settings();
    let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
    let recorder = ObservationRecorderSet::start(root.clone(), settings.clone(), base_id, 8, 4)
        .expect("recorder set");
    for (family, sequence, time) in [
        (ObservationFamily::ReferencePrice, 2, 2_005),
        (ObservationFamily::ExecutedTrade, 1, 1_005),
    ] {
        assert_eq!(
            recorder.try_record(
                observation(&settings, family, sequence, time),
                settings.clone()
            ),
            ObservationAdmission::Accepted
        );
    }
    recorder.close().unwrap();

    let replay = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .expect("causal observation replay");
    assert_eq!(replay.items.len(), 3);
    assert!(replay.items[0].receive_time_us() < replay.items[1].receive_time_us());
    assert_eq!(replay.observation_families, 2);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn combined_replay_returns_the_causally_reconstructed_open_interest_snapshot() {
    let base_root = root("oi-replay-base");
    let root = root("oi-replay");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.current_open_interest_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).expect("OI settings");
    let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id, 1, 4).unwrap();
    let policy = OpenInterestPolicy {
        freshness_us: settings.candidate().open_interest_freshness_us,
        max_join_skew_us: settings.candidate().max_cross_source_skew_us,
        metric_window_us: settings.candidate().open_interest_poll_us,
    };
    let mut reducer = OpenInterestReducer::new(policy).unwrap();
    let mark = observation(&settings, ObservationFamily::ReferencePrice, 99, 1_005);
    let _ = reducer.apply(mark, 1_005);
    assert_eq!(
        recorder.try_record(mark, settings.clone()),
        ObservationAdmission::Accepted
    );
    for (sequence, receive_time_us, value) in [(1, 1_005, 10.0), (2, 2_005, 20.0)] {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::CurrentOpenInterest,
            IdentityProvenance::CompatibilityRoute,
            1,
            settings.revision(),
            settings.fingerprint(),
        );
        let identity =
            ProviderSampleIdentity::new(source, sequence, receive_time_us - 5, receive_time_us)
                .unwrap();
        let observation = Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                ObservationFamily::CurrentOpenInterest,
                identity,
                [LimitationCode::ProviderUnitNotExplicit],
            ),
            ObservationPayload::CurrentOpenInterest {
                open_interest_base: value,
                requested_cadence_us: policy.metric_window_us,
                observed_cadence_us: Some(policy.metric_window_us),
                rate_limited: false,
            },
        );
        let outcome = reducer.apply(observation, receive_time_us);
        let snapshot = reducer.snapshot();
        assert_eq!(
            recorder.try_record_open_interest(
                observation,
                [snapshot.relative_change, snapshot.marked_quote_amount].into(),
                OpenInterestRecordContext {
                    outcome,
                    freshness_us: policy.freshness_us,
                    max_join_skew_us: policy.max_join_skew_us,
                    metric_window_us: policy.metric_window_us,
                    relative_inputs: snapshot.relative_inputs,
                    marked_inputs: snapshot.marked_inputs,
                },
                settings.clone(),
            ),
            ObservationAdmission::Accepted
        );
    }
    recorder.close().unwrap();

    let replay = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .expect("combined OI replay");
    let snapshot = replay
        .open_interest_snapshot
        .expect("combined replay must return OI state");
    assert_eq!(snapshot.current.unwrap().open_interest_base, 20.0);
    assert_eq!(snapshot.relative_change.value, Some(1.0));
    assert_eq!(snapshot.marked_quote_amount.value, Some(2_000.0));

    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn historical_recorder_counts_provider_rows_separately_from_quality_rows() {
    let root = root("oi-history-record-count");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).expect("history settings");
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .unwrap();
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let provider_identity = ProviderSampleIdentity::new(source, 1, 1_000, 1_100).unwrap();
    let provider = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            provider_identity,
            [
                LimitationCode::ProviderUnitNotExplicit,
                LimitationCode::DatasetOnly,
                LimitationCode::LateArrival,
            ],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 10.0,
            provider_reported_value: 100.0,
            provider_value_unit: v2_market_observation::ProviderReportedValueUnit::Unspecified,
            period: v2_market_observation::HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: 1_050,
            request_sequence: 1,
            late_by_us: 100,
        },
    );
    let quality_identity = ProviderSampleIdentity::new(source, 2, 1_200, 1_200).unwrap();
    let limitations = LimitationSet::from_codes([LimitationCode::DatasetOnly]);
    let quality = OpenInterestSourceQuality {
        family: ObservationFamily::HistoricalOpenInterest,
        identity: quality_identity,
        samples: 0,
        requests: 1,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 32,
        queue_depth: 0,
        queue_high_water: 1,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Authoritative,
        limitations,
    };
    assert!(quality.is_semantically_valid());
    let quality = Observation::new(
        ObservationHeader::new(
            DataClass::QualityMetadata,
            ObservationFamily::HistoricalOpenInterest,
            quality_identity,
            limitations.iter(),
        ),
        ObservationPayload::OpenInterestSourceQuality(quality),
    );

    let ignored_context = OpenInterestRecordContext {
        outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
        relative_inputs: None,
        marked_inputs: None,
    };
    assert_eq!(
        recorder.try_record_open_interest(
            provider,
            Box::new([]),
            ignored_context,
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    assert_eq!(
        recorder.try_record_open_interest(quality, Box::new([]), ignored_context, settings,),
        ObservationAdmission::Accepted
    );
    wait_for_records(&recorder, ObservationFamily::HistoricalOpenInterest, 2);
    let ticket_deadline = Instant::now() + Duration::from_secs(1);
    while recorder.historical_uncommitted_tickets() != 0 {
        assert!(
            Instant::now() < ticket_deadline,
            "durable tickets did not commit"
        );
        std::thread::yield_now();
    }
    let status = recorder.status(ObservationFamily::HistoricalOpenInterest);
    assert_eq!(status.records, 2);
    assert_eq!(status.market_records, 1);
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn historical_dispositions_use_manifest_quality_without_becoming_rows_or_losses() {
    let root = root("oi-history-disposition");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).unwrap();
    let base_id = test_base_id();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 4)
            .unwrap();
    assert_eq!(
        recorder.try_record_historical_disposition(crate::HistoricalOpenInterestDisposition {
            schema_version: 1,
            kind_code: crate::HistoricalOpenInterestDispositionKind::ExactDuplicate as u16,
            pair: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            period_end_us: 300_000_000,
            open_interest_bits: 10.0_f64.to_bits(),
            provider_value_bits: 100.0_f64.to_bits(),
            source_generation: 1,
            request_sequence: 1,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            receive_time_us: 300_000_001,
        }),
        crate::HistoricalDispositionAdmission::Recorded
    );
    recorder.close().unwrap();

    let capture = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    assert!(capture.records.is_empty());
    assert!(capture.losses.is_empty());
    assert_eq!(capture.historical_dispositions.len(), 1);
    assert_eq!(capture.duplicate_disposition_overflow, 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn combined_replay_preserves_full_capture_scope_for_every_untimed_history_overflow() {
    for counter in 0..5 {
        let base_root = root("history-overflow-scope-base");
        let root = root("history-overflow-scope");
        let port = SettingsPort::new();
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate
            .observation_policy
            .historical_open_interest_sampler = true;
        candidate.observation_policy.companion_recording_enabled = true;
        let settings = port.apply(candidate).unwrap();
        let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
        let recorder =
            ObservationRecorderSet::start(root.clone(), settings.clone(), base_id, 1, 4).unwrap();
        assert_eq!(
            recorder.try_record_open_interest(
                historical_observation(&settings, 1, 300_000_001),
                Box::new([]),
                OpenInterestRecordContext {
                    outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
                    freshness_us: 5_000_000,
                    max_join_skew_us: 100_000,
                    metric_window_us: 1_000_000,
                    relative_inputs: None,
                    marked_inputs: None,
                },
                settings.clone(),
            ),
            ObservationAdmission::Accepted
        );
        let kinds = [
            crate::HistoricalOpenInterestDispositionKind::ExactDuplicate,
            crate::HistoricalOpenInterestDispositionKind::ChangedTuple,
            crate::HistoricalOpenInterestDispositionKind::TemporalRegression,
            crate::HistoricalOpenInterestDispositionKind::SettingsMismatch,
        ];
        if counter < 4 {
            let _ = recorder.try_record_historical_disposition_overflow(kinds[counter], 1);
        } else {
            let _ =
                recorder.try_record_lineage_overflow(ObservationFamily::HistoricalOpenInterest, 1);
        }
        recorder.close().unwrap();
        let full = replay_with_observations(
            &base_run,
            &root,
            settings.revision(),
            settings.fingerprint(),
        )
        .expect("capture-wide overflow remains reportable");
        let history = full
            .open_interest_snapshot
            .expect("history snapshot")
            .history;
        assert_eq!(
            [
                history.duplicate_rows,
                history.changed_tuple_rows,
                history.temporal_regression_rows,
                history.settings_mismatch_rows,
                history.lost_rows,
            ][counter],
            1
        );
        let error = crate::replay_with_observations_at(
            &base_run,
            &root,
            settings.revision(),
            settings.fingerprint(),
            u64::MAX,
        )
        .expect_err("explicit timestamp cannot assign time to audit overflow");
        assert_eq!(
            error.first_divergent_input,
            "open-interest/history-audit-overflow"
        );
        fs::remove_dir_all(base_root).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn final_partial_row_flush_cannot_leave_later_accepted_metadata_behind_complete() {
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::HistoricalOpenInterest,
    ] {
        let root = root("final-metadata-drain");
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate
            .observation_policy
            .historical_open_interest_sampler = true;
        candidate.observation_policy.companion_recording_enabled = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let base = BaseCaptureRunId::new("final-metadata-drain").unwrap();
        let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
            root.clone(),
            settings.clone(),
            base.clone(),
            4,
            4,
            family,
        )
        .unwrap();
        struct Release(crate::observation::RecorderTestGate);
        impl Drop for Release {
            fn drop(&mut self) {
                self.0.release();
            }
        }
        let _release = Release(gate.clone());
        let outcome = if family == ObservationFamily::HistoricalOpenInterest {
            recorder.try_record_open_interest(
                historical_observation(&settings, 1, 100),
                Box::new([]),
                OpenInterestRecordContext {
                    outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
                    freshness_us: 5_000_000,
                    max_join_skew_us: 100_000,
                    metric_window_us: 1_000_000,
                    relative_inputs: None,
                    marked_inputs: None,
                },
                settings.clone(),
            )
        } else {
            recorder.try_record(observation(&settings, family, 1, 100), settings.clone())
        };
        assert_eq!(outcome, ObservationAdmission::Accepted);
        assert_eq!(
            recorder.try_record_loss(
                family,
                crate::ObservationLossLineage::legacy(1, 2, 190, 200)
            ),
            ObservationAdmission::Accepted
        );
        if family == ObservationFamily::HistoricalOpenInterest {
            assert_eq!(
                recorder.try_record_historical_disposition(
                    crate::HistoricalOpenInterestDisposition {
                        schema_version: 1,
                        kind_code: 1,
                        pair: "BTCUSDT".to_owned(),
                        period: "5m".to_owned(),
                        period_end_us: 190,
                        open_interest_bits: 1.0_f64.to_bits(),
                        provider_value_bits: 2.0_f64.to_bits(),
                        source_generation: 1,
                        request_sequence: 2,
                        source_revision: settings.revision(),
                        source_fingerprint: settings.fingerprint(),
                        receive_time_us: 200,
                    }
                ),
                crate::HistoricalDispositionAdmission::Recorded
            );
        }
        gate.release();
        recorder.close().unwrap();
        let stored = read_observation_family(
            &root,
            &base,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap();
        assert!(stored.incomplete.is_none());
        assert_eq!(stored.records.len(), 1);
        assert_eq!(
            stored.losses.len(),
            1,
            "later accepted loss must survive final partial row flush"
        );
        assert_eq!(stored.losses[0].receive_time_us, 200);
        assert_eq!(
            stored.historical_dispositions.len(),
            usize::from(family == ObservationFamily::HistoricalOpenInterest)
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn ordinary_incomplete_marker_prevents_combined_replay_from_claiming_completeness() {
    let base_root = root("ordinary-incomplete-base");
    let root = root("ordinary-incomplete-replay");
    let settings = settings();
    let (base, base_run) = complete_base_run(&base_root, &settings, 1);
    let family = ObservationFamily::ExecutedTrade;
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &base,
        family,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(
        family_root.join(".writer.lock"),
        std::process::id().to_string(),
    )
    .unwrap();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base, 1, 2).unwrap();
    recorder.try_record_loss(family, crate::ObservationLossLineage::legacy(7, 9, 10, 11));
    fs::remove_file(family_root.join(".writer.lock")).unwrap();
    recorder.close().unwrap();
    let error = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap_err();
    assert_eq!(
        error.first_divergent_input,
        family_root.join("INCOMPLETE.json").display().to_string()
    );
    assert_eq!(error.reason, "incomplete observation family capture");
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_second_recorder_cannot_publish_incomplete_over_the_live_owner() {
    let root = root("competing-terminal-marker");
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let base = BaseCaptureRunId::new("exclusive-terminal-marker").unwrap();
    let first =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base.clone(), 1, 2).unwrap();
    let second =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base.clone(), 1, 2).unwrap();
    assert!(
        second.close().is_err(),
        "a live foreign lease must reject terminal-marker publication"
    );
    first.close().unwrap();
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::HistoricalOpenInterest,
    ] {
        let stored = read_observation_family(
            &root,
            &base,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap();
        assert!(
            stored.incomplete.is_none(),
            "foreign failed owner cannot corrupt a clean run"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn ordinary_start_failure_preserves_final_loss_evidence_in_its_actual_family() {
    for family in [
        ObservationFamily::ExecutedTrade,
        ObservationFamily::ReferencePrice,
        ObservationFamily::CurrentOpenInterest,
        ObservationFamily::FundingPolicy,
        ObservationFamily::ProviderBasis,
    ] {
        let root = root("ordinary-terminal-loss");
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        let policy = &mut candidate.observation_policy;
        policy.companion_recording_enabled = true;
        policy.executed_trade_bridge = true;
        policy.reference_price_bridge = true;
        policy.current_open_interest_bridge = true;
        policy.funding_policy_sampler_enabled = true;
        policy.provider_basis_sampler_enabled = true;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let base = BaseCaptureRunId::new("ordinary-terminal-loss").unwrap();
        let family_root = ObservationRecorderSet::family_root(
            &root,
            settings.revision(),
            settings.fingerprint(),
            &base,
            family,
        );
        fs::create_dir_all(&family_root).unwrap();
        fs::write(
            family_root.join(".writer.lock"),
            std::process::id().to_string(),
        )
        .unwrap();
        let recorder =
            ObservationRecorderSet::start(root.clone(), settings.clone(), base.clone(), 1, 2)
                .unwrap();
        assert_eq!(
            recorder.status(family).lifecycle,
            crate::ObservationRecorderLifecycle::NeverStarted
        );
        for sequence in 1..=35 {
            assert_eq!(
                recorder.try_record_loss(
                    family,
                    crate::ObservationLossLineage::legacy(7, sequence, sequence, sequence + 1),
                ),
                ObservationAdmission::Unavailable
            );
        }
        assert_eq!(
            recorder.try_record_lineage_overflow(family, 4),
            ObservationAdmission::Unavailable
        );
        fs::remove_file(family_root.join(".writer.lock")).unwrap();
        recorder.close().unwrap();
        let stored = read_observation_family(
            &root,
            &base,
            settings.revision(),
            settings.fingerprint(),
            family,
        )
        .unwrap();
        let marker = stored
            .incomplete
            .expect("ordinary loss cannot disappear after start failure");
        assert_eq!(marker.family_code, family.code());
        assert_eq!(marker.losses.len(), 32);
        assert_eq!(marker.lineage_overflow, 7);
        assert_eq!(marker.lost_rows_total, 39);
        assert!(marker.dispositions.is_empty());
        let path = family_root.join("INCOMPLETE.json");
        let mut corrupt = serde_json::to_value(&marker).unwrap();
        corrupt["duplicate_rows"] = 1.into();
        corrupt["duplicate_disposition_overflow"] = 1.into();
        fs::write(&path, serde_json::to_vec(&corrupt).unwrap()).unwrap();
        assert!(
            read_observation_family(
                &root,
                &base,
                settings.revision(),
                settings.fingerprint(),
                family,
            )
            .is_err(),
            "ordinary markers cannot carry historical disposition counts"
        );
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn historical_start_failure_writes_strict_incomplete_marker_and_fails_closed() {
    let base_root = root("oi-history-incomplete-base");
    let root = root("oi-history-incomplete-marker");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).unwrap();
    let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &base_id,
        ObservationFamily::HistoricalOpenInterest,
    );
    fs::create_dir_all(&family_root).unwrap();
    fs::write(
        family_root.join(".writer.lock"),
        std::process::id().to_string(),
    )
    .unwrap();

    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 4)
            .unwrap();
    let failed = recorder.status(ObservationFamily::HistoricalOpenInterest);
    assert!(!failed.available);
    assert_eq!(
        failed.lifecycle,
        crate::ObservationRecorderLifecycle::NeverStarted
    );
    assert_eq!(
        recorder.try_record_loss(
            ObservationFamily::HistoricalOpenInterest,
            crate::ObservationLossLineage::legacy(1, 1, 1, 2),
        ),
        ObservationAdmission::Unavailable
    );
    assert_eq!(
        recorder.try_record_historical_disposition(crate::HistoricalOpenInterestDisposition {
            schema_version: 1,
            kind_code: crate::HistoricalOpenInterestDispositionKind::ExactDuplicate as u16,
            pair: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            period_end_us: 1,
            open_interest_bits: 1.0_f64.to_bits(),
            provider_value_bits: 10.0_f64.to_bits(),
            source_generation: 1,
            request_sequence: 1,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            receive_time_us: 2,
        }),
        crate::HistoricalDispositionAdmission::Unavailable
    );
    fs::remove_file(family_root.join(".writer.lock")).unwrap();
    recorder.close().unwrap();

    let marker = family_root.join("INCOMPLETE.json");
    let bytes = fs::read(&marker).unwrap();
    assert!(!bytes.ends_with(b"\n"));
    let capture = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    let incomplete = capture.incomplete.expect("validated incomplete marker");
    assert_eq!(incomplete.base_capture_run_id, base_id.as_str());
    assert_eq!(incomplete.failure_reason_code, 1);
    assert_eq!(incomplete.lost_rows_total, 1);
    assert_eq!(incomplete.duplicate_rows, 1);
    assert!(!incomplete.complete);
    let replay_error = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap_err();
    assert_eq!(
        replay_error.first_divergent_input,
        marker.display().to_string()
    );
    assert_eq!(replay_error.reason, "incomplete observation family capture");
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn terminal_history_marker_is_written_after_final_audit_evidence() {
    let root = root("oi-history-terminal-marker");
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.companion_recording_enabled = true;
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let base = BaseCaptureRunId::new("terminal-marker-base").unwrap();
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &base,
        ObservationFamily::HistoricalOpenInterest,
    );
    let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
        root.clone(),
        settings.clone(),
        base.clone(),
        1,
        2,
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    let observation = historical_observation(&settings, 1, 2);
    assert_eq!(
        recorder.try_record_open_interest(
            observation,
            Box::new([]),
            OpenInterestRecordContext {
                outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
                freshness_us: 5_000_000,
                max_join_skew_us: 100_000,
                metric_window_us: 1_000_000,
                relative_inputs: None,
                marked_inputs: None,
            },
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    assert_eq!(
        recorder.try_record_loss(
            ObservationFamily::HistoricalOpenInterest,
            crate::ObservationLossLineage::legacy(2, 2, 2, 3),
        ),
        ObservationAdmission::Accepted
    );
    fs::remove_dir_all(&family_root).unwrap();
    fs::write(&family_root, b"force terminal worker failure").unwrap();
    gate.release();
    let deadline = Instant::now() + Duration::from_secs(1);
    while recorder
        .status(ObservationFamily::HistoricalOpenInterest)
        .lifecycle
        != crate::ObservationRecorderLifecycle::Terminal
    {
        assert!(Instant::now() < deadline, "worker must become terminal");
        std::thread::yield_now();
    }
    fs::remove_file(&family_root).unwrap();
    fs::create_dir_all(&family_root).unwrap();
    let terminal_status = recorder.status(ObservationFamily::HistoricalOpenInterest);
    assert_eq!(
        recorder.try_record_open_interest(
            historical_observation(&settings, 3, 4),
            Box::new([]),
            OpenInterestRecordContext {
                outcome: v2_market_observation::OpenInterestApplyOutcome::Ignored,
                freshness_us: 5_000_000,
                max_join_skew_us: 100_000,
                metric_window_us: 1_000_000,
                relative_inputs: None,
                marked_inputs: None,
            },
            settings.clone(),
        ),
        ObservationAdmission::Unavailable
    );
    assert_eq!(
        recorder.try_record(historical_observation(&settings, 4, 5), settings.clone()),
        ObservationAdmission::Unavailable
    );
    assert_eq!(
        recorder
            .status(ObservationFamily::HistoricalOpenInterest)
            .depth,
        terminal_status.depth,
        "terminal row admission must reserve no queue capacity"
    );
    assert_eq!(
        recorder
            .status(ObservationFamily::HistoricalOpenInterest)
            .bytes,
        terminal_status.bytes,
        "terminal row admission must reserve no byte capacity"
    );
    assert_eq!(
        recorder.try_record_loss(
            ObservationFamily::HistoricalOpenInterest,
            crate::ObservationLossLineage::legacy(3, 3, 3, 4),
        ),
        ObservationAdmission::Unavailable
    );
    assert_eq!(
        recorder.try_record_historical_disposition(crate::HistoricalOpenInterestDisposition {
            schema_version: 1,
            kind_code: crate::HistoricalOpenInterestDispositionKind::ChangedTuple as u16,
            pair: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            period_end_us: 3,
            open_interest_bits: 1.0_f64.to_bits(),
            provider_value_bits: 11.0_f64.to_bits(),
            source_generation: 1,
            request_sequence: 3,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
            receive_time_us: 4,
        }),
        crate::HistoricalDispositionAdmission::Unavailable
    );
    assert!(
        recorder.close().is_err(),
        "worker failure remains observable"
    );

    let capture = read_observation_family(
        &root,
        &base,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    let marker = capture.incomplete.expect("terminal marker");
    assert_eq!(marker.failure_reason_code, 2);
    assert_eq!(marker.lost_rows_total, 3);
    assert_eq!(marker.changed_tuple_rows, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn never_started_historical_family_retries_in_the_same_capture_without_recreating_siblings() {
    let root = root("oi-history-retry");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).expect("history settings");
    let base_id = test_base_id();
    let family_root = ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &base_id,
        ObservationFamily::HistoricalOpenInterest,
    );
    fs::create_dir_all(&family_root).unwrap();
    let lease = family_root.join(".writer.lock");
    fs::write(&lease, std::process::id().to_string()).unwrap();

    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 4)
            .unwrap();
    assert!(
        !recorder
            .status(ObservationFamily::HistoricalOpenInterest)
            .available
    );
    fs::remove_file(lease).unwrap();
    assert!(
        recorder
            .try_start_missing_family(ObservationFamily::HistoricalOpenInterest)
            .unwrap()
    );
    let running = recorder.status(ObservationFamily::HistoricalOpenInterest);
    assert!(running.available);
    assert_eq!(
        running.lifecycle,
        crate::ObservationRecorderLifecycle::Running
    );
    recorder.close().unwrap();

    let capture = read_observation_family(
        &root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::HistoricalOpenInterest,
    )
    .unwrap();
    assert!(capture.records.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn historical_writer_rejects_invalid_context_before_reserving_capacity() {
    let root = root("oi-history-invalid-context");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate
        .observation_policy
        .historical_open_interest_sampler = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).expect("history settings");
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .unwrap();
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::HistoricalOpenInterest,
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let identity = ProviderSampleIdentity::new(source, 1, 1_000, 1_100).unwrap();
    let provider = Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::HistoricalOpenInterest,
            identity,
            [
                LimitationCode::ProviderUnitNotExplicit,
                LimitationCode::DatasetOnly,
            ],
        ),
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 10.0,
            provider_reported_value: 100.0,
            provider_value_unit: v2_market_observation::ProviderReportedValueUnit::Unspecified,
            period: v2_market_observation::HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: 1_050,
            request_sequence: 1,
            late_by_us: 0,
        },
    );
    let invalid_context = OpenInterestRecordContext {
        outcome: v2_market_observation::OpenInterestApplyOutcome::Applied,
        freshness_us: 5_000_000,
        max_join_skew_us: 100_000,
        metric_window_us: 1_000_000,
        relative_inputs: None,
        marked_inputs: None,
    };

    assert_eq!(
        recorder.try_record_open_interest(
            provider,
            Box::new([]),
            invalid_context,
            settings.clone(),
        ),
        ObservationAdmission::Unavailable
    );
    let status = recorder.status(ObservationFamily::HistoricalOpenInterest);
    assert_eq!(status.depth, 0);
    assert_eq!(status.bytes, 0);
    assert_eq!(status.drops, 0);
    assert_eq!(status.records, 0);

    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn loss_lineage_schema_two_has_stable_order_and_legacy_objects_default_exactly() {
    let lineage = crate::ObservationLossLineage {
        source_scope: None,
        lineage_schema_version: 2,
        cause_code: crate::ObservationLossCause::SettingsMismatch as u16,
        source_generation: 3,
        provider_sequence: 1_000,
        event_time_us: 1_000,
        receive_time_us: 1_100,
        historical_tuple: Some(Box::new(crate::HistoricalOpenInterestLossTuple {
            pair: "BTCUSDT".to_owned(),
            period: "5m".to_owned(),
            period_end_us: 1_000,
            open_interest_bits: 2.0_f64.to_bits(),
            provider_value_bits: 20.0_f64.to_bits(),
            source_revision: 7,
            source_fingerprint: 99,
        })),
    };
    let encoded = serde_json::to_string(&lineage).unwrap();
    assert_eq!(
        encoded,
        format!(
            "{{\"lineage_schema_version\":2,\"cause_code\":3,\"source_generation\":3,\"provider_sequence\":1000,\"event_time_us\":1000,\"receive_time_us\":1100,\"historical_tuple\":{{\"pair\":\"BTCUSDT\",\"period\":\"5m\",\"period_end_us\":1000,\"open_interest_bits\":{},\"provider_value_bits\":{},\"source_revision\":7,\"source_fingerprint\":99}}}}",
            2.0_f64.to_bits(),
            20.0_f64.to_bits(),
        )
    );
    lineage
        .validate_for_family(ObservationFamily::HistoricalOpenInterest)
        .unwrap();

    let legacy: crate::ObservationLossLineage = serde_json::from_str(
        "{\"source_generation\":1,\"provider_sequence\":2,\"event_time_us\":3,\"receive_time_us\":4}",
    )
    .unwrap();
    assert_eq!(legacy, crate::ObservationLossLineage::legacy(1, 2, 3, 4));
}

#[test]
fn equal_receive_times_use_event_family_type_generation_and_sequence_total_order() {
    let base_root = root("total-order-base");
    let root = root("total-order");
    let settings = settings();
    let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id, 8, 4).unwrap();
    for sequence in [20, 10] {
        let mut value = observation(
            &settings,
            ObservationFamily::ExecutedTrade,
            sequence,
            10_000,
        );
        value.header.sample.event_time_us = 9_000;
        assert_eq!(
            recorder.try_record(value, settings.clone()),
            ObservationAdmission::Accepted
        );
    }
    for (sequence, event_time_us) in [(1, 8_000), (5, 9_000)] {
        assert_eq!(
            recorder.try_record_loss(
                ObservationFamily::ExecutedTrade,
                crate::ObservationLossLineage::legacy(1, sequence, event_time_us, 10_000),
            ),
            ObservationAdmission::Accepted
        );
    }
    recorder.close().unwrap();

    let replay = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    let ordered = replay
        .items
        .iter()
        .filter_map(|item| match item {
            crate::CausalReplayItem::Observation(record) => Some((
                "observation",
                record.observation.header.sample.event_time_us,
                record.observation.header.sample.provider_sequence,
            )),
            crate::CausalReplayItem::ObservationLoss { lineage, .. } => {
                Some(("loss", lineage.event_time_us, lineage.provider_sequence))
            }
            crate::CausalReplayItem::Base(_) => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        ordered,
        vec![
            ("loss", 8_000, 1),
            ("observation", 9_000, 10),
            ("observation", 9_000, 20),
            ("loss", 9_000, 5),
        ]
    );
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn incomplete_run_fails_closed_until_clean_shutdown() {
    let root = root("incomplete");
    let settings = settings();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .unwrap();
    assert_eq!(
        recorder.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    wait_for_records(&recorder, ObservationFamily::ExecutedTrade, 1);
    let error = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap_err();
    assert!(error.contains("incomplete observation run"));
    recorder.close().unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn checksum_corruption_reports_the_first_divergent_family() {
    let base_root = root("checksum-base");
    let root = root("checksum");
    let settings = settings();
    let (base_id, base_run) = complete_base_run(&base_root, &settings, 1);
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 4)
            .unwrap();
    recorder.try_record(
        observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
        settings.clone(),
    );
    recorder.close().unwrap();
    let run = run_root_for_base(&root, &settings, &base_id, ObservationFamily::ExecutedTrade);
    let segment = run.join("segment-00000000000000000001.obs");
    let mut bytes = fs::read(&segment).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(segment, bytes).unwrap();

    let error = replay_with_observations(
        &base_run,
        &root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap_err();
    assert_eq!(error.first_divergent_input, "observation/family-01");
    assert!(error.reason.contains("checksum mismatch"));
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unknown_completion_schema_is_rejected() {
    let root = root("unknown-schema");
    let settings = settings();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 4)
            .unwrap();
    recorder.try_record(
        observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
        settings.clone(),
    );
    recorder.close().unwrap();
    let completion =
        run_root(&root, &settings, ObservationFamily::ExecutedTrade).join("COMPLETE.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&completion).unwrap()).unwrap();
    value["schema_version"] = serde_json::Value::from(99);
    fs::write(completion, serde_json::to_vec(&value).unwrap()).unwrap();
    let error = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap_err();
    assert_eq!(error, "unsupported observation completion");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn retention_keeps_only_complete_newest_segment_artifacts() {
    let root = root("retention");
    let settings = settings();
    let recorder =
        ObservationRecorderSet::start(root.clone(), settings.clone(), test_base_id(), 1, 2)
            .unwrap();
    for sequence in 1..=3 {
        assert_eq!(
            recorder.try_record(
                observation(
                    &settings,
                    ObservationFamily::ExecutedTrade,
                    sequence,
                    sequence * 1_000 + 5,
                ),
                settings.clone(),
            ),
            ObservationAdmission::Accepted
        );
    }
    recorder.close().unwrap();
    let capture = read_observation_family(
        &root,
        &test_base_id(),
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap();
    let sequences = capture
        .records
        .iter()
        .map(|row| row.observation.header.sample.provider_sequence)
        .collect::<Vec<_>>();
    assert_eq!(sequences, vec![2, 3]);
    let run = run_root(&root, &settings, ObservationFamily::ExecutedTrade);
    assert_eq!(
        fs::read_dir(run)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".obs"))
            .count(),
        2
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn restart_uses_a_new_base_namespace_without_overwriting_prior_observations() {
    let root = root("restart");
    let settings = settings();
    let mut base_ids = Vec::new();
    for sequence in 1..=2 {
        let base_id = BaseCaptureRunId::new(format!("run-restart-{sequence}")).unwrap();
        let recorder =
            ObservationRecorderSet::start(root.clone(), settings.clone(), base_id.clone(), 1, 4)
                .unwrap();
        recorder.try_record(
            observation(
                &settings,
                ObservationFamily::ExecutedTrade,
                sequence,
                sequence * 1_000 + 5,
            ),
            settings.clone(),
        );
        recorder.close().unwrap();
        base_ids.push(base_id);
    }
    for (index, base_id) in base_ids.iter().enumerate() {
        let capture = read_observation_family(
            &root,
            base_id,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        )
        .unwrap();
        assert_eq!(capture.records.len(), 1);
        assert_eq!(
            capture.records[0]
                .observation
                .header
                .sample
                .provider_sequence,
            index as u64 + 1
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn same_settings_sessions_replay_only_the_exact_base_capture_companion() {
    let base_root = root("base-same-settings");
    let observation_root = root("companion-same-settings");
    let settings = settings();
    let (first_id, first_run) = complete_base_run(&base_root, &settings, 1);
    let first = ObservationRecorderSet::start(
        observation_root.clone(),
        settings.clone(),
        first_id.clone(),
        1,
        4,
    )
    .unwrap();
    assert_eq!(
        first.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 11, 11_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    first.close().unwrap();

    let (second_id, second_run) = complete_base_run(&base_root, &settings, 2);
    let second = ObservationRecorderSet::start(
        observation_root.clone(),
        settings.clone(),
        second_id.clone(),
        1,
        4,
    )
    .unwrap();
    assert_eq!(
        second.try_record(
            observation(&settings, ObservationFamily::ExecutedTrade, 22, 22_005),
            settings.clone(),
        ),
        ObservationAdmission::Accepted
    );
    second.close().unwrap();

    let first_replay = replay_with_observations(
        &first_run,
        &observation_root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    let second_replay = replay_with_observations(
        &second_run,
        &observation_root,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    let companion_sequences = |replay: &crate::CompanionReplay| {
        replay
            .items
            .iter()
            .filter_map(|item| match item {
                crate::CausalReplayItem::Observation(record) => {
                    Some(record.observation.header.sample.provider_sequence)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(companion_sequences(&first_replay), vec![11]);
    assert_eq!(companion_sequences(&second_replay), vec![22]);
    assert_ne!(first_id, second_id);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(observation_root).unwrap();
}

#[test]
fn linked_manifests_and_completion_name_the_exact_base_capture() {
    let observation_root = root("linked-manifest");
    let settings = settings();
    let base_id = BaseCaptureRunId::new("run-test-base-1").unwrap();
    let recorder = ObservationRecorderSet::start(
        observation_root.clone(),
        settings.clone(),
        base_id.clone(),
        1,
        4,
    )
    .unwrap();
    recorder.try_record(
        observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
        settings.clone(),
    );
    recorder.close().unwrap();
    let family_root = ObservationRecorderSet::family_root(
        &observation_root,
        settings.revision(),
        settings.fingerprint(),
        &base_id,
        ObservationFamily::ExecutedTrade,
    );
    let run = fs::read_dir(family_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .unwrap();
    for path in [
        run.join("segment-00000000000000000001.manifest.json"),
        run.join("COMPLETE.json"),
    ] {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(value["base_capture_run_id"], base_id.as_str());
    }
    fs::remove_dir_all(observation_root).unwrap();
}

#[test]
fn linked_reader_rejects_incomplete_mismatched_and_ambiguous_runs() {
    let settings = settings();
    let base_id = BaseCaptureRunId::new("run-test-base-2").unwrap();

    let incomplete_root = root("linked-incomplete");
    let incomplete = ObservationRecorderSet::start(
        incomplete_root.clone(),
        settings.clone(),
        base_id.clone(),
        1,
        4,
    )
    .unwrap();
    incomplete.try_record(
        observation(&settings, ObservationFamily::ExecutedTrade, 1, 1_005),
        settings.clone(),
    );
    wait_for_records(&incomplete, ObservationFamily::ExecutedTrade, 1);
    let error = read_observation_family(
        &incomplete_root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap_err();
    assert!(error.contains("incomplete observation run"));
    incomplete.close().unwrap();

    let mismatched_root = root("linked-mismatch");
    let mismatched = ObservationRecorderSet::start(
        mismatched_root.clone(),
        settings.clone(),
        base_id.clone(),
        1,
        4,
    )
    .unwrap();
    mismatched.try_record(
        observation(&settings, ObservationFamily::ExecutedTrade, 2, 2_005),
        settings.clone(),
    );
    mismatched.close().unwrap();
    let run = run_root_for_base(
        &mismatched_root,
        &settings,
        &base_id,
        ObservationFamily::ExecutedTrade,
    );
    let manifest = run.join("segment-00000000000000000001.manifest.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    value["base_capture_run_id"] = serde_json::Value::from("run-another-base");
    fs::write(&manifest, serde_json::to_vec(&value).unwrap()).unwrap();
    let error = read_observation_family(
        &mismatched_root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap_err();
    assert!(error.contains("base capture identity"));

    let ambiguous_root = root("linked-ambiguous");
    for sequence in 1..=2 {
        let recorder = ObservationRecorderSet::start(
            ambiguous_root.clone(),
            settings.clone(),
            base_id.clone(),
            1,
            4,
        )
        .unwrap();
        recorder.try_record(
            observation(
                &settings,
                ObservationFamily::ExecutedTrade,
                sequence,
                sequence * 1_000 + 5,
            ),
            settings.clone(),
        );
        recorder.close().unwrap();
    }
    let error = read_observation_family(
        &ambiguous_root,
        &base_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap_err();
    assert!(error.contains("ambiguous observation runs"));

    fs::remove_dir_all(incomplete_root).unwrap();
    fs::remove_dir_all(mismatched_root).unwrap();
    fs::remove_dir_all(ambiguous_root).unwrap();
}

#[path = "observation_spec/combined_assessment_spec.rs"]
mod combined_assessment_spec;

#[path = "observation_spec/combined_semantic_spec.rs"]
mod combined_semantic_spec;

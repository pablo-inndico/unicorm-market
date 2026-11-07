use super::*;
use crate::observation::{BaseCaptureRunId, RecorderTestGate};
use std::{fs, path::PathBuf, sync::atomic::AtomicU64};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Fixture {
    recorder: Option<ObservationRecorderSet>,
    gate: RecorderTestGate,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "v2-ordinary-admission-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate.observation_policy.current_open_interest_bridge = true;
        candidate.observation_policy.companion_recording_enabled = true;
        candidate.observation_policy.high_rate_queue_capacity = 2;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let (recorder, gate) = ObservationRecorderSet::start_with_blocked_family(
            root.clone(),
            settings,
            BaseCaptureRunId::new("admission-proof").unwrap(),
            1,
            8,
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

impl Drop for Fixture {
    fn drop(&mut self) {
        self.gate.release();
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.close();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn trade(settings: &SharedSettingsSnapshot, sequence: u64) -> TypedObservation {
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
            ProviderSampleIdentity::new(source, sequence, sequence, sequence + 1).unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.0,
            total_quantity: 1.0,
        },
    )
}

#[test]
fn full_ordinary_queue_rejects_before_lazy_materialization_with_one_exact_loss() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    for sequence in 1..=2 {
        assert_eq!(
            recorder.try_record(trade(&settings, sequence), settings.clone()),
            ObservationAdmission::Accepted
        );
    }
    let calls = AtomicU64::new(0);
    let before = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(
        recorder.try_record_with_metrics_lazy(trade(&settings, 3), settings.clone(), || {
            calls.fetch_add(1, Ordering::Relaxed);
            Box::new([])
        }),
        ObservationAdmission::Full
    );
    let after = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "full ordinary admission must not materialize the row"
    );
    assert_eq!((after.depth, after.bytes), (before.depth, before.bytes));
    assert_eq!(after.drops, before.drops + 1);
    let losses = recorder.families[0].status.losses.lock().unwrap();
    assert_eq!(losses.len(), 1);
    assert_eq!(
        losses[0].cause_code,
        ObservationLossCause::IngressFull as u16
    );
    assert_eq!(losses[0].provider_sequence, 3);
    assert!(Arc::ptr_eq(&settings, &recorder.settings));
}

#[test]
fn ordinary_callback_unwind_releases_capacity_and_next_admission_succeeds() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        recorder.try_record_with_metrics_lazy(trade(&settings, 1), settings.clone(), || {
            panic!("controlled lazy materialization unwind")
        })
    }));
    assert!(result.is_err());
    let status = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!((status.depth, status.bytes, status.drops), (0, 0, 0));
    assert_eq!(
        recorder.try_record(trade(&settings, 2), settings),
        ObservationAdmission::Accepted
    );
}

#[test]
fn malformed_rows_with_room_roll_back_without_fabricating_loss() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    let valid = trade(&settings, 1);
    let mut invalid = valid;
    invalid.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: f64::NAN,
        total_quantity: 1.0,
    };
    assert_eq!(
        recorder.try_record(invalid, settings.clone()),
        ObservationAdmission::Unavailable
    );
    let metric = RpiExecutedReducer::new(100, 2).unwrap().snapshot().quantity;
    for metrics in [vec![metric], vec![metric; 255]] {
        assert_eq!(
            recorder.try_record_with_metrics(valid, metrics.into_boxed_slice(), settings.clone()),
            ObservationAdmission::Unavailable
        );
    }
    let context = ReferenceRecordContext::new(ReferenceAdmission::new(2, 1).unwrap(), 0, 10);
    assert_eq!(
        recorder
            .try_record_with_context_lazy(valid, settings.clone(), Some(context), || Box::new([])),
        ObservationAdmission::Unavailable
    );
    let status = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(
        (status.depth, status.bytes, status.drops, status.records),
        (0, 0, 0, 0)
    );
    assert!(status.last_error.is_some());
    recorder.families[0].status.clear_error();
    assert_eq!(
        recorder.try_record(valid, settings),
        ObservationAdmission::Accepted
    );
}

fn oi_quality(identity: ProviderSampleIdentity) -> ObservationPayload {
    ObservationPayload::OpenInterestSourceQuality(OpenInterestSourceQuality {
        family: ObservationFamily::CurrentOpenInterest,
        identity,
        samples: 0,
        requests: 0,
        rate_limits: 0,
        failures: 0,
        queue_capacity: 2,
        queue_depth: 0,
        queue_high_water: 0,
        dropped_outputs: 0,
        backoff_us: 0,
        observed_cadence_us: None,
        request_latency: OpenInterestLatencyQuality::default(),
        availability: ObservationAvailability::Warming,
        limitations: LimitationSet::default(),
    })
}

#[test]
fn forged_ordinary_headers_cannot_bypass_oi_prevalidation_at_full() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    for sequence in 1..=2 {
        assert_eq!(
            recorder.try_record(trade(&settings, sequence), settings.clone()),
            ObservationAdmission::Accepted
        );
    }
    let base = trade(&settings, 3);
    let payloads = [
        ObservationPayload::CurrentOpenInterest {
            open_interest_base: 1.0,
            requested_cadence_us: 1,
            observed_cadence_us: None,
            rate_limited: false,
        },
        ObservationPayload::HistoricalOpenInterest {
            open_interest_compatibility_base: 1.0,
            provider_reported_value: 2.0,
            provider_value_unit: ProviderReportedValueUnit::Unspecified,
            period: HistoricalOpenInterestPeriod::FiveMinutes,
            request_started_us: 2,
            request_sequence: 1,
            late_by_us: 0,
        },
        oi_quality(base.header.sample),
    ];
    for payload in payloads {
        let mut forged = base;
        forged.payload = payload;
        let calls = AtomicU64::new(0);
        assert_eq!(
            recorder.try_record_with_metrics_lazy(forged, settings.clone(), || {
                calls.fetch_add(1, Ordering::Relaxed);
                Box::new([])
            }),
            ObservationAdmission::Unavailable
        );
        assert_eq!(
            calls.load(Ordering::Relaxed),
            1,
            "OI payload must validate before full even with forged header"
        );
    }
    let status = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!((status.depth, status.drops), (2, 0));
    assert!(
        recorder.families[0]
            .status
            .losses
            .lock()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn oi_header_alone_prevalidates_and_legacy_current_oi_exception_survives() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    let index = usize::from(ObservationFamily::CurrentOpenInterest.code() - 1);
    let status = &recorder.families[index].status;
    // Existing in-flight reservations, not a widened or replaced channel.
    status.depth.store(status.capacity, Ordering::Relaxed);
    let mut value = trade(&settings, 1);
    value.header.family = ObservationFamily::CurrentOpenInterest;
    let called = AtomicU64::new(0);
    let outcome = recorder.try_record_with_metrics_lazy(value, settings.clone(), || {
        called.fetch_add(1, Ordering::Relaxed);
        Box::new([])
    });
    let observed = (
        status.depth.load(Ordering::Relaxed),
        status.bytes.load(Ordering::Relaxed),
        status.drops.load(Ordering::Relaxed),
    );
    status.depth.store(0, Ordering::Relaxed);
    assert_eq!(outcome, ObservationAdmission::Unavailable);
    assert_eq!(called.load(Ordering::Relaxed), 1);
    assert_eq!(observed, (status.capacity, 0, 0));
    value.header.data_class = DataClass::ProviderAggregateSample;
    value.payload = ObservationPayload::CurrentOpenInterest {
        open_interest_base: 1.0,
        requested_cadence_us: 1,
        observed_cadence_us: None,
        rate_limited: false,
    };
    status.clear_error();
    assert_eq!(
        recorder.try_record(value, settings),
        ObservationAdmission::Accepted,
        "legacy current OI without context/metrics remains valid"
    );
}

#[test]
fn byte_reservation_exact_fit_failure_and_drop_preserve_unowned_counts() {
    let status = crate::observation::RecorderStatus::new(2, 8, 100, false);
    status.bytes.store(7, Ordering::Relaxed);
    let mut reservation = Reservation::item(&status).unwrap();
    assert!(reservation.reserve_bytes(93));
    assert!(!reservation.reserve_bytes(1));
    assert_eq!(status.bytes.load(Ordering::Relaxed), 100);
    drop(reservation);
    assert_eq!(
        (
            status.depth.load(Ordering::Relaxed),
            status.bytes.load(Ordering::Relaxed)
        ),
        (0, 7)
    );
    let mut retry = Reservation::item(&status).unwrap();
    assert!(retry.reserve_bytes(90));
    assert!(retry.reserve_bytes(3));
    drop(retry);
    assert_eq!(status.bytes.load(Ordering::Relaxed), 7);
}

fn message(settings: &SharedSettingsSnapshot, sequence: u64) -> RecorderMessage {
    RecorderMessage {
        record: ObservationRecord::from(trade(settings, sequence)),
        settings: settings.clone(),
        charged_bytes: 10,
        historical_ticket_id: None,
    }
}

#[test]
fn actual_send_full_disconnected_and_success_transfer_exact_counters() {
    let settings = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    let status = crate::observation::RecorderStatus::new(2, 8, 100, false);
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    sender.try_send(message(&settings, 1)).unwrap();
    status.depth.store(1, Ordering::Relaxed);
    status.bytes.store(10, Ordering::Relaxed);
    let mut reservation = Reservation::item(&status).unwrap();
    assert!(reservation.reserve_bytes(10));
    assert_eq!(
        admit(&sender, &status, message(&settings, 2), reservation),
        ObservationAdmission::Full
    );
    assert_eq!(
        (
            status.depth.load(Ordering::Relaxed),
            status.bytes.load(Ordering::Relaxed),
            status.drops.load(Ordering::Relaxed)
        ),
        (1, 10, 1)
    );
    drop(receiver.try_recv().unwrap());
    status.depth.fetch_sub(1, Ordering::Relaxed);
    status.bytes.fetch_sub(10, Ordering::Relaxed);
    let mut retry = Reservation::item(&status).unwrap();
    assert!(retry.reserve_bytes(10));
    assert_eq!(
        admit(&sender, &status, message(&settings, 3), retry),
        ObservationAdmission::Accepted
    );
    let accepted = receiver.try_recv().unwrap();
    status.depth.fetch_sub(1, Ordering::Relaxed);
    status
        .bytes
        .fetch_sub(accepted.charged_bytes, Ordering::Relaxed);
    assert_eq!(
        (
            status.depth.load(Ordering::Relaxed),
            status.bytes.load(Ordering::Relaxed)
        ),
        (0, 0)
    );
    drop(receiver);
    let mut disconnected = Reservation::item(&status).unwrap();
    assert!(disconnected.reserve_bytes(10));
    assert_eq!(
        admit(&sender, &status, message(&settings, 4), disconnected),
        ObservationAdmission::Unavailable
    );
    assert_eq!(
        (
            status.depth.load(Ordering::Relaxed),
            status.bytes.load(Ordering::Relaxed),
            status.drops.load(Ordering::Relaxed)
        ),
        (0, 0, 2)
    );
    let losses = status.losses.lock().unwrap();
    assert_eq!(
        losses
            .iter()
            .map(|loss| (loss.provider_sequence, loss.cause_code))
            .collect::<Vec<_>>(),
        [
            (2, ObservationLossCause::IngressFull as u16),
            (4, ObservationLossCause::IngressDisconnected as u16)
        ]
    );
}

#[test]
fn commit_never_subtracts_counters_already_consumed_by_worker() {
    let status = crate::observation::RecorderStatus::new(2, 8, 100, false);
    let mut reservation = Reservation::item(&status).unwrap();
    assert!(reservation.reserve_bytes(10));
    // Deterministic worker-before-send-return interleaving after native send.
    status.bytes.fetch_sub(10, Ordering::Relaxed);
    status.depth.fetch_sub(1, Ordering::Relaxed);
    reservation.commit();
    assert_eq!(
        (
            status.depth.load(Ordering::Relaxed),
            status.bytes.load(Ordering::Relaxed)
        ),
        (0, 0)
    );
}

#[test]
fn invalid_ordinary_at_full_preserves_frozen_full_before_materialization() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    for sequence in 1..=2 {
        assert_eq!(
            recorder.try_record(trade(&settings, sequence), settings.clone()),
            ObservationAdmission::Accepted
        );
    }
    let before = recorder.status(ObservationFamily::ExecutedTrade);
    let mut invalid = trade(&settings, 3);
    invalid.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: f64::NAN,
        total_quantity: 1.0,
    };
    let calls = AtomicU64::new(0);
    assert_eq!(
        recorder.try_record_with_metrics_lazy(invalid, settings, || {
            calls.fetch_add(1, Ordering::Relaxed);
            Box::new([])
        }),
        ObservationAdmission::Full
    );
    let after = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!((after.depth, after.bytes), (before.depth, before.bytes));
    assert_eq!(after.drops, before.drops + 1);
    assert!(after.last_error.is_none());
}

#[test]
fn public_byte_full_rolls_back_item_only_then_retry_succeeds() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    let status = &recorder.families[0].status;
    // Another producer owns these counters before its send. No queue resize.
    status.depth.store(1, Ordering::Relaxed);
    status.bytes.store(status.byte_capacity, Ordering::Relaxed);
    let outcome = recorder.try_record(trade(&settings, 1), settings.clone());
    let observed = (
        status.depth.load(Ordering::Relaxed),
        status.bytes.load(Ordering::Relaxed),
        status.drops.load(Ordering::Relaxed),
    );
    status.bytes.store(0, Ordering::Relaxed);
    status.depth.store(0, Ordering::Relaxed);
    assert_eq!(outcome, ObservationAdmission::Full);
    assert_eq!(observed, (1, status.byte_capacity, 1));
    {
        let losses = status.losses.lock().unwrap();
        assert_eq!(losses.len(), 1);
        assert_eq!(
            losses[0].cause_code,
            ObservationLossCause::IngressFull as u16
        );
        assert_eq!(losses[0].provider_sequence, 1);
    }
    assert_eq!(
        recorder.try_record(trade(&settings, 2), settings),
        ObservationAdmission::Accepted
    );
}

#[test]
fn settings_and_lifecycle_rejections_leave_callback_and_reservations_untouched() {
    let fixture = Fixture::new();
    let recorder = fixture.recorder();
    let settings = recorder.settings.clone();
    let other = SettingsPort::new()
        .apply(settings.candidate().clone())
        .unwrap();
    let calls = AtomicU64::new(0);
    let metrics = || -> Box<[MetricSnapshot]> {
        calls.fetch_add(1, Ordering::Relaxed);
        Box::new([])
    };
    assert_eq!(
        recorder.try_record_with_metrics_lazy(trade(&settings, 1), other, metrics),
        ObservationAdmission::StaleSettings
    );
    let write = recorder.families[0].lifecycle.write().unwrap();
    assert_eq!(
        recorder.try_record_with_metrics_lazy(trade(&settings, 2), settings.clone(), metrics),
        ObservationAdmission::Unavailable
    );
    drop(write);
    recorder.families[0].status.terminal();
    assert_eq!(
        recorder.try_record_with_metrics_lazy(trade(&settings, 3), settings, metrics),
        ObservationAdmission::Unavailable
    );
    let status = recorder.status(ObservationFamily::ExecutedTrade);
    assert_eq!((status.depth, status.bytes, status.drops), (0, 0, 0));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

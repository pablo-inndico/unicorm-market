use std::{path::PathBuf, sync::Arc};

use v2_market_dataset::RpiDepthRecorderPressure;
use v2_market_observation::{
    IdentityProvenance, LimitationCode, LimitationSet, MarketFamily, ObservationSnapshot,
    PairIdentity, RpiDepthAvailability, RpiDepthBookSnapshot, RpiDepthQualitySnapshot,
    SourceIdentity, SourceRoute, VenueId,
};
use v2_runtime_core::{InstrumentGrid, SettingsCandidate, SettingsPort};

use super::{
    ActivePipeline, InstalledPlan, ObservationAppendixRead, ObservationPipeline,
    cleanup::{CleanupRoot, PayloadGate, jobs::JobPolicy},
    completion::{ActorExit, OwnerCompletion, RecoveryWitness, ledger::CompletionLedger},
    ingress::ObservationIngress,
    open_interest_audit::{CaptureBindingAuthority, OpenInterestAuditIngress},
    open_interest_source::supervisor::OpenInterestHistorySupervisor,
    reference_source::{BinanceReferenceSamplerFactory, supervisor::ReferenceSourceSupervisor},
    rpi_depth_ingress::RpiDepthIngressSnapshot,
    rpi_depth_status::RpiDepthRuntimeSnapshot,
    rpi_depth_supervisor::{RpiDepthSupervisor, RpiDepthTransport, RpiDepthTransportFactory},
    status::ObservationCache,
};

struct UnavailableFactory;

impl RpiDepthTransportFactory for UnavailableFactory {
    fn start(
        &self,
        _config: v2_market_data_binance::rpi_depth::RpiDepthConfig,
    ) -> Result<Box<dyn RpiDepthTransport>, String> {
        Err("test transport unavailable".to_owned())
    }
}

fn settings(rpi_enabled: bool) -> v2_runtime_core::SharedSettingsSnapshot {
    settings_for_pair(rpi_enabled, "BTCUSDT")
}

fn settings_for_pair(rpi_enabled: bool, pair: &str) -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal(pair);
    candidate.observation_policy.operator_appendix_enabled = true;
    candidate.observation_policy.rpi_depth_source = rpi_enabled;
    port.apply(candidate).expect("operator settings")
}

fn rpi_snapshot(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    availability: RpiDepthAvailability,
    with_book: bool,
) -> RpiDepthRuntimeSnapshot {
    let grid = InstrumentGrid::from_increments("0.10", "0.001").expect("grid");
    let identity = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").expect("pair"),
        SourceRoute::RpiDepth,
        IdentityProvenance::PayloadVerified,
        41,
        settings.revision(),
        settings.fingerprint(),
    );
    RpiDepthRuntimeSnapshot {
        settings_revision: settings.revision(),
        settings_fingerprint: settings.fingerprint(),
        transport_failure_reason: None,
        observed_cadence_us: Some(456_789),
        best_bid_ticks: Some(1_000),
        best_ask_ticks: Some(1_001),
        ingress_pressure: RpiDepthIngressSnapshot {
            item_capacity: 512,
            byte_capacity: 8_388_608,
            depth: 7,
            bytes: 4_096,
            item_high_water: 33,
            byte_high_water: 65_536,
            drops: 4,
            loss_boundaries: 2,
            lineage_overflow: 1,
        },
        recorder_enabled: true,
        recorder_pressure: Some(RpiDepthRecorderPressure {
            available: true,
            item_capacity: 256,
            byte_capacity: 8_388_608,
            depth: 6,
            high_water: 29,
            retained_bytes: 8_192,
            byte_high_water: 131_072,
            drops: 3,
            lineage_overflow: 1,
            segments: 12,
            records: 345,
        }),
        book: with_book.then(|| RpiDepthBookSnapshot {
            identity,
            snapshot_update_id: 850,
            last_update_id: 900,
            apply_ordinal: 12,
            event_time_us: 10,
            transport_receive_time_us: 20,
            admission_time_us: 30,
            grid,
            bids: Arc::from([grid.parse_exact_level("100.00", "1.000").expect("bid")]),
            asks: Arc::from([grid.parse_exact_level("100.10", "2.000").expect("ask")]),
            retained_bid_levels: 1,
            retained_ask_levels: 1,
            checksum: 44,
            provider_hides_crossed_levels: true,
        }),
        quality: RpiDepthQualitySnapshot {
            availability,
            source_generation: 41,
            freshness_age_us: Some(777),
            continuous: true,
            retained_bid_levels: 17,
            retained_ask_levels: 19,
            bid_depth_coverage_bps: 4_321,
            ask_depth_coverage_bps: 8_765,
            join_skew_us: Some(3),
            join_ready: false,
            recovery_count: 9,
            limitations: LimitationSet::from_codes([LimitationCode::SequenceGap]),
        },
    }
}

#[test]
fn operator_appendix_preserves_the_exact_transport_failure_reason() {
    let settings = settings(true);
    let reason = "RPI DNS failed: no resolver response";
    let mut failed = rpi_snapshot(&settings, RpiDepthAvailability::Unavailable, false);
    failed.transport_failure_reason = Some(Arc::from(reason));
    let pipeline = pipeline(settings, failed);

    let appendix = match pipeline.try_operator_appendix() {
        ObservationAppendixRead::Ready(Some(value)) => value,
        _ => panic!("failed RPI source must publish a coherent appendix"),
    };
    let encoded_reason = reason
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert!(
        payload(&appendix).contains(&format!(",h{encoded_reason}")),
        "operator appendix lost the exact transport reason"
    );
}

fn pipeline(
    settings: v2_runtime_core::SharedSettingsSnapshot,
    rpi: RpiDepthRuntimeSnapshot,
) -> ObservationPipeline {
    let (ingress, _receiver) = ObservationIngress::bounded(settings.clone());
    let cache = ObservationCache::new();
    assert!(cache.publish(Arc::new(ObservationSnapshot::empty(
        settings.revision(),
        settings.fingerprint(),
        1_000,
    ))));
    let supervisor = Arc::new(RpiDepthSupervisor::start(Arc::new(UnavailableFactory)));
    assert!(supervisor.publish_snapshot_for_test(rpi));
    let gate = PayloadGate::new();
    let ledger = CompletionLedger::new();
    let (completion, publisher) = OwnerCompletion::pair(settings.clone(), ledger.clone());
    let (audit, _audit_receiver) = OpenInterestAuditIngress::bounded_with_gate(
        8,
        CaptureBindingAuthority::default(),
        ingress.publication_gate(),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let (parent, child) = loop {
        if let Ok(root) = CleanupRoot::global()
            && let Some(pair) = root.reserve_pair()
        {
            break pair;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "projection fixture role capacity"
        );
        std::thread::yield_now();
    };
    let child_monitor = child.monitor();
    let child = child
        .spawn(JobPolicy::Leaf, |running| {
            while running.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
        })
        .unwrap();
    let actor = parent
        .spawn(
            JobPolicy::from_reserved_child(
                publisher,
                &child_monitor,
                gate.try_acquire().unwrap(),
                [ingress.release_probe(), audit.release_probe()],
            ),
            move |running| {
                while running.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                child.request_stop();
                while child.receipt().read().is_none() {
                    std::thread::yield_now();
                }
                ActorExit::after_cleanup(Ok(()), RecoveryWitness::for_test())
            },
        )
        .unwrap();
    ObservationPipeline {
        top_position_supervisor: std::sync::Arc::new(
            super::top_position_source::supervisor::TopPositionSupervisor::without_lane(),
        ),
        top_account_supervisor: std::sync::Arc::new(
            super::top_account_source::supervisor::TopAccountSupervisor::without_lane(),
        ),
        active: Arc::new(std::sync::RwLock::new(Some(InstalledPlan {
            active: Some(ActivePipeline {
                ingress,
                audit,
                actor,
                child: child_monitor,
                completion,
                epoch: 0,
            }),
            settings,
            acknowledgements: 0,
            gap_mask: 0,
            pending_reason: None,
        }))),
        cache,
        recording_root: PathBuf::new(),
        base_recorder_status: None,
        base_capture_link: None,
        rpi_supervisor: supervisor,
        payload_gate: gate,
        ledger,
        activation_epoch: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        reference_supervisor: Arc::new(
            ReferenceSourceSupervisor::start(Arc::new(BinanceReferenceSamplerFactory))
                .expect("reference supervisor"),
        ),
        open_interest_history_supervisor: Arc::new(
            OpenInterestHistorySupervisor::start().expect("OI history supervisor"),
        ),
        positioning_supervisor: Arc::new(
            super::positioning_source::supervisor::PositioningSupervisor::isolated(),
        ),
        current_open_interest_generation: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        current_open_interest_quality_sequence: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        current_open_interest_status: Arc::new(std::sync::RwLock::new(None)),
    }
}

fn payload(appendix: &str) -> String {
    let mut parts = appendix.split(':');
    assert_eq!(parts.next(), Some("obs1"));
    let expected: usize = parts.next().expect("length").parse().expect("number");
    let hexadecimal = parts.next().expect("payload");
    assert!(parts.next().is_none());
    let bytes = hexadecimal
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("hex"), 16).expect("byte"))
        .collect::<Vec<_>>();
    assert_eq!(bytes.len(), expected);
    String::from_utf8(bytes).expect("UTF-8")
}

#[test]
fn operator_passes_rpi_sentinels_without_recalculation_and_keeps_generations_independent() {
    let settings = settings(true);
    let pipeline = pipeline(
        settings.clone(),
        rpi_snapshot(&settings, RpiDepthAvailability::Ready, true),
    );
    let appendix = match pipeline.try_operator_appendix() {
        ObservationAppendixRead::Ready(Some(value)) => value,
        _ => panic!("coherent RPI appendix must be ready"),
    };
    let payload = payload(&appendix);
    let expected = format!(
        ";r2,{},{},2,41,1,777,1,17,19,4321,8765,0,1,3,9,1,1,2,BTCUSDT,4,2,41,900,12,1,44,0.8,1,456789,1,1000,1,1001,512,7,33,8388608,4096,65536,4,2,1,1,1,1,256,6,29,8388608,8192,131072,3,1,12,345",
        settings.revision(),
        settings.fingerprint(),
    );
    assert!(payload.contains(&expected), "payload was {payload}");
}

#[test]
fn unavailable_is_coherent_but_cross_revision_and_mid_read_replacement_are_delayed() {
    let settings = settings(true);
    let pipeline = pipeline(
        settings.clone(),
        rpi_snapshot(&settings, RpiDepthAvailability::Unavailable, false),
    );
    assert!(matches!(
        pipeline.try_operator_appendix(),
        ObservationAppendixRead::Ready(Some(_))
    ));

    let other = settings_for_pair(true, "ETHUSDT");
    let replacement = rpi_snapshot(&other, RpiDepthAvailability::Ready, true);
    pipeline
        .rpi_supervisor
        .with_cache_write_lock_for_test(|slot| {
            *slot = Some(Arc::new(replacement));
            assert!(matches!(
                pipeline.try_operator_appendix(),
                ObservationAppendixRead::Delayed
            ));
        });
    assert!(matches!(
        pipeline.try_operator_appendix(),
        ObservationAppendixRead::Delayed
    ));
}

#[test]
fn disabled_rpi_preserves_the_prior_appendix_without_an_rpi_section() {
    let settings = settings(false);
    let pipeline = pipeline(
        settings.clone(),
        rpi_snapshot(&settings, RpiDepthAvailability::Ready, true),
    );
    let appendix = match pipeline.try_operator_appendix() {
        ObservationAppendixRead::Ready(Some(value)) => value,
        _ => panic!("generic appendix must remain ready"),
    };
    assert!(!payload(&appendix).contains(";r,"));
}

#[test]
fn rpi_section_obeys_the_existing_appendix_byte_bound() {
    let settings = settings(true);
    let pipeline = pipeline(
        settings.clone(),
        rpi_snapshot(&settings, RpiDepthAvailability::Ready, true),
    );
    let snapshot = pipeline.snapshot().expect("projection fixture snapshot");
    let rpi = pipeline.rpi_supervisor.try_snapshot();
    let super::rpi_depth_status::RpiDepthStateCacheRead::Ready(rpi) = rpi else {
        panic!("fixture RPI cache");
    };
    assert!(super::status::encode_operator_appendix(&snapshot, rpi.as_deref(), 1).is_none());
}

#[test]
fn diagnostic_contention_and_poison_never_veto_healthy_or_disabled_composite_publication() {
    let settings = settings(false);
    let pipeline = pipeline(
        settings.clone(),
        rpi_snapshot(&settings, RpiDepthAvailability::Ready, true),
    );
    let mut cursor = None;
    pipeline.ledger.with_lock_for_test(|| {
        assert!(pipeline.take_completion_diagnostic(&mut cursor).is_none());
        assert!(
            cursor.is_none(),
            "busy metadata must not acknowledge a diagnostic"
        );
        assert!(matches!(
            pipeline.try_operator_appendix(),
            ObservationAppendixRead::Ready(Some(_))
        ));
    });
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pipeline
            .ledger
            .with_lock_for_test(|| panic!("controlled diagnostic-only poison"));
    }));
    assert!(poisoned.is_err());
    let diagnostic = pipeline.take_completion_diagnostic(&mut cursor).unwrap();
    assert!(diagnostic.contains("poisoned=true"));
    assert!(diagnostic.contains("first_cause=unavailable"));
    assert!(
        pipeline.take_completion_diagnostic(&mut cursor).is_none(),
        "identical diagnostics must be deduplicated"
    );
    assert!(matches!(
        pipeline.try_operator_appendix(),
        ObservationAppendixRead::Ready(Some(_))
    ));
    let disabled = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    assert!(pipeline.apply_settings(disabled));
    assert!(matches!(
        pipeline.try_operator_appendix(),
        ObservationAppendixRead::Ready(None)
    ));
}

#[test]
fn retained_a_failure_is_reported_with_original_identity_without_vetoing_healthy_b() {
    use super::completion::{BoundedFailure, JoinDisposition};
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.operator_appendix_enabled = true;
    let a = port.apply(candidate.clone()).unwrap();
    candidate.leverage = 3.0;
    let b = port.apply(candidate).unwrap();
    let pipeline = pipeline(
        b.clone(),
        rpi_snapshot(&b, RpiDepthAvailability::Ready, true),
    );
    let (_cancelled_a, mut publisher) = OwnerCompletion::pair(a.clone(), pipeline.ledger.clone());
    assert!(
        publisher.try_complete(JoinDisposition::NotSpawned(Err(BoundedFailure::new(
            "original A cancellation"
        ))))
    );
    let mut cursor = None;
    let diagnostic = pipeline.take_completion_diagnostic(&mut cursor).unwrap();
    assert!(diagnostic.contains(&format!(
        "first_revision={};first_fingerprint={:016x}",
        a.revision(),
        a.fingerprint()
    )));
    assert!(diagnostic.contains("original A cancellation"));
    assert!(diagnostic.contains("coherent=true"));
    assert!(pipeline.take_completion_diagnostic(&mut cursor).is_none());
    assert!(
        matches!(
            pipeline.try_operator_appendix(),
            ObservationAppendixRead::Ready(Some(_))
        ),
        "A diagnostic must not taint B's independent publication"
    );
}

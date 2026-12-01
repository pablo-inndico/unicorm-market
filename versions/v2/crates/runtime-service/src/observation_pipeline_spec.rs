pub(crate) mod online_point_fixture_spec;
mod paired_fixture;
mod refusal_spec;
use crate::evidence_pipeline_worker::capture_fixture::CaptureFixture;
use paired_fixture::canonical_trade_matching;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
#[cfg(unix)]
use std::ffi::CString;
#[cfg(unix)]
use std::io::Read;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};
use std::{
    fs,
    path::{Path, PathBuf},
};
use v2_market_data_binance::{
    AdapterConfig, AggregateTradeCompanion, AggregateTradeCompanionDisposition,
    AggregateTradeIdentityProvenance, FuturesMarketFamily, SourceProvenanceAuthority,
    parse_event_with_companion,
};
use v2_market_dataset::{
    AsyncDatasetRecorder, BaseCaptureRunId, DatasetRecord, ObservationRecorderSet,
};
use v2_market_observation::{
    DataClass, FamilyCoverage, IdentityProvenance, LimitationCode, MarketFamily, MetricId,
    MetricSnapshot, Observation, ObservationAvailability, ObservationFamily, ObservationHeader,
    ObservationPayload, PairIdentity, ProviderBasisPeriod, ProviderBasisRecordKind,
    ProviderSampleIdentity, ReferenceFact, ReferenceFactBatch, RpiExecutedTrade, RpiReducerOutcome,
    SourceIdentity as ObservationSourceIdentity, SourceRoute, TradeSide, TypedObservation, VenueId,
};
use v2_runtime_core::{
    AggressorSide, AggressorTradeEvent, EvidenceSnapshot, MarketEvent, ReferencePriceEvent,
    SettingsCandidate, SettingsPort, SourceIdentity as RuntimeSourceIdentity, SourceVenue,
};

use crate::observation_pipeline::{
    CaptureBinding, CaptureBindingAuthority, ObservationPipeline,
    ingress::{AdmissionPhase, IngressOutcome, ObservationIngress},
    mapper::{ObservationWorkItem, direct_work_item, map_accepted_event, monotonic_now_us},
    rpi_trade::{RpiTradeState, map_aggregate_trade_companion},
};

static NEXT_PATH: AtomicU64 = AtomicU64::new(1);
static MEASURE_LOAD_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
static LOAD_ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);
static LOAD_ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOCATOR_LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static LOAD_HIGH_WATER_BYTES: AtomicUsize = AtomicUsize::new(0);
static HANDOFF_ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);
static HANDOFF_ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

#[cfg(unix)]
#[path = "positioning_owner_load_spec.rs"]
mod positioning_owner_load_spec;

#[cfg(unix)]
#[path = "top_account_owner_load_spec.rs"]
mod top_account_owner_load_spec;

#[cfg(unix)]
#[path = "positioning_async_load_spec.rs"]
mod positioning_async_load_spec;

#[cfg(unix)]
#[path = "top_account_async_load_spec.rs"]
mod top_account_async_load_spec;

#[path = "continuation_model_allocation_spec.rs"]
mod continuation_model_allocation_spec;

#[path = "observation_pipeline/ingress/wake_runtime_spec.rs"]
mod owner_wake;

#[path = "processing_timing_spec.rs"]
pub(crate) mod processing_timing_spec;

#[cfg(unix)]
#[path = "load_process_spec.rs"]
mod load_process_spec;

#[cfg(unix)]
#[path = "handoff_allocation_spec.rs"]
mod handoff_allocation_spec;

#[cfg(unix)]
fn numerical_handoff_allocation_scope<T>(operation: impl FnOnce() -> T) -> T {
    count_local_handoff_allocations(operation).0
}

/// Releases paused test producers even when an assertion unwinds the test.
pub(crate) struct PausedPublication {
    entered: std::sync::mpsc::Receiver<()>,
    resume: Option<std::sync::mpsc::SyncSender<()>>,
    worker: Option<std::thread::JoinHandle<IngressOutcome>>,
}

impl PausedPublication {
    pub(crate) fn spawn(
        publish: impl FnOnce(
            std::sync::mpsc::SyncSender<()>,
            std::sync::mpsc::Receiver<()>,
        ) -> IngressOutcome
        + Send
        + 'static,
    ) -> Self {
        let (entered_tx, entered) = std::sync::mpsc::sync_channel(1);
        let (resume, resume_rx) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || publish(entered_tx, resume_rx));
        Self {
            entered,
            resume: Some(resume),
            worker: Some(worker),
        }
    }

    pub(crate) fn wait_entered(&self) {
        self.entered
            .recv_timeout(Duration::from_secs(2))
            .expect("producer did not reach its pause");
    }

    pub(crate) fn finish(mut self) -> IngressOutcome {
        if let Some(resume) = self.resume.take() {
            let _ = resume.send(());
        }
        self.worker
            .take()
            .unwrap()
            .join()
            .expect("publisher panicked")
    }
}

impl Drop for PausedPublication {
    fn drop(&mut self) {
        if let Some(resume) = self.resume.take() {
            let _ = resume.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

thread_local! {
    static MEASURE_HANDOFF_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
    static LOCAL_HANDOFF_ALLOCATION_CALLS: Cell<usize> = const { Cell::new(0) };
}

/// Isolated per-thread proof, without resetting the numerical load gate's
/// process-wide counters or counting allocations made by concurrent tests.
pub(crate) fn count_local_handoff_allocations<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            MEASURE_HANDOFF_ALLOCATIONS.with(|enabled| enabled.set(self.0));
        }
    }
    let prior = MEASURE_HANDOFF_ALLOCATIONS.with(|enabled| enabled.replace(true));
    let restore = Restore(prior);
    let before = LOCAL_HANDOFF_ALLOCATION_CALLS.with(Cell::get);
    let result = operation();
    drop(restore);
    let calls = LOCAL_HANDOFF_ALLOCATION_CALLS.with(Cell::get) - before;
    (result, calls)
}

struct LoadCountingAllocator;

unsafe impl GlobalAlloc for LoadCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            continuation_model_allocation_spec::OWNED.on_alloc(pointer as usize, layout.size());
            observe_allocation(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        continuation_model_allocation_spec::OWNED.on_free(pointer as usize);
        observe_deallocation(layout.size());
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            continuation_model_allocation_spec::OWNED.on_alloc(pointer as usize, layout.size());
            observe_allocation(layout.size());
        }
        pointer
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        continuation_model_allocation_spec::OWNED.on_realloc();
        let resized = unsafe { System.realloc(pointer, layout, size) };
        if !resized.is_null() {
            if size >= layout.size() {
                observe_live_growth(size - layout.size());
            } else {
                observe_deallocation(layout.size() - size);
            }
        }
        if MEASURE_LOAD_ALLOCATIONS.load(Ordering::Relaxed) {
            LOAD_ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
            LOAD_ALLOCATED_BYTES.fetch_add(size, Ordering::Relaxed);
        }
        observe_handoff_allocation(size);
        resized
    }
}

#[global_allocator]
static LOAD_ALLOCATOR: LoadCountingAllocator = LoadCountingAllocator;

fn observe_allocation(bytes: usize) {
    let live = observe_live_growth(bytes);
    if MEASURE_LOAD_ALLOCATIONS.load(Ordering::Relaxed) {
        LOAD_ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        LOAD_ALLOCATED_BYTES.fetch_add(bytes, Ordering::Relaxed);
        LOAD_HIGH_WATER_BYTES.fetch_max(live, Ordering::Relaxed);
    }
    observe_handoff_allocation(bytes);
}

fn observe_live_growth(bytes: usize) -> usize {
    let live = ALLOCATOR_LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    if MEASURE_LOAD_ALLOCATIONS.load(Ordering::Relaxed) {
        LOAD_HIGH_WATER_BYTES.fetch_max(live, Ordering::Relaxed);
    }
    live
}

fn observe_deallocation(bytes: usize) {
    let _ = ALLOCATOR_LIVE_BYTES.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |live| {
        Some(live.saturating_sub(bytes))
    });
}

fn observe_handoff_allocation(bytes: usize) {
    MEASURE_HANDOFF_ALLOCATIONS.with(|measure| {
        if measure.get() {
            LOCAL_HANDOFF_ALLOCATION_CALLS.with(|calls| calls.set(calls.get() + 1));
            HANDOFF_ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
            HANDOFF_ALLOCATED_BYTES.fetch_add(bytes, Ordering::Relaxed);
        }
    });
}

fn settings_with_trade_bridge(enabled: bool) -> v2_runtime_core::SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = enabled;
    port.apply(candidate).expect("valid observation policy")
}

fn apply_settings_with_retry(
    pipeline: &ObservationPipeline,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !pipeline.apply_settings(settings.clone()) || !pipeline.ordinary_ready_for_test(settings)
    {
        assert!(
            Instant::now() < deadline,
            "retryable Settings publication did not converge"
        );
        std::thread::yield_now();
    }
}

fn base_capture_status(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    label: &str,
) -> (
    AsyncDatasetRecorder,
    BaseCaptureRunId,
    CaptureFixture,
    PathBuf,
) {
    let root = unique_root(label);
    let recorder = AsyncDatasetRecorder::start(settings.clone(), root.clone()).unwrap();
    let status = recorder.status();
    let capture_run_id = BaseCaptureRunId::new(status.capture_run_id.clone()).unwrap();
    (
        recorder,
        capture_run_id,
        CaptureFixture::new(settings, Arc::new(RwLock::new(status))),
        root,
    )
}

fn accepted_trade(settings: &v2_runtime_core::SharedSettingsSnapshot) -> MarketEvent {
    accepted_trade_at(settings, 77)
}

fn accepted_trade_at(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    sequence: u64,
) -> MarketEvent {
    MarketEvent::AggressorTrade(AggressorTradeEvent {
        source: RuntimeSourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence,
            event_time_us: 1_000,
            receive_time_us: 1_005,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        side: AggressorSide::Buy,
        price: 100.25,
        quantity: 2.5,
    })
}

fn accepted_reference(settings: &v2_runtime_core::SharedSettingsSnapshot) -> MarketEvent {
    MarketEvent::ReferencePrice(ReferencePriceEvent {
        source: RuntimeSourceIdentity {
            venue: SourceVenue::FuturesPerpetual,
            instrument: "BTCUSDT".to_owned(),
            sequence: 91,
            event_time_us: 2_000,
            receive_time_us: 2_004,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        mark_price: 100.0,
        index_price: Some(99.9),
        estimated_settle_price: None,
        funding_rate: Some(0.0001),
        next_funding_time_us: Some(5_000),
    })
}

fn rich_companion(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
    receive_time_us: u64,
    total_quantity: f64,
    non_rpi_quantity: Option<f64>,
) -> AggregateTradeCompanion {
    AggregateTradeCompanion::new(
        FuturesMarketFamily::UsdM,
        AggregateTradeIdentityProvenance::PayloadVerified,
        false,
        "BTCUSDT",
        sequence,
        receive_time_us.saturating_sub(5),
        receive_time_us,
        100.25,
        total_quantity,
        non_rpi_quantity,
        false,
        generation,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap()
}

fn direct_trade(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    generation: u64,
    sequence: u64,
    receive_time_us: u64,
) -> TypedObservation {
    let source = ObservationSourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::FuturesPublicTrade,
        IdentityProvenance::PayloadVerified,
        generation,
        settings.revision(),
        settings.fingerprint(),
    );
    Observation::new(
        ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ExecutedTrade,
            ProviderSampleIdentity::new(
                source,
                sequence,
                receive_time_us.saturating_sub(5),
                receive_time_us,
            )
            .unwrap(),
            [],
        ),
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.25,
            total_quantity: 2.5,
        },
    )
}

fn unique_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "v2-pipeline-{label}-{}-{}",
        std::process::id(),
        NEXT_PATH.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn disabled_policy_emits_no_compatibility_observation() {
    let settings = settings_with_trade_bridge(false);
    assert!(map_accepted_event(&accepted_trade(&settings), &settings).is_none());
}

#[test]
fn retired_pipeline_rejects_old_external_ingress_without_claiming_a_new_loss() {
    let settings = settings_with_trade_bridge(true);
    let pipeline = ObservationPipeline::new();
    assert!(pipeline.apply_settings(settings.clone()));
    let ingress = pipeline.active_ingress_for_test();
    let finished = pipeline.active_completion();
    let joined = pipeline.active_owner_joined_for_test();
    let disabled = SettingsPort::new()
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .unwrap();
    assert!(pipeline.apply_settings(disabled.clone()));
    let deadline = Instant::now() + Duration::from_secs(2);
    while !joined() {
        assert!(
            Instant::now() < deadline,
            "retired owner did not actually join"
        );
        std::thread::yield_now();
    }
    let before = ingress
        .snapshot()
        .family(ObservationFamily::ExecutedTrade)
        .copied()
        .unwrap();
    let item = map_accepted_event(&accepted_trade(&settings), &settings).unwrap();
    assert_eq!(
        ingress.try_publish(item),
        IngressOutcome::Unavailable,
        "a closed external ingress must reject before binding or sending"
    );
    let after = ingress
        .snapshot()
        .family(ObservationFamily::ExecutedTrade)
        .copied()
        .unwrap();
    assert_eq!(
        after.drops, before.drops,
        "post-closure attempts must not be attributed to the retired capture"
    );
    assert!(
        !finished.finished(),
        "source-held payload must retain its permit after native join"
    );
    drop(ingress);
    while !finished.finished() {
        let _ = pipeline.apply_settings(disabled.clone());
        assert!(
            Instant::now() < deadline,
            "destroyed retired payload did not complete"
        );
        std::thread::yield_now();
    }
}

#[test]
fn owner_drains_publishers_paused_before_binding_and_before_send() {
    for explicit_loss in [false, true] {
        for phase in [AdmissionPhase::BeforeBinding, AdmissionPhase::BeforeSend] {
            let root = unique_root("paused-publisher-recording");
            let port = SettingsPort::new();
            let mut candidate = SettingsCandidate::minimal("BTCUSDT");
            candidate.observation_policy.executed_trade_bridge = true;
            candidate.observation_policy.companion_recording_enabled = true;
            let settings = port.apply(candidate).unwrap();
            let (base, capture, status, base_root) =
                base_capture_status(&settings, "paused-publisher-base");
            let pipeline =
                ObservationPipeline::with_recording_root_and_status(root.clone(), status.link());
            apply_settings_with_retry(&pipeline, &settings);
            wait_for_recorder(&pipeline);
            let ingress = pipeline.active_ingress_for_test();
            let completion = pipeline.active_completion();
            let producer_ingress = ingress.clone();
            let item = map_accepted_event(&accepted_trade_at(&settings, 77), &settings).unwrap();
            let paused = PausedPublication::spawn(move |entered, resume| {
                let observer = |observed| {
                    if observed == phase {
                        entered.send(()).unwrap();
                        let _ = resume.recv_timeout(Duration::from_secs(5));
                    }
                };
                if explicit_loss {
                    producer_ingress.record_loss_observed(
                        crate::observation_pipeline::mapper::loss_from_observation(
                            &item.observation,
                        ),
                        observer,
                    );
                    IngressOutcome::Accepted
                } else {
                    producer_ingress.try_publish_observed(item, observer)
                }
            });
            paused.wait_entered();
            let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
            apply_settings_with_retry(&pipeline, &disabled);
            assert!(ingress.is_closed());
            let deadline = Instant::now() + Duration::from_secs(2);
            while !ingress.closure_observed_for_test() {
                assert!(
                    Instant::now() < deadline,
                    "owner did not observe closed admission"
                );
                std::thread::yield_now();
            }
            assert!(!ingress.publishers_finished());
            assert!(
                !completion.finished(),
                "completion must wait for the admitted publisher"
            );
            assert_eq!(paused.finish(), IngressOutcome::Accepted);
            drop(ingress);
            let deadline = Instant::now() + Duration::from_secs(5);
            while !completion.finished() {
                assert!(
                    Instant::now() < deadline,
                    "owner did not drain and finalize"
                );
                std::thread::yield_now();
            }
            let recorded = v2_market_dataset::read_observation_family(
                &root,
                &capture,
                settings.revision(),
                settings.fingerprint(),
                ObservationFamily::ExecutedTrade,
            )
            .expect("fully finalized capture");
            assert_eq!(recorded.records.len(), usize::from(!explicit_loss));
            if explicit_loss {
                assert_eq!(recorded.losses.len() as u64 + recorded.lineage_overflow, 1);
                if let Some(loss) = recorded.losses.first() {
                    assert_eq!(loss.provider_sequence, 77);
                }
            } else {
                assert_eq!(
                    recorded.records[0]
                        .observation
                        .header
                        .sample
                        .provider_sequence,
                    77
                );
            }
            drop(base);
            fs::remove_dir_all(base_root).unwrap();
            fs::remove_dir_all(root).unwrap();
        }
    }
}

#[test]
fn closing_external_admission_also_rejects_explicit_loss_producers() {
    let settings = settings_with_trade_bridge(true);
    let (ingress, _receiver) = ObservationIngress::bounded(settings);
    ingress.close();
    ingress.record_loss(
        crate::observation_pipeline::ingress::ObservationIngressLoss {
            family: ObservationFamily::ExecutedTrade,
            source_generation: 1,
            provider_sequence: 77,
            event_time_us: 1_000,
            receive_time_us: 1_005,
        },
    );
    assert!(ingress.publishers_finished());
    assert!(ingress.take_losses().is_empty());
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ExecutedTrade)
            .unwrap()
            .drops,
        0
    );
}

#[test]
fn accepted_trade_maps_after_acceptance_with_exact_settings_allocation() {
    let settings = settings_with_trade_bridge(true);
    let item = map_accepted_event(&accepted_trade(&settings), &settings)
        .expect("enabled accepted trade maps");

    assert!(Arc::ptr_eq(&item.settings, &settings));
    assert_eq!(
        item.observation.header.data_class,
        DataClass::DirectMarketEvent
    );
    assert_eq!(
        item.observation.header.family,
        ObservationFamily::ExecutedTrade
    );
    assert_eq!(item.observation.header.sample.provider_sequence, 77);
    assert_eq!(item.observation.header.sample.receive_lag_us(), 5);
    assert_eq!(
        item.observation.payload,
        ObservationPayload::ExecutedTrade {
            side: TradeSide::Buy,
            price: 100.25,
            total_quantity: 2.5,
        }
    );
}

#[test]
fn accepted_trade_projects_one_typed_perpetual_fact_with_aggregate_limitation() {
    let settings = settings_with_trade_bridge(true);
    let item = map_accepted_event(&accepted_trade(&settings), &settings)
        .expect("enabled accepted trade maps");
    let facts = ReferenceFactBatch::from_observation(&item.observation)
        .expect("accepted trade has one typed reference fact");

    assert_eq!(facts.len(), 1);
    let Some(ReferenceFact::PerpetualTrade(fact)) = facts.get(0) else {
        panic!("accepted Futures trade must remain a perpetual trade fact");
    };
    assert_eq!(fact.price, 100.25);
    assert!(
        fact.limitations
            .contains(LimitationCode::ProviderAggregatedExecution)
    );
    assert_eq!(fact.identity.source.route, SourceRoute::FuturesPublicTrade);
}

#[test]
fn accepted_reference_projects_distinct_mark_index_and_funding_facts() {
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.reference_price_bridge = true;
    let settings = SettingsPort::new()
        .apply(candidate)
        .expect("valid reference bridge policy");
    let item = map_accepted_event(&accepted_reference(&settings), &settings)
        .expect("enabled accepted reference maps");
    let facts = ReferenceFactBatch::from_observation(&item.observation)
        .expect("accepted reference has typed facts");

    assert_eq!(facts.len(), 3);
    assert!(matches!(facts.get(0), Some(ReferenceFact::Mark(_))));
    assert!(matches!(facts.get(1), Some(ReferenceFact::Index(_))));
    assert!(matches!(
        facts.get(2),
        Some(ReferenceFact::CurrentFunding(_))
    ));
    assert_eq!(
        facts.get(0).unwrap().identity(),
        facts.get(1).unwrap().identity()
    );
    assert_eq!(
        facts.get(1).unwrap().identity(),
        facts.get(2).unwrap().identity()
    );
}

#[test]
fn aggregate_trade_companion_maps_every_rpi_fact_and_exact_settings_identity() {
    let settings = settings_with_trade_bridge(true);
    let companion = AggregateTradeCompanion::new(
        FuturesMarketFamily::UsdM,
        AggregateTradeIdentityProvenance::PayloadVerified,
        false,
        "BTCUSDT",
        77,
        1_000,
        1_005,
        100.25,
        2.5,
        Some(2.0),
        false,
        3,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    let item = map_aggregate_trade_companion(&companion, &settings).unwrap();

    assert!(Arc::ptr_eq(&item.settings, &settings));
    assert_eq!(item.observation.header.sample.source.source_generation, 3);
    assert_eq!(
        item.observation.header.sample.source.provenance,
        IdentityProvenance::PayloadVerified
    );
    assert_eq!(
        item.observation.payload,
        ObservationPayload::ExecutedTradeRpi {
            side: TradeSide::Buy,
            buyer_is_maker: false,
            price: 100.25,
            total_quantity: 2.5,
            non_rpi_quantity: Some(2.0),
        }
    );
}

#[test]
fn owner_publishes_rpi_metrics_from_the_same_rich_trade_update() {
    let settings = settings_with_trade_bridge(true);
    let now = crate::now_us();
    let companion = AggregateTradeCompanion::new(
        FuturesMarketFamily::UsdM,
        AggregateTradeIdentityProvenance::PayloadVerified,
        false,
        "BTCUSDT",
        77,
        now.saturating_sub(5),
        now,
        100.25,
        2.0,
        Some(1.0),
        false,
        3,
        settings.revision(),
        settings.fingerprint(),
    )
    .unwrap();
    let mut primary = accepted_trade(&settings);
    let MarketEvent::AggressorTrade(event) = &mut primary else {
        panic!("expected the accepted trade fixture");
    };
    event.quantity = companion.total_quantity;
    event.source.event_time_us = companion.event_time_us;
    event.source.receive_time_us = companion.receive_time_us;
    let pipeline = ObservationPipeline::new();
    pipeline.apply_settings(settings.clone());
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &primary,
            Some(v2_market_data_binance::AggregateTradeCompanionDisposition::Available(companion,)),
            &settings,
        ),
        IngressOutcome::Accepted
    );
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if let Some(snapshot) = pipeline.snapshot()
            && snapshot.metrics.len() == 2
        {
            assert_eq!(snapshot.metrics[0].value, Some(1.0));
            assert_eq!(snapshot.metrics[1].value, Some(0.5));
            let family = snapshot
                .families
                .iter()
                .find(|family| family.family == ObservationFamily::ExecutedTrade)
                .unwrap();
            assert_eq!(family.last_source.unwrap().source_generation, 3);
            let coverage = family.coverage.unwrap();
            assert_eq!(
                (coverage.complete_samples, coverage.retained_samples),
                (1, 1)
            );
            break;
        }
        assert!(Instant::now() < deadline, "RPI metrics did not publish");
        std::thread::yield_now();
    }
}

#[test]
fn owner_and_recorder_commit_only_causally_applied_rich_trades() {
    let root = unique_root("causal-rich-trades");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.dataset_policy.segment_rows = 32;
    let settings = port.apply(candidate).unwrap();
    let (base_recorder, base_capture_run_id, base_status, base_root) =
        base_capture_status(&settings, "causal-rich-trades-base");
    let pipeline =
        ObservationPipeline::with_recording_root_and_status(root.clone(), base_status.link());
    pipeline.apply_settings(settings.clone());
    wait_for_recorder(&pipeline);
    let start = crate::now_us();
    let inputs = [
        rich_companion(&settings, 1, 10, start, 2.0, Some(1.0)),
        rich_companion(&settings, 1, 10, start + 1, 2.0, Some(1.0)),
        rich_companion(&settings, 1, 9, start + 2, 2.0, Some(1.0)),
        rich_companion(&settings, 1, 11, start - 1, 2.0, Some(1.0)),
        rich_companion(&settings, 2, 1, start + 3, 4.0, Some(3.0)),
        rich_companion(&settings, 3, 1, start + 4, f64::MAX, Some(0.0)),
        rich_companion(&settings, 3, 2, start + 5, f64::MAX, Some(0.0)),
    ];
    for companion in inputs {
        assert_eq!(
            pipeline.try_publish_accepted_with_companion(
                &canonical_trade_matching(&settings, &companion),
                Some(AggregateTradeCompanionDisposition::Available(companion)),
                &settings,
            ),
            IngressOutcome::Accepted
        );
    }
    let stale = rich_companion(&settings, 2, 3, start + 6, 2.0, Some(1.0));
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &canonical_trade_matching(&settings, &stale),
            Some(AggregateTradeCompanionDisposition::Available(stale)),
            &settings,
        ),
        IngressOutcome::Unavailable,
        "stale generations must not enter owner or recorder state"
    );

    let family = wait_for_family(&pipeline, |family| {
        family.generation == 3 && family.last_sequence == 2
    });
    assert_eq!(family.observed, 2);
    let snapshot = pipeline.snapshot().unwrap();
    assert!(snapshot.metrics.iter().all(|metric| {
        metric.availability == ObservationAvailability::Partial
            && metric
                .limitations
                .contains(LimitationCode::ArithmeticOverflow)
    }));

    let disabled = port
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("disable observation pipeline");
    pipeline.apply_settings(disabled);
    let deadline = Instant::now() + Duration::from_secs(1);
    let capture = loop {
        match v2_market_dataset::read_observation_family(
            &root,
            &base_capture_run_id,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        ) {
            Ok(capture) => break capture,
            _ if Instant::now() < deadline => std::thread::yield_now(),
            other => panic!("causal companion run must close: {other:?}"),
        }
    };
    assert_eq!(capture.records.len(), 4);
    assert_eq!(
        capture
            .records
            .iter()
            .map(|record| {
                let sample = record.observation.header.sample;
                (sample.source.source_generation, sample.provider_sequence)
            })
            .collect::<Vec<_>>(),
        vec![(1, 10), (2, 1), (3, 1), (3, 2)]
    );
    drop(base_recorder);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rpi_owner_state_reports_stale_generation_without_mutating_metrics() {
    let settings = settings_with_trade_bridge(true);
    let mut state = RpiTradeState::new(&settings);
    let current = map_aggregate_trade_companion(
        &rich_companion(&settings, 2, 1, 2_000, 2.0, Some(1.0)),
        &settings,
    )
    .unwrap();
    assert_eq!(state.apply(&current), Some(RpiReducerOutcome::Applied));
    let before = state.metrics().to_vec();
    let stale = map_aggregate_trade_companion(
        &rich_companion(&settings, 1, 2, 2_001, 4.0, Some(1.0)),
        &settings,
    )
    .unwrap();

    assert_eq!(
        state.apply(&stale),
        Some(RpiReducerOutcome::RejectedGeneration)
    );
    assert_eq!(state.metrics(), before.as_slice());
}

#[test]
fn direct_sources_require_valid_types_and_the_exact_applied_settings_allocation() {
    let settings = settings_with_trade_bridge(true);
    let pipeline = ObservationPipeline::new();
    pipeline.apply_settings(settings.clone());
    let other_port = SettingsPort::new();
    let mut same_candidate = SettingsCandidate::minimal("BTCUSDT");
    same_candidate.observation_policy.executed_trade_bridge = true;
    let equal_but_distinct = other_port.apply(same_candidate).unwrap();
    assert_eq!(settings.revision(), equal_but_distinct.revision());
    assert_eq!(settings.fingerprint(), equal_but_distinct.fingerprint());
    assert!(!Arc::ptr_eq(&settings, &equal_but_distinct));

    let observation = direct_trade(&settings, 1, 1, crate::now_us());
    assert_eq!(
        pipeline.try_publish_direct(observation, &equal_but_distinct),
        IngressOutcome::Unavailable
    );
    let mut mismatched = observation;
    mismatched.header.family = ObservationFamily::ReferencePrice;
    assert_eq!(
        pipeline.try_publish_direct(mismatched, &settings),
        IngressOutcome::Unavailable
    );
    assert_eq!(
        pipeline.try_publish_direct(observation, &settings),
        IngressOutcome::Accepted
    );
}

#[test]
fn operator_read_does_not_exclude_accepted_companion_admission() {
    let settings = settings_with_trade_bridge(true);
    let pipeline = ObservationPipeline::new();
    pipeline.apply_settings(settings.clone());
    let companion = rich_companion(&settings, 1, 77, crate::now_us(), 2.0, Some(1.0));

    pipeline.with_active_read_lock(|| {
        assert_eq!(
            pipeline.try_publish_accepted_with_companion(
                &canonical_trade_matching(&settings, &companion),
                Some(AggregateTradeCompanionDisposition::Available(companion)),
                &settings,
            ),
            IngressOutcome::Accepted
        );
    });
}

#[test]
fn contended_settings_rotation_keeps_the_previous_complete_plan_for_retry() {
    let settings = settings_with_trade_bridge(true);
    let pipeline = ObservationPipeline::new();
    assert!(pipeline.apply_settings(settings.clone()));
    let next_port = SettingsPort::new();
    let mut next_candidate = SettingsCandidate::minimal("BTCUSDT");
    next_candidate.observation_policy.executed_trade_bridge = true;
    next_candidate.leverage = 2.0;
    let next = next_port.apply(next_candidate).unwrap();

    pipeline.with_active_read_lock(|| {
        assert!(!pipeline.apply_settings(next.clone()));
        assert_eq!(
            pipeline.try_publish_accepted_with_companion(
                &accepted_trade(&settings),
                None,
                &settings,
            ),
            IngressOutcome::Accepted,
            "a deferred rotation must keep the previous complete plan usable"
        );
    });

    apply_settings_with_retry(&pipeline, &next);
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(&accepted_trade(&next), None, &next,),
        IngressOutcome::Accepted
    );
}

#[test]
fn readable_settings_mismatch_records_exact_executed_trade_loss() {
    let settings = settings_with_trade_bridge(true);
    let pipeline = ObservationPipeline::new();
    pipeline.apply_settings(settings.clone());
    let other_port = SettingsPort::new();
    let mut same_candidate = SettingsCandidate::minimal("BTCUSDT");
    same_candidate.observation_policy.executed_trade_bridge = true;
    same_candidate.leverage = 2.0;
    let equal_but_distinct = other_port.apply(same_candidate).unwrap();
    let companion = rich_companion(&equal_but_distinct, 3, 91, 2_005, 2.0, Some(1.0));

    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &canonical_trade_matching(&equal_but_distinct, &companion),
            Some(AggregateTradeCompanionDisposition::Available(companion)),
            &equal_but_distinct,
        ),
        IngressOutcome::Unavailable
    );
    let family = wait_for_family(&pipeline, |family| family.lost == 1);
    assert_eq!(family.generation, 3);
    assert!(family.limitations.contains(&LimitationCode::AdmissionLoss));
}

#[test]
fn mapper_rejects_stale_settings_identity_and_never_changes_the_event() {
    let settings = settings_with_trade_bridge(true);
    let mut event = accepted_trade(&settings);
    let original = event.clone();
    if let MarketEvent::AggressorTrade(value) = &mut event {
        value.source.source_fingerprint = value.source.source_fingerprint.wrapping_add(1);
    }

    assert!(map_accepted_event(&event, &settings).is_none());
    assert_ne!(event, original);
    assert_eq!(accepted_trade(&settings), original);
}

#[test]
fn full_trade_partition_cannot_consume_reference_capacity_or_authority() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    candidate.observation_policy.reference_queue_capacity = 1;
    let settings = port.apply(candidate).expect("valid small partitions");
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());

    let first = map_accepted_event(&accepted_trade_at(&settings, 1), &settings).unwrap();
    let second = map_accepted_event(&accepted_trade_at(&settings, 2), &settings).unwrap();
    let reference = map_accepted_event(&accepted_reference(&settings), &settings).unwrap();
    assert_eq!(ingress.try_publish(first), IngressOutcome::Accepted);
    assert_eq!(ingress.try_publish(second), IngressOutcome::Full);
    assert_eq!(ingress.try_publish(reference), IngressOutcome::Accepted);

    let status = ingress.snapshot();
    let trade = status.family(ObservationFamily::ExecutedTrade).unwrap();
    let reference = status.family(ObservationFamily::ReferencePrice).unwrap();
    assert_eq!((trade.depth, trade.drops, trade.loss_boundaries), (1, 1, 1));
    assert_eq!((reference.depth, reference.drops), (1, 0));
    assert_eq!(
        receiver.try_next().unwrap().observation.header.family,
        ObservationFamily::ExecutedTrade
    );
    assert_eq!(
        receiver.try_next().unwrap().observation.header.family,
        ObservationFamily::ReferencePrice
    );
}

#[test]
fn pending_loss_evidence_survives_generation_advance() {
    let (ingress, _receiver) = ObservationIngress::bounded(settings_with_trade_bridge(true));
    for generation in [1, 2] {
        ingress.record_loss(
            crate::observation_pipeline::ingress::ObservationIngressLoss {
                family: ObservationFamily::ExecutedTrade,
                source_generation: generation,
                provider_sequence: 70 + generation,
                event_time_us: 1_000,
                receive_time_us: 1_005,
            },
        );
    }
    let losses = ingress.take_losses();
    assert_eq!(
        losses.len(),
        2,
        "generation presentation reset must not delete pending audit evidence"
    );
    assert_eq!(losses[0].source_generation, 1);
    assert_eq!(losses[1].source_generation, 2);
}

#[test]
fn source_generation_keeps_lifetime_loss_and_rejects_stale_work() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    let settings = port.apply(candidate).unwrap();
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    let item = |generation, sequence| {
        direct_work_item(
            direct_trade(&settings, generation, sequence, crate::now_us()),
            &settings,
        )
        .unwrap()
    };

    assert_eq!(ingress.try_publish(item(1, 1)), IngressOutcome::Accepted);
    assert_eq!(ingress.try_publish(item(1, 2)), IngressOutcome::Full);
    assert_eq!(
        ingress
            .snapshot()
            .family(ObservationFamily::ExecutedTrade)
            .unwrap()
            .drops,
        1
    );
    assert!(receiver.try_next().is_some());
    assert_eq!(ingress.try_publish(item(2, 3)), IngressOutcome::Accepted);
    assert_eq!(ingress.try_publish(item(1, 4)), IngressOutcome::Unavailable);
    let family = ingress
        .snapshot()
        .family(ObservationFamily::ExecutedTrade)
        .copied()
        .unwrap();
    assert_eq!(
        (family.generation, family.drops, family.loss_boundaries),
        (2, 1, 1)
    );
}

#[test]
fn fair_receiver_gives_each_ready_family_a_turn() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 4;
    candidate.observation_policy.reference_queue_capacity = 4;
    let settings = port.apply(candidate).unwrap();
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    for sequence in 1..=3 {
        assert_eq!(
            ingress.try_publish(
                map_accepted_event(&accepted_trade_at(&settings, sequence), &settings).unwrap()
            ),
            IngressOutcome::Accepted
        );
        assert_eq!(
            ingress.try_publish(
                map_accepted_event(&accepted_reference(&settings), &settings).unwrap()
            ),
            IngressOutcome::Accepted
        );
    }
    let served = (0..6)
        .map(|_| receiver.try_next().unwrap().observation.header.family)
        .collect::<Vec<_>>();
    assert_eq!(
        served,
        vec![
            ObservationFamily::ExecutedTrade,
            ObservationFamily::ReferencePrice,
            ObservationFamily::ExecutedTrade,
            ObservationFamily::ReferencePrice,
            ObservationFamily::ExecutedTrade,
            ObservationFamily::ReferencePrice,
        ]
    );
    let snapshot = ingress.snapshot();
    assert_eq!(
        snapshot
            .family(ObservationFamily::ExecutedTrade)
            .unwrap()
            .fair_service_turns,
        3
    );
    assert_eq!(
        snapshot
            .family(ObservationFamily::ReferencePrice)
            .unwrap()
            .fair_service_turns,
        3
    );
}

#[test]
fn stale_family_recovers_on_a_new_causal_sample() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.stale_after_us = 10_000;
    let settings = port.apply(candidate).unwrap();
    let pipeline = ObservationPipeline::new();
    pipeline.apply_settings(settings.clone());
    assert_eq!(
        pipeline.try_publish_direct(direct_trade(&settings, 1, 1, crate::now_us()), &settings),
        IngressOutcome::Accepted
    );
    wait_for_family(&pipeline, |family| {
        family.availability == v2_market_observation::ObservationAvailability::Stale
    });
    assert_eq!(
        pipeline.try_publish_direct(direct_trade(&settings, 1, 2, crate::now_us()), &settings),
        IngressOutcome::Accepted
    );
    let family = wait_for_family(&pipeline, |family| {
        family.availability == v2_market_observation::ObservationAvailability::Authoritative
            && family.last_sequence == 2
    });
    assert_eq!(family.telemetry.recoveries, 1);
    assert!(family.telemetry.observed_cadence_us.is_some());
    assert!(!family.limitations.contains(&LimitationCode::StaleInput));
}

fn wait_for_family(
    pipeline: &ObservationPipeline,
    condition: impl Fn(&v2_market_observation::FamilySnapshot) -> bool,
) -> v2_market_observation::FamilySnapshot {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if let Some(snapshot) = pipeline.snapshot()
            && let Some(family) = snapshot
                .families
                .iter()
                .find(|family| family.family == ObservationFamily::ExecutedTrade)
            && condition(family)
        {
            return family.clone();
        }
        assert!(Instant::now() < deadline, "family state did not converge");
        std::thread::yield_now();
    }
}

fn wait_for_recorder(pipeline: &ObservationPipeline) -> v2_market_observation::FamilySnapshot {
    wait_for_family(pipeline, |family| family.telemetry.recorder_available)
}

#[test]
fn pipeline_publishes_one_snapshot_truth_and_framed_operator_appendix() {
    use crate::observation_pipeline::publication_probe::{ReadTrace, SnapshotRead};
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.operator_appendix_enabled = true;
    let settings = port.apply(candidate).expect("valid observation policy");
    let mut pipeline = ObservationPipeline::new();
    assert!(pipeline.enable_publication_probe_for_test(settings.clone()));
    pipeline.apply_settings(settings.clone());

    assert_eq!(
        pipeline.try_publish_accepted_with_companion(&accepted_trade(&settings), None, &settings,),
        IngressOutcome::Accepted
    );
    let deadline = Instant::now() + Duration::from_millis(250);
    let mut reads = ReadTrace::default();
    let snapshot = loop {
        let read = pipeline.snapshot_read_for_test();
        reads.record(&read);
        if let SnapshotRead::Snapshot(snapshot) = read
            && snapshot.families.iter().any(|family| {
                family.family == ObservationFamily::ExecutedTrade && family.observed == 1
            })
        {
            break snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "owner must publish promptly: {}",
            pipeline.publication_evidence_for_test(&reads)
        );
        std::thread::yield_now();
    };
    assert_eq!(snapshot.settings_revision, settings.revision());
    let appendix = pipeline.operator_appendix().expect("enabled appendix");
    assert!(appendix.starts_with("obs1:"));
    assert!(!appendix.contains('|'));
}

#[test]
fn rejected_rich_trade_never_falls_back_to_a_compatibility_observation() {
    let settings = settings_with_trade_bridge(true);
    let pipeline = ObservationPipeline::new();
    apply_settings_with_retry(&pipeline, &settings);
    let cases = [
        (
            FuturesMarketFamily::UsdM,
            r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"BTCUSDT","st":2,"a":1,"p":"100","q":"2","nq":"1","m":false}"#,
        ),
        (
            FuturesMarketFamily::UsdM,
            r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"ETHUSDT","st":1,"a":2,"p":"100","q":"2","nq":"1","m":false}"#,
        ),
        (
            FuturesMarketFamily::UsdM,
            r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"BTCUSDT","st":1,"a":3,"p":"100","q":"2","nq":"bad","m":false}"#,
        ),
        (
            FuturesMarketFamily::UsdM,
            r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"BTCUSDT","st":1,"a":4,"p":"100","q":"2","nq":"3","m":false}"#,
        ),
        (
            FuturesMarketFamily::CoinM,
            r#"{"e":"aggTrade","E":1,"s":"BTCUSDT","ps":"BTCUSDT","st":1,"a":5,"p":"100","q":"2","nq":"1","m":false}"#,
        ),
    ];

    for (market_family, payload) in cases {
        let mut config = AdapterConfig::btcusdt_market();
        config.market_family = market_family;
        let parsed = parse_event_with_companion(
            payload,
            2_000,
            &config,
            7,
            v2_runtime_core::InstrumentGrid::decimal_atoms(),
            &SourceProvenanceAuthority::new(settings.revision(), settings.fingerprint()),
        )
        .unwrap()
        .unwrap();
        assert!(matches!(
            parsed.companion,
            AggregateTradeCompanionDisposition::Rejected(_)
        ));
        assert_eq!(
            pipeline.try_publish_accepted_with_companion(
                &parsed.event,
                Some(parsed.companion),
                &settings,
            ),
            IngressOutcome::Unavailable,
            "rejected rich input must not publish a compatibility fact"
        );
    }

    let family = wait_for_family(&pipeline, |family| family.lost == cases.len() as u64);
    assert_eq!(family.observed, 0);
    assert_eq!(family.availability, ObservationAvailability::Partial);
    assert!(family.limitations.contains(&LimitationCode::AdmissionLoss));
}

#[test]
fn admission_loss_revokes_only_the_saturated_family_in_the_shared_snapshot() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.reference_price_bridge = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    candidate.observation_policy.reference_queue_capacity = 1;
    let settings = port.apply(candidate).expect("valid small partitions");
    let pipeline = ObservationPipeline::new();
    apply_settings_with_retry(&pipeline, &settings);

    let mut saw_loss = false;
    let mut outcomes = [0_usize; 4];
    for sequence in 1..=20_000 {
        let outcome = pipeline.try_publish_accepted_with_companion(
            &accepted_trade_at(&settings, sequence),
            None,
            &settings,
        );
        outcomes[match outcome {
            IngressOutcome::Accepted => 0,
            IngressOutcome::Full => 1,
            IngressOutcome::Disconnected => 2,
            IngressOutcome::Unavailable => 3,
        }] += 1;
        if outcome == IngressOutcome::Full {
            saw_loss = true;
            break;
        }
    }
    assert!(
        saw_loss,
        "bounded admission must expose saturation; accepted/full/disconnected/unavailable={outcomes:?}"
    );
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &accepted_reference(&settings),
            None,
            &settings,
        ),
        IngressOutcome::Accepted
    );

    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        if let Some(snapshot) = pipeline.snapshot() {
            let trade = snapshot
                .families
                .iter()
                .find(|family| family.family == ObservationFamily::ExecutedTrade);
            let reference = snapshot
                .families
                .iter()
                .find(|family| family.family == ObservationFamily::ReferencePrice);
            if let (Some(trade), Some(reference)) = (trade, reference)
                && trade.lost > 0
                && reference.observed > 0
            {
                assert_eq!(reference.lost, 0);
                assert!(trade.limitations.contains(&LimitationCode::AdmissionLoss));
                assert!(
                    !reference
                        .limitations
                        .contains(&LimitationCode::AdmissionLoss)
                );
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "loss state must publish promptly"
        );
        std::thread::yield_now();
    }
}

#[test]
fn companion_recording_closes_and_replays_without_owning_the_base_recorder() {
    let root = unique_root("companion");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.dataset_policy.segment_rows = 1;
    let settings = port.apply(candidate).expect("recording settings");
    let (base_recorder, base_capture_run_id, base_status, base_root) =
        base_capture_status(&settings, "companion-base");
    let pipeline =
        ObservationPipeline::with_recording_root_and_status(root.clone(), base_status.link());
    pipeline.apply_settings(settings.clone());
    wait_for_recorder(&pipeline);
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(&accepted_trade(&settings), None, &settings,),
        IngressOutcome::Accepted
    );

    let disabled = port
        .apply(SettingsCandidate::minimal("BTCUSDT"))
        .expect("disable observation pipeline");
    pipeline.apply_settings(disabled);
    let deadline = Instant::now() + Duration::from_secs(1);
    let capture = loop {
        match v2_market_dataset::read_observation_family(
            &root,
            &base_capture_run_id,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        ) {
            Ok(capture) if capture.records.len() == 1 => break capture,
            _ if Instant::now() < deadline => std::thread::yield_now(),
            other => panic!("companion run must close: {other:?}"),
        }
    };
    assert_eq!(
        capture.records[0]
            .observation
            .header
            .sample
            .provider_sequence,
        77
    );
    drop(base_recorder);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn companion_owner_waits_for_the_exact_base_capture_identity() {
    let root = unique_root("companion-link-wait");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.dataset_policy.segment_rows = 1;
    let stale_settings = port.apply(candidate.clone()).unwrap();
    let (stale_recorder, _stale_id, shared_status, stale_root) =
        base_capture_status(&stale_settings, "companion-link-stale-base");
    candidate.leverage = 2.0;
    let settings = port.apply(candidate).unwrap();
    let pipeline =
        ObservationPipeline::with_recording_root_and_status(root.clone(), shared_status.link());
    pipeline.apply_settings(settings.clone());
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(&accepted_trade(&settings), None, &settings),
        IngressOutcome::Accepted
    );
    let deadline = Instant::now() + Duration::from_secs(1);
    let family = loop {
        if let Some(snapshot) = pipeline.snapshot()
            && snapshot.settings_revision == settings.revision()
            && snapshot.settings_fingerprint == settings.fingerprint()
            && let Some(family) = snapshot
                .families
                .iter()
                .find(|family| family.family == ObservationFamily::ExecutedTrade)
            && family.observed == 1
            && family.last_sequence == 77
            && !family.telemetry.recorder_available
            && family.limitations.contains(&LimitationCode::RecorderLoss)
        {
            break family.clone();
        }
        assert!(
            Instant::now() < deadline,
            "matching pre-link owner state did not converge"
        );
        std::thread::yield_now();
    };
    assert_eq!(family.observed, 1);
    assert!(family.limitations.contains(&LimitationCode::RecorderLoss));

    let (base_recorder, base_capture_run_id, active_status, base_root) =
        base_capture_status(&settings, "companion-link-active-base");
    shared_status.replace(&settings, active_status.read().unwrap().clone());
    wait_for_recorder(&pipeline);
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &accepted_trade_at(&settings, 78),
            None,
            &settings,
        ),
        IngressOutcome::Accepted
    );
    let family = wait_for_family(&pipeline, |family| family.observed == 2);
    assert_eq!(family.last_sequence, 78);

    let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    pipeline.apply_settings(disabled);
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match v2_market_dataset::read_observation_family(
            &root,
            &base_capture_run_id,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        ) {
            Ok(capture) if capture.records.len() == 1 => {
                assert_eq!(
                    capture.records[0]
                        .observation
                        .header
                        .sample
                        .provider_sequence,
                    78,
                    "the pre-link sequence77 must not be recorded in the new base capture"
                );
                break;
            }
            _ if Instant::now() < deadline => std::thread::yield_now(),
            other => panic!("linked companion must close: {other:?}"),
        }
    }
    drop(stale_recorder);
    drop(base_recorder);
    fs::remove_dir_all(stale_root).unwrap();
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn companion_base_rotation_keeps_each_market_row_in_its_exact_capture() {
    let root = unique_root("companion-base-rotation");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.dataset_policy.segment_rows = 1;
    let settings = port.apply(candidate).unwrap();
    let (base_a, capture_a, shared_status, base_root_a) =
        base_capture_status(&settings, "companion-rotation-a");
    let pipeline =
        ObservationPipeline::with_recording_root_and_status(root.clone(), shared_status.link());
    pipeline.apply_settings(settings.clone());
    wait_for_recorder(&pipeline);
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &accepted_trade_at(&settings, 77),
            None,
            &settings,
        ),
        IngressOutcome::Accepted
    );
    wait_for_family(&pipeline, |family| family.last_sequence == 77);

    let (base_b, capture_b, status_b, base_root_b) =
        base_capture_status(&settings, "companion-rotation-b");
    shared_status.replace(&settings, status_b.read().unwrap().clone());
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match v2_market_dataset::read_observation_family(
            &root,
            &capture_a,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        ) {
            Ok(capture) if capture.records.len() == 1 => break,
            _ if Instant::now() < deadline => std::thread::yield_now(),
            other => panic!("capture A did not retire before B: {other:?}"),
        }
    }
    let family_b_root = v2_market_dataset::ObservationRecorderSet::family_root(
        &root,
        settings.revision(),
        settings.fingerprint(),
        &capture_b,
        ObservationFamily::ExecutedTrade,
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while !family_b_root.join(".writer.lock").exists() {
        assert!(
            Instant::now() < deadline,
            "capture B writer did not become active"
        );
        std::thread::yield_now();
    }
    wait_for_family(&pipeline, |family| {
        family.telemetry.recorder_available && family.telemetry.recorder_records == 0
    });
    assert_eq!(
        pipeline.try_publish_accepted_with_companion(
            &accepted_trade_at(&settings, 78),
            None,
            &settings,
        ),
        IngressOutcome::Accepted
    );
    wait_for_family(&pipeline, |family| family.last_sequence == 78);
    pipeline.apply_settings(port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap());

    let deadline = Instant::now() + Duration::from_secs(2);
    let capture_b_rows = loop {
        match v2_market_dataset::read_observation_family(
            &root,
            &capture_b,
            settings.revision(),
            settings.fingerprint(),
            ObservationFamily::ExecutedTrade,
        ) {
            Ok(capture) if capture.records.len() == 1 => break capture.records,
            _ if Instant::now() < deadline => std::thread::yield_now(),
            other => panic!("capture B did not close: {other:?}"),
        }
    };
    let capture_a_rows = v2_market_dataset::read_observation_family(
        &root,
        &capture_a,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .unwrap()
    .records;
    assert_eq!(
        capture_a_rows[0]
            .observation
            .header
            .sample
            .provider_sequence,
        77
    );
    assert_eq!(
        capture_b_rows[0]
            .observation
            .header
            .sample
            .provider_sequence,
        78
    );
    drop(base_a);
    drop(base_b);
    fs::remove_dir_all(base_root_a).unwrap();
    fs::remove_dir_all(base_root_b).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn ingress_binding_never_moves_an_ordinary_row_across_a_concurrent_base_rotation() {
    let root = unique_root("ordinary-capture-binding");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).unwrap();
    let (base_a, capture_a, shared_status, base_root_a) =
        base_capture_status(&settings, "ordinary-binding-a");
    let (base_b, capture_b, status_b, base_root_b) =
        base_capture_status(&settings, "ordinary-binding-b");
    let recorder_a = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture_a.clone(), 1, 2)
            .unwrap(),
    );
    let recorder_b = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture_b.clone(), 1, 2)
            .unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(Arc::clone(&recorder_a)));
    let (ingress, mut receiver) = ObservationIngress::bounded_linked(
        settings.clone(),
        Some(shared_status.link()),
        authority.clone(),
    );

    assert_eq!(
        ingress
            .try_publish(map_accepted_event(&accepted_trade_at(&settings, 77), &settings).unwrap()),
        IngressOutcome::Accepted
    );
    shared_status.replace(&settings, status_b.read().unwrap().clone());
    assert_eq!(
        ingress
            .try_publish(map_accepted_event(&accepted_trade_at(&settings, 78), &settings).unwrap()),
        IngressOutcome::Accepted
    );
    let bound_a = receiver.try_next().expect("A-bound row");
    let transition = receiver.try_next().expect("transition row");
    assert_eq!(bound_a.capture_binding.id(), Some(&capture_a));
    assert!(
        transition.capture_binding.id().is_none(),
        "a row observed after base status B must never retain stale capture A"
    );
    drop(bound_a);
    drop(transition);

    authority.publish(Some(Arc::clone(&recorder_b)));
    assert_eq!(
        ingress
            .try_publish(map_accepted_event(&accepted_trade_at(&settings, 79), &settings).unwrap()),
        IngressOutcome::Accepted
    );
    let bound_b = receiver.try_next().expect("B-bound row");
    assert_eq!(bound_b.capture_binding.id(), Some(&capture_b));
    drop(bound_b);

    authority.publish(None);
    drop(ingress);
    drop(receiver);
    Arc::try_unwrap(recorder_a)
        .ok()
        .expect("capture A recorder must have no remaining binding")
        .close()
        .unwrap();
    Arc::try_unwrap(recorder_b)
        .ok()
        .expect("capture B recorder must have no remaining binding")
        .close()
        .unwrap();
    drop(base_a);
    drop(base_b);
    fs::remove_dir_all(base_root_a).unwrap();
    fs::remove_dir_all(base_root_b).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn linked_ingress_is_allocation_free_for_accepted_and_full_attempts() {
    let root = unique_root("linked-ingress-allocations");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    let settings = port.apply(candidate).unwrap();
    let (base, capture, status, base_root) = base_capture_status(&settings, "linked-alloc-base");
    let recorder = Arc::new(
        ObservationRecorderSet::start(root.clone(), settings.clone(), capture, 1, 2).unwrap(),
    );
    let authority = CaptureBindingAuthority::default();
    authority.publish(Some(Arc::clone(&recorder)));
    let (ingress, mut receiver) = ObservationIngress::bounded_linked(
        settings.clone(),
        Some(status.link()),
        authority.clone(),
    );
    // Initialize the platform lock/channel machinery before measuring steady admission.
    let warmup = map_accepted_event(&accepted_trade_at(&settings, 1), &settings).unwrap();
    assert_eq!(ingress.try_publish(warmup), IngressOutcome::Accepted);
    drop(receiver.try_next().expect("warmup linked row"));
    let mut measured = Vec::with_capacity(2);
    for (sequence, expected) in [(2, IngressOutcome::Accepted), (3, IngressOutcome::Full)] {
        let item = map_accepted_event(&accepted_trade_at(&settings, sequence), &settings).unwrap();
        let before = HANDOFF_ALLOCATION_CALLS.load(Ordering::Relaxed);
        MEASURE_HANDOFF_ALLOCATIONS.with(|measure| measure.set(true));
        let outcome = ingress.try_publish(item);
        MEASURE_HANDOFF_ALLOCATIONS.with(|measure| measure.set(false));
        let calls = HANDOFF_ALLOCATION_CALLS.load(Ordering::Relaxed) - before;
        measured.push((outcome, expected, calls));
    }
    drop(receiver.try_next().expect("linked accepted row"));
    drop(ingress.take_losses());
    authority.publish(None);
    drop(ingress);
    drop(receiver);
    Arc::try_unwrap(recorder)
        .ok()
        .expect("no retained capture binding")
        .close()
        .unwrap();
    drop(base);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
    for (outcome, expected, calls) in measured {
        assert_eq!(outcome, expected);
        assert_eq!(calls, 0, "linked {expected:?} admission must not allocate");
    }
}

#[test]
#[ignore = "release-only diagnostic for continuation export design; not an approved export gate"]
fn continuation_clone_profile_measures_the_declared_rpi_capacity() {
    let policy = SettingsCandidate::minimal("BTCUSDT").observation_policy;
    let capacity = policy.high_rate_queue_capacity.checked_mul(32).unwrap();
    let mut reducer = v2_market_observation::RpiExecutedReducer::new(u64::MAX, capacity).unwrap();
    for index in 0..capacity {
        let quantity = if index % 64 == 0 { 1.0e12 } else { 0.001 };
        let _ = reducer.apply(v2_market_observation::RpiExecutedTrade {
            sequence: index as u64 + 1,
            receive_time_us: index as u64 + 1,
            total_quantity: quantity,
            non_rpi_quantity: Some(quantity * 0.75),
        });
    }
    assert_eq!(reducer.snapshot().retained_samples, capacity);
    let mut durations_us = Vec::with_capacity(10);
    let mut bytes = Vec::with_capacity(10);
    for _ in 0..10 {
        let before = HANDOFF_ALLOCATED_BYTES.load(Ordering::Relaxed);
        let started = Instant::now();
        MEASURE_HANDOFF_ALLOCATIONS.with(|measure| measure.set(true));
        let mut restored = std::hint::black_box(reducer.clone());
        MEASURE_HANDOFF_ALLOCATIONS.with(|measure| measure.set(false));
        durations_us.push(started.elapsed().as_micros() as u64);
        bytes.push(HANDOFF_ALLOCATED_BYTES.load(Ordering::Relaxed) - before);
        assert_eq!(restored.snapshot(), reducer.snapshot());
        let next = v2_market_observation::RpiExecutedTrade {
            sequence: capacity as u64 + 1,
            receive_time_us: capacity as u64 + 1,
            total_quantity: 0.002,
            non_rpi_quantity: Some(0.001),
        };
        let mut expected = reducer.clone();
        assert_eq!(restored.apply(next), expected.apply(next));
        assert_eq!(restored.snapshot(), expected.snapshot());
    }
    durations_us.sort_unstable();
    println!(
        "CONTINUATION_CLONE_DIAGNOSTIC=declared_contributions={capacity};wall_p50_us={};wall_max_us={};clone_heap_bytes={};samples=10;export_strategy_approved=false",
        durations_us[4],
        durations_us[9],
        bytes.iter().max().unwrap(),
    );
}

#[test]
fn ingress_loss_lineage_survives_companion_recording_and_replay() {
    let root = unique_root("ingress-loss");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    candidate.observation_policy.high_rate_queue_capacity = 1;
    candidate.observation_policy.loss_lineage_capacity = 16;
    candidate.dataset_policy.segment_rows = 10_000;
    let settings = port.apply(candidate).unwrap();
    let (base_recorder, base_capture_run_id, base_status, base_root) =
        base_capture_status(&settings, "ingress-loss-base");
    let pipeline =
        ObservationPipeline::with_recording_root_and_status(root.clone(), base_status.link());
    pipeline.apply_settings(settings.clone());
    wait_for_recorder(&pipeline);
    let dropped_sequence = (1..=100_000)
        .find(|sequence| {
            pipeline.try_publish_accepted_with_companion(
                &accepted_trade_at(&settings, *sequence),
                None,
                &settings,
            ) == IngressOutcome::Full
        })
        .expect("bounded ingress must expose one loss");

    let disabled = port.apply(SettingsCandidate::minimal("BTCUSDT")).unwrap();
    let completion = pipeline.active_completion();
    let started = Instant::now();
    pipeline.apply_settings(disabled);
    assert!(started.elapsed() < Duration::from_millis(50));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !completion.finished() {
        assert!(
            Instant::now() < deadline,
            "owner finalization acknowledgement timed out"
        );
        std::thread::yield_now();
    }
    let capture = v2_market_dataset::read_observation_family(
        &root,
        &base_capture_run_id,
        settings.revision(),
        settings.fingerprint(),
        ObservationFamily::ExecutedTrade,
    )
    .expect("finalized ingress loss must be replayable");
    assert!(
        capture
            .losses
            .iter()
            .any(|loss| loss.provider_sequence == dropped_sequence)
    );
    let loss = capture
        .losses
        .iter()
        .find(|loss| loss.provider_sequence == dropped_sequence)
        .unwrap();
    assert_eq!(loss.source_generation, 1);
    assert_eq!((loss.event_time_us, loss.receive_time_us), (1_000, 1_005));
    drop(base_recorder);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recorder_start_failure_is_explicit_and_family_local() {
    let root = unique_root("recorder-start-failure");
    fs::write(&root, b"not a directory").unwrap();
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.executed_trade_bridge = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).unwrap();
    let (base_recorder, _base_capture_run_id, base_status, base_root) =
        base_capture_status(&settings, "recorder-start-failure-base");
    let pipeline =
        ObservationPipeline::with_recording_root_and_status(root.clone(), base_status.link());
    pipeline.apply_settings(settings);
    let family = wait_for_family(&pipeline, |family| {
        family.limitations.contains(&LimitationCode::RecorderLoss)
    });
    assert_eq!(
        family.availability,
        v2_market_observation::ObservationAvailability::Partial
    );
    assert!(!family.telemetry.recorder_available);
    let snapshot = pipeline.snapshot().unwrap();
    let disabled = snapshot
        .families
        .iter()
        .find(|family| family.family == ObservationFamily::ReferencePrice)
        .unwrap();
    assert_eq!(
        disabled.availability,
        v2_market_observation::ObservationAvailability::Unavailable
    );
    assert!(!disabled.limitations.contains(&LimitationCode::RecorderLoss));
    drop(base_recorder);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_file(root).unwrap();
}

#[derive(Default)]
struct LoadSummary {
    queue_age_us: Vec<u32>,
    processing_us: Vec<u32>,
    served: [u64; ObservationFamily::ALL.len()],
    rpi_coverage: Option<FamilyCoverage>,
    rpi_metrics: Option<[MetricSnapshot; 2]>,
    processing_timing: processing_timing_spec::ProcessingTiming,
}

#[test]
fn slice_c_ingress_capacity_is_fixed_at_32_items() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.sampled_queue_capacity = 8_192;
    candidate.observation_policy.funding_policy_sampler_enabled = true;
    candidate.observation_policy.provider_basis_sampler_enabled = true;
    let settings = port.apply(candidate).expect("settings");
    let (ingress, _receiver) = ObservationIngress::bounded(settings);
    let snapshot = ingress.snapshot();

    for family in [
        ObservationFamily::FundingPolicy,
        ObservationFamily::ProviderBasis,
    ] {
        assert_eq!(snapshot.family(family).expect("family").capacity, 32);
    }
}

#[test]
#[cfg(unix)]
#[ignore = "release-only numerical Roadmap 5E gate"]
fn roadmap_5e_combined_load_contract_is_bounded() {
    let Some(execution) = load_process_spec::enter(
        "observation_pipeline_spec::roadmap_5e_combined_load_contract_is_bounded",
    )
    .expect("isolated load child must execute and complete successfully") else {
        return;
    };
    const VIRTUAL_MILLISECONDS: u64 = 60_000;
    const BURST_START_MS: u64 = 30_000;
    const BURST_END_MS: u64 = 35_000;
    const REAL_MICROS_PER_VIRTUAL_MILLISECOND: u64 = 100;
    const EXPECTED_EVENTS: usize = 1_396_200;
    let processing_diagnostics =
        std::env::var("V2_LOAD_PROCESSING_DIAGNOSTICS").as_deref() == Ok("1");
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    let policy = &mut candidate.observation_policy;
    policy.executed_trade_bridge = true;
    policy.rpi_depth_source = true;
    policy.reference_price_bridge = true;
    policy.forced_liquidation_bridge = true;
    policy.current_open_interest_bridge = true;
    policy.historical_open_interest_sampler = true;
    policy.global_account_ratio_sampler = true;
    policy.top_trader_account_ratio_sampler = true;
    policy.top_trader_position_ratio_sampler = true;
    policy.funding_policy_sampler_enabled = true;
    policy.provider_basis_sampler_enabled = true;
    policy.companion_recording_enabled = true;
    candidate.dataset_policy.segment_rows = 8_192;
    let settings = port.apply(candidate).unwrap();
    let observation_root = unique_root("combined-load-companion");
    if processing_diagnostics {
        assert!(
            processing_timing_spec::actual_owner::configure(settings.clone(), true),
            "diagnostic context must be installed cold before actors"
        );
    }
    let (base_recorder, base_capture_run_id, base_status, base_root) =
        base_capture_status(&settings, "combined-load-base");
    let pipeline = ObservationPipeline::with_recording_root_and_status(
        observation_root.clone(),
        base_status.link(),
    );
    pipeline.apply_settings(settings.clone());
    let blocked_writer = block_first_observation_segment(
        &observation_root,
        &settings,
        &base_capture_run_id,
        ObservationFamily::ExecutedTrade,
    );
    let (ingress, mut receiver) = ObservationIngress::bounded(settings.clone());
    for family in ObservationFamily::ALL {
        assert_eq!(
            ingress.try_publish(synthetic_load_item(&settings, family, 0, 5)),
            IngressOutcome::Accepted
        );
    }
    let running = Arc::new(AtomicBool::new(true));
    let done = Arc::new(AtomicBool::new(false));
    let summary = Arc::new(Mutex::new(None::<LoadSummary>));
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(0);
    let consumer_running = Arc::clone(&running);
    let consumer_done = Arc::clone(&done);
    let consumer_summary = Arc::clone(&summary);
    let consumer_settings = Arc::clone(&settings);
    let consumer = std::thread::spawn(move || {
        let mut result = LoadSummary {
            queue_age_us: Vec::with_capacity(EXPECTED_EVENTS),
            processing_us: Vec::with_capacity(EXPECTED_EVENTS),
            served: [0; ObservationFamily::ALL.len()],
            rpi_coverage: None,
            rpi_metrics: None,
            processing_timing: processing_timing_spec::ProcessingTiming::default(),
        };
        let mut families = crate::observation_pipeline::initial_families(&consumer_settings);
        let mut rpi_trade = RpiTradeState::new(&consumer_settings);
        for _ in ObservationFamily::ALL {
            loop {
                if receiver.try_next().is_some() {
                    break;
                }
                std::hint::spin_loop();
            }
        }
        ready_tx.send(()).unwrap();
        loop {
            if let Some(item) = receiver.try_next() {
                let index = usize::from(item.observation.header.family.code() - 1);
                result.served[index] += 1;
                let queue_age_us =
                    narrow_latency(monotonic_now_us().saturating_sub(item.admitted_at_us) as u128);
                result.queue_age_us.push(queue_age_us);
                let cpu_started = processing_diagnostics.then(handoff_cpu_started);
                let processing_started = Instant::now();
                assert!(
                    crate::observation_pipeline::apply_family_state(
                        &mut families,
                        &item,
                        &consumer_settings,
                    )
                    .is_some()
                );
                let _ = rpi_trade.apply(&item);
                let wall_us = narrow_latency(processing_started.elapsed().as_micros());
                let cpu_us = cpu_started.map(handoff_cpu_elapsed_us);
                result.processing_us.push(wall_us);
                if let Some(cpu_us) = cpu_us {
                    result
                        .processing_timing
                        .observe(processing_timing_spec::ProcessingSample {
                            family: item.observation.header.family,
                            sequence: item.observation.header.sample.provider_sequence,
                            receive_time_us: item.observation.header.sample.receive_time_us,
                            queue_age_us,
                            wall_us,
                            cpu_us,
                        });
                }
            } else if !consumer_running.load(Ordering::Acquire) {
                break;
            } else {
                std::hint::spin_loop();
            }
        }
        result.rpi_coverage = rpi_trade.coverage();
        let metrics = rpi_trade.metrics();
        assert_eq!(metrics.len(), 2, "RPI load metrics were not published");
        result.rpi_metrics = Some([metrics[0], metrics[1]]);
        *consumer_summary.lock().unwrap() = Some(result);
        consumer_done.store(true, Ordering::Release);
    });
    ready_rx.recv().unwrap();

    let mut direct_ingress_cpu_us = Vec::with_capacity(EXPECTED_EVENTS);
    let mut direct_ingress_wall_us = Vec::with_capacity(EXPECTED_EVENTS);
    let mut mapper_handoff_cpu_us = Vec::<u32>::with_capacity(EXPECTED_EVENTS);
    let mut mapper_handoff_wall_us = Vec::<u32>::with_capacity(EXPECTED_EVENTS);
    let mut accepted = [0_u64; ObservationFamily::ALL.len()];
    let mut sequence = [0_u64; ObservationFamily::ALL.len()];
    let mut full_pipeline_sequence = 0_u64;
    let mut full_pipeline_attempted = 0_u64;
    let mut full_pipeline_unavailable = 0_u64;
    LOAD_ALLOCATION_CALLS.store(0, Ordering::Relaxed);
    LOAD_ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    HANDOFF_ALLOCATION_CALLS.store(0, Ordering::Relaxed);
    HANDOFF_ALLOCATED_BYTES.store(0, Ordering::Relaxed);
    let allocator_baseline_bytes = ALLOCATOR_LIVE_BYTES.load(Ordering::Relaxed);
    LOAD_HIGH_WATER_BYTES.store(allocator_baseline_bytes, Ordering::Relaxed);
    MEASURE_LOAD_ALLOCATIONS.store(true, Ordering::Release);
    let started = Instant::now();
    let mut arrival_diagnostics =
        processing_diagnostics.then(processing_timing_spec::arrival::Arrival::default);
    for millisecond in 0..VIRTUAL_MILLISECONDS {
        if let Some(arrival) = arrival_diagnostics.as_mut() {
            let physical_us = processing_timing_spec::actual_owner::now();
            let nominal_end = started
                + Duration::from_micros(
                    (millisecond + 1).saturating_mul(REAL_MICROS_PER_VIRTUAL_MILLISECOND),
                );
            let late_us = u64::try_from(
                Instant::now()
                    .saturating_duration_since(nominal_end)
                    .as_micros(),
            )
            .unwrap_or(u64::MAX);
            arrival.tick(
                millisecond,
                physical_us,
                late_us,
                full_pipeline_attempted,
                processing_timing_spec::actual_owner::probe,
            );
        }
        let multiplier = 1 + usize::from((BURST_START_MS..BURST_END_MS).contains(&millisecond));
        publish_load_batch(
            &ingress,
            &settings,
            ObservationFamily::ExecutedTrade,
            20 * multiplier,
            millisecond,
            &mut sequence,
            &mut accepted,
            &mut direct_ingress_cpu_us,
            &mut direct_ingress_wall_us,
        );
        let full_count = 20 * multiplier;
        for _ in 0..full_count {
            full_pipeline_sequence += 1;
            full_pipeline_attempted += 1;
            let receive_time_us = millisecond * 1_000 + 5;
            let companion = AggregateTradeCompanion::new(
                FuturesMarketFamily::UsdM,
                AggregateTradeIdentityProvenance::PayloadVerified,
                false,
                "BTCUSDT",
                full_pipeline_sequence,
                receive_time_us.saturating_sub(5),
                receive_time_us,
                100.0,
                1.0,
                Some(0.75),
                false,
                1,
                settings.revision(),
                settings.fingerprint(),
            )
            .unwrap();
            let accepted_event = accepted_trade_at(&settings, full_pipeline_sequence);
            let diagnostic_begin =
                processing_diagnostics.then(processing_timing_spec::actual_owner::now);
            let wall_started = Instant::now();
            let cpu_started = handoff_cpu_started();
            let outcome = numerical_handoff_allocation_scope(|| {
                pipeline.try_publish_accepted_with_companion(
                    &accepted_event,
                    Some(AggregateTradeCompanionDisposition::Available(companion)),
                    &settings,
                )
            });
            mapper_handoff_cpu_us.push(narrow_latency(u128::from(handoff_cpu_elapsed_us(
                cpu_started,
            ))));
            mapper_handoff_wall_us.push(narrow_latency(wall_started.elapsed().as_micros()));
            if let (Some(arrival), Some(before)) = (arrival_diagnostics.as_mut(), diagnostic_begin)
            {
                arrival.outcome(
                    outcome,
                    full_pipeline_sequence,
                    (before, processing_timing_spec::actual_owner::now()),
                    processing_timing_spec::actual_owner::probe,
                );
            }
            if outcome == IngressOutcome::Unavailable {
                full_pipeline_unavailable += 1;
            }
        }
        publish_load_batch(
            &ingress,
            &settings,
            ObservationFamily::RpiDepth,
            multiplier,
            millisecond,
            &mut sequence,
            &mut accepted,
            &mut direct_ingress_cpu_us,
            &mut direct_ingress_wall_us,
        );
        if millisecond % 5 == 0 {
            for family in [
                ObservationFamily::ReferencePrice,
                ObservationFamily::ForcedLiquidation,
            ] {
                publish_load_batch(
                    &ingress,
                    &settings,
                    family,
                    multiplier,
                    millisecond,
                    &mut sequence,
                    &mut accepted,
                    &mut direct_ingress_cpu_us,
                    &mut direct_ingress_wall_us,
                );
            }
        }
        if millisecond % 100 == 0 {
            base_recorder.try_record(DatasetRecord::from_evidence(
                &EvidenceSnapshot::unavailable(),
            ));
            for family in [
                ObservationFamily::CurrentOpenInterest,
                ObservationFamily::HistoricalOpenInterest,
                ObservationFamily::GlobalAccountRatio,
                ObservationFamily::TopTraderAccountRatio,
                ObservationFamily::TopTraderPositionRatio,
                ObservationFamily::DerivedMetric,
                ObservationFamily::FundingPolicy,
                ObservationFamily::ProviderBasis,
            ] {
                publish_load_batch(
                    &ingress,
                    &settings,
                    family,
                    multiplier,
                    millisecond,
                    &mut sequence,
                    &mut accepted,
                    &mut direct_ingress_cpu_us,
                    &mut direct_ingress_wall_us,
                );
            }
        }
        let scheduled = started
            + Duration::from_micros(
                (millisecond + 1).saturating_mul(REAL_MICROS_PER_VIRTUAL_MILLISECOND),
            );
        while Instant::now() < scheduled {
            std::hint::spin_loop();
        }
    }
    assert_eq!(
        mapper_handoff_cpu_us.len() as u64,
        full_pipeline_attempted,
        "the acceptance gate must measure every mapper-inclusive handoff"
    );
    assert_eq!(
        mapper_handoff_wall_us.len() as u64,
        full_pipeline_attempted,
        "the wall-clock gate must measure every mapper-inclusive handoff"
    );
    assert_eq!(full_pipeline_unavailable, 0);
    let full_deadline = Instant::now() + Duration::from_secs(30);
    let full_family = loop {
        if let Some(snapshot) = pipeline.snapshot()
            && let Some(family) = snapshot
                .families
                .iter()
                .find(|family| family.family == ObservationFamily::ExecutedTrade)
            && family.observed.saturating_add(family.lost) >= full_pipeline_attempted
            && family.telemetry.recorder_drops > 0
        {
            break family.clone();
        }
        assert!(
            Instant::now() < full_deadline,
            "full observation owner did not drain while its writer was blocked"
        );
        std::thread::yield_now();
    };
    if processing_diagnostics {
        println!(
            "ROADMAP_5E_ACTUAL_DIAGNOSTIC=label=instrumented_not_normal;arrival={arrival_diagnostics:?};owner={:?};fixed_storage_bytes={};full_settings_and_control_heaps_excluded=true;instrumentation_overhead_not_zero=true",
            processing_timing_spec::actual_owner::snapshot(),
            processing_timing_spec::actual_owner::STORAGE_BYTES
                + std::mem::size_of::<processing_timing_spec::arrival::Arrival>()
        );
    }
    assert_eq!(
        full_family.observed.saturating_add(full_family.lost),
        full_pipeline_attempted
    );
    assert_eq!(
        full_family.lost, 0,
        "full pipeline admission loss; attempted={full_pipeline_attempted}; unavailable={full_pipeline_unavailable}; family={full_family:?}"
    );
    assert!(full_family.telemetry.recorder_queue_high_water > 0);
    assert!(full_family.telemetry.recorder_drops > 0);
    assert!(
        full_family
            .limitations
            .contains(&LimitationCode::RecorderLoss)
    );
    release_blocked_observation_segment(blocked_writer);
    running.store(false, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done.load(Ordering::Acquire) {
        assert!(Instant::now() < deadline, "load consumer did not drain");
        std::thread::yield_now();
    }
    let elapsed = started.elapsed();
    consumer.join().unwrap();
    let steady_allocation_calls = LOAD_ALLOCATION_CALLS.load(Ordering::Relaxed);
    let steady_allocated_bytes = LOAD_ALLOCATED_BYTES.load(Ordering::Relaxed);
    let handoff_allocation_calls = HANDOFF_ALLOCATION_CALLS.load(Ordering::Relaxed);
    let handoff_allocated_bytes = HANDOFF_ALLOCATED_BYTES.load(Ordering::Relaxed);
    let allocator_high_water_bytes = LOAD_HIGH_WATER_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(allocator_baseline_bytes);
    let allocator_live_delta_bytes = ALLOCATOR_LIVE_BYTES
        .load(Ordering::Relaxed)
        .saturating_sub(allocator_baseline_bytes);
    MEASURE_LOAD_ALLOCATIONS.store(false, Ordering::Release);
    let mut summary = summary.lock().unwrap().take().unwrap();
    direct_ingress_cpu_us.sort_unstable();
    direct_ingress_wall_us.sort_unstable();
    mapper_handoff_cpu_us.sort_unstable();
    mapper_handoff_wall_us.sort_unstable();
    summary.queue_age_us.sort_unstable();
    summary.processing_us.sort_unstable();

    let total_accepted = accepted.iter().sum::<u64>() as usize;
    assert_eq!(total_accepted, EXPECTED_EVENTS);
    assert_eq!(summary.served, accepted);
    let rpi_capacity = settings
        .candidate()
        .observation_policy
        .high_rate_queue_capacity
        .checked_mul(32)
        .unwrap();
    assert_eq!(
        summary.rpi_coverage,
        Some(FamilyCoverage {
            retained_samples: rpi_capacity,
            complete_samples: rpi_capacity,
        })
    );
    let rpi_metrics = summary.rpi_metrics.expect("RPI metrics must be retained");
    assert_eq!(
        rpi_metrics[0].identity.metric,
        MetricId::RpiExecutedQuantity
    );
    assert_eq!(
        rpi_metrics[0].availability,
        ObservationAvailability::Partial
    );
    assert_eq!(rpi_metrics[0].value, None);
    assert_eq!(rpi_metrics[1].identity.metric, MetricId::RpiExecutedShare);
    assert_eq!(
        rpi_metrics[1].availability,
        ObservationAvailability::Partial
    );
    assert_eq!(rpi_metrics[1].value, None);
    for metric in rpi_metrics {
        assert!(
            metric
                .limitations
                .contains(LimitationCode::ReducerCapacityLoss),
            "capacity degradation must remain explicit"
        );
    }
    let telemetry = ingress.snapshot();
    for family in ObservationFamily::ALL {
        let status = telemetry.family(family).unwrap();
        let index = usize::from(family.code() - 1);
        assert_eq!(status.drops, 0, "{family:?} admission loss");
        assert_eq!(status.depth, 0, "{family:?} did not drain");
        assert!(status.high_water <= status.capacity);
        assert_eq!(status.fair_service_turns, accepted[index] + 1);
        let required_rate = load_rate_per_second(family) * 1.25;
        let service_rate = summary.served[index] as f64 / elapsed.as_secs_f64();
        assert!(
            service_rate >= required_rate,
            "{family:?} service rate {service_rate:.1}/s below {required_rate:.1}/s"
        );
    }
    let direct_ingress_cpu_p99 = percentile(&direct_ingress_cpu_us, 99);
    let direct_ingress_wall_p99 = percentile(&direct_ingress_wall_us, 99);
    let mapper_handoff_cpu_p95 = percentile(&mapper_handoff_cpu_us, 95);
    let mapper_handoff_cpu_p99 = percentile(&mapper_handoff_cpu_us, 99);
    let mapper_handoff_cpu_max = *mapper_handoff_cpu_us.last().unwrap();
    let mapper_handoff_wall_p95 = percentile(&mapper_handoff_wall_us, 95);
    let mapper_handoff_wall_p99 = percentile(&mapper_handoff_wall_us, 99);
    let mapper_handoff_wall_max = *mapper_handoff_wall_us.last().unwrap();
    let queue_p95 = percentile(&summary.queue_age_us, 95);
    let queue_p99 = percentile(&summary.queue_age_us, 99);
    let queue_max = *summary.queue_age_us.last().unwrap();
    let processing_p95 = percentile(&summary.processing_us, 95);
    let processing_p99 = percentile(&summary.processing_us, 99);
    let processing_max = *summary.processing_us.last().unwrap();
    // Observations, NOT validation success. Preserve evidence even when an
    // unchanged assertion below rejects this run before the final report.
    println!(
        "ROADMAP_5E_LOAD_OBSERVED=phase=before_gates;processing_diagnostics={processing_diagnostics};events={total_accepted};processing_p95_us={processing_p95};processing_p99_us={processing_p99};processing_max_us={processing_max};queue_p99_us={queue_p99};queue_max_us={queue_max};handoff_cpu_p99_us={mapper_handoff_cpu_p99};handoff_cpu_max_us={mapper_handoff_cpu_max};handoff_wall_p99_us={mapper_handoff_wall_p99};handoff_wall_max_us={mapper_handoff_wall_max};handoff_allocation_calls={handoff_allocation_calls};handoff_allocated_bytes={handoff_allocated_bytes};allocator_live_observed_bytes={allocator_live_delta_bytes};allocator_high_water_observed_bytes={allocator_high_water_bytes};processing_samples={:?}",
        summary.processing_timing,
    );
    assert!(
        mapper_handoff_cpu_p99 < 50,
        "mapper-inclusive handoff p99 {mapper_handoff_cpu_p99} us"
    );
    assert!(
        mapper_handoff_cpu_max < 250,
        "mapper-inclusive handoff max {mapper_handoff_cpu_max} us"
    );
    assert!(
        mapper_handoff_wall_p99 < 50,
        "mapper-inclusive wall-clock handoff p99 {mapper_handoff_wall_p99} us"
    );
    assert!(queue_p99 < 50_000, "queue-age p99 {queue_p99} us");
    assert!(queue_max < 250_000, "queue-age max {queue_max} us");
    assert!(processing_p95 < 1_000, "processing p95 {processing_p95} us");
    assert!(processing_p99 < 2_000, "processing p99 {processing_p99} us");
    assert!(processing_max < 5_000, "processing max {processing_max} us");
    assert_eq!(handoff_allocation_calls, 0);
    assert_eq!(handoff_allocated_bytes, 0);
    let declared_capacity_bound = EXPECTED_EVENTS * std::mem::size_of::<u32>() * 6
        + rpi_capacity * std::mem::size_of::<RpiExecutedTrade>()
        + ObservationFamily::ALL
            .iter()
            .map(|family| {
                telemetry.family(*family).unwrap().capacity
                    * std::mem::size_of::<ObservationWorkItem>()
            })
            .sum::<usize>();
    assert!(declared_capacity_bound < 64 * 1024 * 1024);
    // The allocator delta starts after cold setup. Charge the entire fixed
    // root conservatively, plus BOTH explicit native actor stack requests.
    // This is bounded incremental custody accounting, not total process RSS.
    let (fixed_root_charge, role_stack_charge) =
        ObservationPipeline::native_custody_memory_charge_for_test();
    let native_custody_charge = fixed_root_charge + role_stack_charge;
    assert!(
        allocator_live_delta_bytes + native_custody_charge < 64 * 1024 * 1024,
        "live growth plus fixed custody/actor stacks exceeded the unchanged 64-MiB gate"
    );
    assert!(
        allocator_high_water_bytes + native_custody_charge < 96 * 1024 * 1024,
        "high-water growth plus fixed custody/actor stacks exceeded the unchanged 96-MiB gate"
    );
    println!(
        "NATIVE_CUSTODY_MEMORY=fixed_root_and_scanner_stack_bytes={};parent_child_requested_stack_bytes={};combined_live_charge_bytes={};combined_high_water_charge_bytes={};total_process_rss=false",
        fixed_root_charge,
        role_stack_charge,
        allocator_live_delta_bytes + native_custody_charge,
        allocator_high_water_bytes + native_custody_charge
    );
    assert!(
        allocator_live_delta_bytes < 64 * 1024 * 1024,
        "allocator live delta {allocator_live_delta_bytes} bytes; high-water {allocator_high_water_bytes}; calls {steady_allocation_calls}; allocated {steady_allocated_bytes}; declared {declared_capacity_bound}"
    );
    assert!(
        allocator_high_water_bytes < 96 * 1024 * 1024,
        "allocator high-water delta {allocator_high_water_bytes} bytes; live delta {allocator_live_delta_bytes} bytes; work item {} bytes; RPI contribution {} bytes",
        std::mem::size_of::<ObservationWorkItem>(),
        std::mem::size_of::<RpiExecutedTrade>(),
    );
    println!(
        "ROADMAP_5E_LOAD=events={EXPECTED_EVENTS};mapper_handoff_events={full_pipeline_attempted};virtual_s=60;burst_s=5;wall_ms={};mapper_handoff_cpu_p95_us={mapper_handoff_cpu_p95};mapper_handoff_cpu_p99_us={mapper_handoff_cpu_p99};mapper_handoff_cpu_max_us={mapper_handoff_cpu_max};mapper_handoff_wall_p95_us={mapper_handoff_wall_p95};mapper_handoff_wall_p99_us={mapper_handoff_wall_p99};mapper_handoff_wall_max_us={mapper_handoff_wall_max};mapper_handoff_allocations={handoff_allocation_calls};mapper_handoff_allocated_bytes={handoff_allocated_bytes};direct_ingress_cpu_p99_us={direct_ingress_cpu_p99};direct_ingress_wall_p99_us={direct_ingress_wall_p99};queue_p95_us={queue_p95};queue_p99_us={queue_p99};queue_max_us={queue_max};processing_p95_us={processing_p95};processing_p99_us={processing_p99};processing_max_us={processing_max};allocator_calls={steady_allocation_calls};allocator_allocated_bytes={steady_allocated_bytes};allocator_live_delta_bytes={allocator_live_delta_bytes};allocator_high_water_delta_bytes={allocator_high_water_bytes};declared_capacity_bound_bytes={declared_capacity_bound};blocked_recorder_high_water={};blocked_recorder_drops={}",
        elapsed.as_millis(),
        full_family.telemetry.recorder_queue_high_water,
        full_family.telemetry.recorder_drops,
    );
    drop(pipeline);
    wait_for_writer_leases_to_close(&observation_root);
    drop(base_recorder);
    fs::remove_dir_all(base_root).unwrap();
    fs::remove_dir_all(observation_root).unwrap();
    execution
        .complete()
        .expect("load completion must be externally verifiable");
}

/// Reuses the existing isolated exact-child proof; no process-global env changes.
#[cfg(unix)]
pub(crate) fn diagnostic_unit_child(name: &str, body: impl FnOnce()) {
    let Some(execution) = load_process_spec::enter(name).expect("diagnostic exact child must run")
    else {
        return;
    };
    body();
    execution
        .complete()
        .expect("diagnostic child completion must be verifiable");
}

#[cfg(unix)]
pub(crate) struct BlockedObservationSegment {
    pub(crate) path: PathBuf,
}

#[cfg(unix)]
pub(crate) fn block_first_observation_segment(
    root: &Path,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    base_capture_run_id: &BaseCaptureRunId,
    family: ObservationFamily,
) -> BlockedObservationSegment {
    let family_root = v2_market_dataset::ObservationRecorderSet::family_root(
        root,
        settings.revision(),
        settings.fingerprint(),
        base_capture_run_id,
        family,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let run_root = loop {
        let run_root = fs::read_dir(&family_root).ok().and_then(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .find(|path| {
                    path.is_dir()
                        && path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().starts_with("run-"))
                })
        });
        if let Some(run_root) = run_root {
            break run_root;
        }
        assert!(
            Instant::now() < deadline,
            "observation recorder did not create its run root"
        );
        std::thread::yield_now();
    };
    let path = run_root.join("segment-00000000000000000001.partial");
    let path_bytes = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: the CString is NUL terminated and points to a valid path for the
    // duration of the call. The FIFO is confined to this test's unique root.
    let result = unsafe { libc::mkfifo(path_bytes.as_ptr(), 0o600) };
    assert_eq!(
        result,
        0,
        "failed to install blocked observation writer: {}",
        std::io::Error::last_os_error()
    );
    BlockedObservationSegment { path }
}

#[cfg(unix)]
fn release_blocked_observation_segment(blocked: BlockedObservationSegment) {
    let mut reader = fs::File::open(&blocked.path).expect("blocked writer must open the FIFO");
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .expect("blocked writer bytes must drain");
    let _ = fs::remove_file(blocked.path);
}

fn wait_for_writer_leases_to_close(root: &Path) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while contains_writer_lease(root) {
        assert!(
            Instant::now() < deadline,
            "observation writer leases did not close"
        );
        std::thread::yield_now();
    }
}

fn contains_writer_lease(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let path = entry.path();
        path.file_name().is_some_and(|name| name == ".writer.lock")
            || (path.is_dir() && contains_writer_lease(&path))
    })
}

#[allow(clippy::too_many_arguments)]
fn publish_load_batch(
    ingress: &ObservationIngress,
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: ObservationFamily,
    count: usize,
    virtual_millisecond: u64,
    sequence: &mut [u64; ObservationFamily::ALL.len()],
    accepted: &mut [u64; ObservationFamily::ALL.len()],
    direct_ingress_cpu_us: &mut Vec<u32>,
    direct_ingress_wall_us: &mut Vec<u32>,
) {
    let index = usize::from(family.code() - 1);
    for _ in 0..count {
        sequence[index] += 1;
        let item = synthetic_load_item(
            settings,
            family,
            sequence[index],
            virtual_millisecond * 1_000 + 5,
        );
        let wall_started = Instant::now();
        let cpu_started = handoff_cpu_started();
        let outcome = ingress.try_publish(item);
        direct_ingress_cpu_us.push(narrow_latency(u128::from(handoff_cpu_elapsed_us(
            cpu_started,
        ))));
        direct_ingress_wall_us.push(narrow_latency(wall_started.elapsed().as_micros()));
        if outcome == IngressOutcome::Accepted {
            accepted[index] += 1;
        }
    }
}

#[cfg(unix)]
fn handoff_cpu_started() -> u64 {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: `clock_gettime` initializes the valid timespec out-pointer and
    // the return code is checked before the initialized value is read.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, value.as_mut_ptr()) };
    assert_eq!(result, 0, "thread CPU clock must be available");
    // SAFETY: a zero return from `clock_gettime` guarantees initialization.
    let value = unsafe { value.assume_init() };
    (value.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(value.tv_nsec as u64)
}

#[cfg(unix)]
fn handoff_cpu_elapsed_us(started_ns: u64) -> u64 {
    handoff_cpu_started().saturating_sub(started_ns) / 1_000
}

#[cfg(not(unix))]
fn handoff_cpu_started() -> Instant {
    Instant::now()
}

#[cfg(not(unix))]
fn handoff_cpu_elapsed_us(started: Instant) -> u64 {
    started.elapsed().as_micros() as u64
}

fn synthetic_load_item(
    settings: &v2_runtime_core::SharedSettingsSnapshot,
    family: ObservationFamily,
    sequence: u64,
    receive_time_us: u64,
) -> ObservationWorkItem {
    if family == ObservationFamily::ExecutedTrade {
        let companion = AggregateTradeCompanion::new(
            FuturesMarketFamily::UsdM,
            AggregateTradeIdentityProvenance::PayloadVerified,
            false,
            "BTCUSDT",
            sequence.saturating_add(1),
            receive_time_us.saturating_sub(5),
            receive_time_us,
            100.0,
            1.0,
            Some(0.75),
            false,
            1,
            settings.revision(),
            settings.fingerprint(),
        )
        .unwrap();
        return map_aggregate_trade_companion(&companion, settings).unwrap();
    }
    let source = ObservationSourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        load_route(family),
        IdentityProvenance::PayloadVerified,
        1,
        settings.revision(),
        settings.fingerprint(),
    );
    let payload = match family {
        ObservationFamily::FundingPolicy => ObservationPayload::FundingPolicy {
            adjusted_rate_cap: 0.0075,
            adjusted_rate_floor: -0.0075,
            funding_interval_hours: 8,
        },
        ObservationFamily::ProviderBasis => ObservationPayload::ProviderBasis {
            contract_type: v2_market_observation::BasisContractType::Perpetual,
            period: ProviderBasisPeriod::FiveMinutes,
            period_start_us: receive_time_us.saturating_sub(5),
            index_price: 100.0,
            futures_price: 100.1,
            absolute_basis: 0.1,
            basis_rate: 0.001,
            annualized_basis_rate: Some(0.10512),
            provider_period_revision: Some(1),
            record_kind: ProviderBasisRecordKind::ValueRevision,
            is_new_value: true,
            closed_at_confirmation: false,
        },
        _ => ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: Some(99.9),
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: None,
        },
    };
    ObservationWorkItem {
        point: Default::default(),
        observation: Observation::new(
            ObservationHeader::new(
                DataClass::ProviderAggregateSample,
                family,
                ProviderSampleIdentity::new(
                    source,
                    sequence,
                    receive_time_us.saturating_sub(5),
                    receive_time_us,
                )
                .unwrap(),
                [],
            ),
            payload,
        ),
        settings: settings.clone(),
        admitted_at_us: monotonic_now_us(),
        capture_binding: CaptureBinding::unbound(),
    }
}

const fn load_route(family: ObservationFamily) -> SourceRoute {
    match family {
        ObservationFamily::ExecutedTrade => SourceRoute::FuturesPublicTrade,
        ObservationFamily::RpiDepth => SourceRoute::RpiDepth,
        ObservationFamily::ReferencePrice => SourceRoute::MarkPrice,
        ObservationFamily::ForcedLiquidation => SourceRoute::ForcedLiquidation,
        ObservationFamily::CurrentOpenInterest => SourceRoute::CurrentOpenInterest,
        ObservationFamily::HistoricalOpenInterest => SourceRoute::HistoricalOpenInterest,
        ObservationFamily::GlobalAccountRatio => SourceRoute::GlobalAccountRatio,
        ObservationFamily::TopTraderAccountRatio => SourceRoute::TopTraderAccountRatio,
        ObservationFamily::TopTraderPositionRatio => SourceRoute::TopTraderPositionRatio,
        ObservationFamily::DerivedMetric => SourceRoute::ProviderBasis,
        ObservationFamily::FundingPolicy => SourceRoute::FundingPolicy,
        ObservationFamily::ProviderBasis => SourceRoute::ProviderBasis,
    }
}

const fn load_rate_per_second(family: ObservationFamily) -> f64 {
    match family {
        ObservationFamily::ExecutedTrade => 20_000.0,
        ObservationFamily::RpiDepth => 1_000.0,
        ObservationFamily::ReferencePrice | ObservationFamily::ForcedLiquidation => 200.0,
        _ => 10.0,
    }
}

fn percentile(sorted: &[u32], percentile: usize) -> u32 {
    sorted[((sorted.len() - 1) * percentile) / 100]
}

fn narrow_latency(value: u128) -> u32 {
    u32::try_from(value).expect("load-gate latency must fit in microseconds")
}

#[cfg(unix)]
#[path = "observation_pipeline/rpi_depth_load_spec.rs"]
mod rpi_depth_load_spec;

#[path = "observation_pipeline/native_lifecycle_spec.rs"]
mod native_lifecycle_spec;
#[cfg(unix)]
#[path = "observation_pipeline/slice_c_load_spec.rs"]
mod slice_c_load_spec;

#[cfg(unix)]
#[path = "oi_owner_load_spec.rs"]
mod oi_owner_load_spec;

#[cfg(unix)]
#[path = "oi_live_spec.rs"]
mod oi_live_spec;

#[cfg(unix)]
#[path = "liquidation_owner_load_spec.rs"]
mod liquidation_owner_load_spec;

#[cfg(unix)]
#[path = "liquidation_public_load_spec.rs"]
mod liquidation_public_load_spec;

#[cfg(unix)]
#[path = "liquidation_live_spec.rs"]
mod liquidation_live_spec;

#[cfg(unix)]
#[path = "top_position_owner_load_spec.rs"]
mod top_position_owner_load_spec;

#[cfg(unix)]
#[path = "top_position_async_load_spec.rs"]
mod top_position_async_load_spec;

#[path = "observation_pipeline/lifecycle/joint_credentials_spec/allocation.rs"]
pub(crate) mod joint_allocation;

#[path = "distribution_capture_spec/mod.rs"]
mod distribution_capture_spec;

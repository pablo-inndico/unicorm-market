use std::{
    collections::VecDeque,
    fs,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use v2_market_data_binance::{
    FuturesMarketFamily,
    rpi_depth::{
        RpiDepthDelta as AdapterDelta, RpiDepthIdentity, RpiDepthMetadataEndpoint,
        RpiDepthMetadataFilter, RpiDepthPayload, RpiDepthSnapshot as AdapterSnapshot,
    },
};
use v2_market_dataset::{
    AsyncDatasetRecorder, BaseCaptureRunId, RpiDepthGenerationMetadata, RpiDepthRecord,
    read_rpi_depth_capture, replay_rpi_depth_records,
};
use v2_market_observation::{LimitationCode, RpiDepthAvailability};
use v2_runtime_core::{
    ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots, SettingsCandidate, SettingsPort,
};

use super::*;

struct QueueTransport {
    values: Mutex<VecDeque<RpiDepthPayload>>,
}

impl QueueTransport {
    fn new(values: impl IntoIterator<Item = RpiDepthPayload>) -> Self {
        Self {
            values: Mutex::new(values.into_iter().collect()),
        }
    }
}

impl RpiDepthTransport for QueueTransport {
    fn update_provenance(&mut self, _revision: u64, _fingerprint: u64) {}

    fn poll(&self) -> Option<RpiDepthPayload> {
        self.values.lock().expect("queue").pop_front()
    }

    fn stop(&mut self) {}
}

fn settings() -> SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    port.apply(candidate).expect("settings")
}

fn settings_with_depth_capacity(capacity: usize) -> SharedSettingsSnapshot {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.depth_queue_capacity = capacity;
    port.apply(candidate).expect("settings")
}

fn identity(settings: &SharedSettingsSnapshot) -> RpiDepthIdentity {
    RpiDepthIdentity {
        symbol: "BTCUSDT".to_owned(),
        pair: "BTCUSDT".to_owned(),
        market_family: FuturesMarketFamily::UsdM,
        source_revision: settings.revision(),
        source_fingerprint: settings.fingerprint(),
    }
}

fn grid() -> InstrumentGrid {
    InstrumentGrid::from_increments("0.10", "0.001").expect("grid")
}

fn snapshot(settings: &SharedSettingsSnapshot, generation: u64, update: u64) -> RpiDepthPayload {
    snapshot_with_ranks(settings, generation, update, 1)
}

fn snapshot_with_ranks(
    settings: &SharedSettingsSnapshot,
    generation: u64,
    update: u64,
    ranks: usize,
) -> RpiDepthPayload {
    snapshot_with_side_ranks(settings, generation, update, ranks, ranks)
}

fn snapshot_with_side_ranks(
    settings: &SharedSettingsSnapshot,
    generation: u64,
    update: u64,
    bid_ranks: usize,
    ask_ranks: usize,
) -> RpiDepthPayload {
    let grid = grid();
    RpiDepthPayload::Snapshot(AdapterSnapshot {
        identity: identity(settings),
        last_update_id: update,
        event_time_us: 1_000,
        transaction_time_us: 990,
        transport_receive_time_us: 1_010,
        admission_time_us: 1_020,
        source_generation: generation,
        apply_ordinal: 0,
        grid,
        metadata_fetch_time_us: generation * 100,
        metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
        price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
        bids: (0..bid_ranks)
            .map(|index| ExactBookLevel {
                price: PriceTicks(1_000 - index as i64),
                quantity: QuantityLots(1_000),
            })
            .collect(),
        asks: (0..ask_ranks)
            .map(|index| ExactBookLevel {
                price: PriceTicks(1_001 + index as i64),
                quantity: QuantityLots(1_000),
            })
            .collect(),
        provider_hides_crossed_levels: true,
    })
}

fn delta(
    settings: &SharedSettingsSnapshot,
    generation: u64,
    ordinal: u64,
    first: u64,
    final_id: u64,
    previous: u64,
) -> RpiDepthPayload {
    RpiDepthPayload::Delta(AdapterDelta {
        identity: identity(settings),
        event_time_us: 1_100 + ordinal,
        transaction_time_us: 1_090 + ordinal,
        first_update_id: first,
        final_update_id: final_id,
        previous_final_update_id: previous,
        transport_receive_time_us: 1_110 + ordinal,
        admission_time_us: 1_120 + ordinal,
        source_generation: generation,
        apply_ordinal: ordinal,
        grid: grid(),
        metadata_fetch_time_us: generation * 100,
        metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
        price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
        quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
        bids: Vec::new(),
        asks: Vec::new(),
    })
}

#[test]
fn runtime_owner_applies_one_source_sequence_and_requests_local_recovery_on_gap() {
    let settings = settings();
    let transport = QueueTransport::new([
        snapshot(&settings, 1, 100),
        delta(&settings, 1, 1, 99, 101, 98),
        delta(&settings, 1, 2, 103, 104, 102),
    ]);
    let mut owner = RpiDepthRuntimeOwner::new(settings);

    owner.pump(&transport);
    assert!(owner.snapshot().is_none());
    assert!(owner.take_restart_request());
    let loss = owner.latest_loss.expect("gap lineage");
    assert_eq!(loss.expected_previous_u, Some(101));
    assert_eq!(loss.observed_pu, Some(102));
    assert_eq!(owner.generation_high_water, 1);
}

#[test]
fn newer_generation_snapshot_recovers_without_touching_another_book() {
    let settings = settings();
    let mut owner = RpiDepthRuntimeOwner::new(settings.clone());
    owner.pump(&QueueTransport::new([
        snapshot(&settings, 1, 100),
        delta(&settings, 1, 1, 102, 103, 101),
    ]));
    assert!(owner.take_restart_request());

    owner.pump(&QueueTransport::new([snapshot(&settings, 2, 200)]));
    let current = owner.snapshot().expect("recovered snapshot");
    assert_eq!(current.identity.source_generation, 2);
    assert_eq!(current.last_update_id, 200);
    assert!(!owner.take_restart_request());
}

#[test]
fn admission_loss_revokes_queued_generation_until_a_newer_snapshot_arrives() {
    let settings = settings_with_depth_capacity(1);
    let mut owner = RpiDepthRuntimeOwner::new(settings.clone());

    owner.pump(&QueueTransport::new([
        snapshot(&settings, 1, 100),
        delta(&settings, 1, 1, 99, 101, 98),
    ]));

    assert!(owner.snapshot().is_none());
    assert!(owner.take_restart_request());
    let loss = owner.latest_loss.expect("admission loss lineage");
    assert_eq!(loss.source_generation, 1);

    owner.pump(&QueueTransport::new([snapshot(&settings, 1, 101)]));
    assert!(owner.snapshot().is_none());

    owner.pump(&QueueTransport::new([snapshot(&settings, 2, 200)]));
    let recovered = owner.snapshot().expect("newer generation snapshot");
    assert_eq!(recovered.identity.source_generation, 2);
    assert_eq!(recovered.last_update_id, 200);
}

#[test]
fn quality_state_separates_warmup_freshness_continuity_coverage_and_join_readiness() {
    let settings = settings();
    let mut owner = RpiDepthRuntimeOwner::new(settings.clone());
    assert_eq!(
        owner.quality(1_000, None).availability,
        RpiDepthAvailability::Warming
    );

    owner.pump(&QueueTransport::new([snapshot_with_side_ranks(
        &settings, 1, 100, 900, 899,
    )]));
    let insufficient = owner.quality(1_100, Some(1_015));
    assert_eq!(insufficient.availability, RpiDepthAvailability::Warming);
    assert_eq!(insufficient.bid_depth_coverage_bps, 9_000);
    assert_eq!(insufficient.ask_depth_coverage_bps, 8_990);
    assert!(!insufficient.join_ready);
    assert!(
        insufficient
            .limitations
            .contains(LimitationCode::PartialProviderCoverage)
    );

    let mut owner = RpiDepthRuntimeOwner::new(settings.clone());
    owner.pump(&QueueTransport::new([snapshot_with_ranks(
        &settings, 1, 100, 900,
    )]));
    let ready = owner.quality(1_100, Some(1_015));
    assert_eq!(ready.availability, RpiDepthAvailability::Ready);
    assert_eq!(ready.freshness_age_us, Some(90));
    assert_eq!(ready.bid_depth_coverage_bps, 9_000);
    assert_eq!(ready.ask_depth_coverage_bps, 9_000);
    assert_eq!(ready.join_skew_us, Some(5));
    assert!(ready.join_ready);
    assert!(ready.continuous);

    let stale = owner.quality(1_010 + settings.candidate().stale_after_us + 1, Some(1_015));
    assert_eq!(stale.availability, RpiDepthAvailability::Stale);
    assert!(stale.limitations.contains(LimitationCode::StaleInput));

    owner.pump(&QueueTransport::new([delta(
        &settings, 1, 1, 102, 103, 101,
    )]));
    let recovering = owner.quality(2_000, Some(2_000));
    assert_eq!(recovering.availability, RpiDepthAvailability::Recovering);
    assert!(!recovering.continuous);
    assert!(recovering.limitations.contains(LimitationCode::SequenceGap));
}

#[test]
fn observed_cadence_is_incremental_delta_only_and_resets_per_generation() {
    let settings = settings();
    let mut owner = RpiDepthRuntimeOwner::new(settings.clone());
    owner.pump(&QueueTransport::new([
        snapshot(&settings, 1, 100),
        delta(&settings, 1, 1, 99, 101, 98),
        delta(&settings, 1, 2, 102, 102, 101),
    ]));
    assert_eq!(owner.operational.observed_cadence_us(), Some(1));

    owner.pump(&QueueTransport::new([snapshot(&settings, 2, 200)]));
    assert_eq!(owner.operational.observed_cadence_us(), None);
}

#[test]
fn operational_snapshot_uses_authoritative_book_and_lock_free_pressure_facts() {
    let settings = settings();
    let mut owner = RpiDepthRuntimeOwner::new(settings.clone());
    owner.pump(&QueueTransport::new([snapshot(&settings, 1, 100)]));
    let projected = owner.operational.snapshot(
        &owner.settings,
        None,
        owner.snapshot(),
        owner.quality(1_100, None),
        owner.sink.ingress().snapshot(),
        owner.recorder.pressure(),
    );

    assert_eq!(projected.best_bid_ticks, Some(1_000));
    assert_eq!(projected.best_ask_ticks, Some(1_001));
    assert_eq!(projected.ingress_pressure.depth, 0);
    assert_eq!(projected.ingress_pressure.item_capacity, 512);
    assert!(!projected.recorder_enabled);
    assert!(projected.recorder_pressure.is_none());
}

#[test]
fn runtime_owner_persists_only_applied_rpi_state_against_the_exact_base_run() {
    let port = SettingsPort::new();
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    candidate.observation_policy.companion_recording_enabled = true;
    let settings = port.apply(candidate).expect("settings");
    let root = std::env::temp_dir().join(format!(
        "v2-rpi-owner-recorder-{}-{}",
        std::process::id(),
        crate::now_us()
    ));
    let base_recorder = AsyncDatasetRecorder::start(settings.clone(), root.clone()).unwrap();
    let base_status = base_recorder.status();
    let base = BaseCaptureRunId::new(base_status.capture_run_id.clone()).unwrap();
    let context =
        RpiDepthRecorderContext::linked(root.clone(), Some(Arc::new(RwLock::new(base_status))));
    let mut owner = RpiDepthRuntimeOwner::with_recorder(settings.clone(), context);
    let transport = QueueTransport::new([snapshot(&settings, 1, 100)]);
    let deadline = Instant::now() + Duration::from_secs(2);
    while owner.snapshot().is_none() && Instant::now() < deadline {
        owner.pump(&transport);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(owner.snapshot().is_some());
    owner.recorder.shutdown();

    let capture =
        read_rpi_depth_capture(&root, &base, settings.revision(), settings.fingerprint()).unwrap();
    let Some(RpiDepthRecord::Generation(header)) = capture.records.first() else {
        panic!("generation header must lead the capture");
    };
    let RpiDepthGenerationMetadata::Exact {
        grid: header_grid,
        provenance,
    } = header.metadata
    else {
        panic!("current recorder must persist exact grid provenance");
    };
    assert_eq!(header_grid, grid());
    assert_eq!(provenance.source_generation, 1);
    assert_eq!(provenance.metadata_fetch_time_us, 100);
    assert!(capture.records.iter().any(|record| matches!(
        record,
        RpiDepthRecord::Observation(v2_market_observation::RpiDepthObservation::Snapshot(_))
    )));
    assert!(
        capture
            .records
            .iter()
            .any(|record| matches!(record, RpiDepthRecord::Quality(_)))
    );
    let replay = replay_rpi_depth_records(&capture.records, 1_000).unwrap();
    assert_eq!(replay.generation_metadata, Some(header.metadata));
    assert_eq!(replay.book.unwrap().last_update_id, 100);

    drop(base_recorder);
    fs::remove_dir_all(root).unwrap();
}

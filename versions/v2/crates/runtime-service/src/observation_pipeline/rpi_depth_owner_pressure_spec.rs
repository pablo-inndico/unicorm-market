//! Actual capture refusal cannot turn a valid provider book into a source gap.
use super::*;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Mutex, RwLock},
};
use v2_market_data_binance::{
    FuturesMarketFamily,
    rpi_depth::{
        RpiDepthDelta, RpiDepthIdentity, RpiDepthMetadataEndpoint, RpiDepthMetadataFilter,
        RpiDepthPayload, RpiDepthSnapshot,
    },
};
use v2_market_dataset::{
    AsyncDatasetRecorder, BaseCaptureRunId, RpiDepthRecorder, RpiDepthRecorderConfig,
    RpiDepthRecorderLossCause, read_rpi_depth_capture,
};
use v2_market_observation::RpiDepthAvailability;
use v2_runtime_core::{
    ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots, SettingsCandidate, SettingsPort,
};

struct Transport(Mutex<VecDeque<RpiDepthPayload>>);
impl RpiDepthTransport for Transport {
    fn update_provenance(&mut self, _revision: u64, _fingerprint: u64) {}
    fn poll(&self) -> Option<RpiDepthPayload> {
        self.0.lock().unwrap().pop_front()
    }
    fn stop(&mut self) {}
}
struct Fixture {
    owner: RpiDepthRuntimeOwner,
    base: Option<AsyncDatasetRecorder>,
    root: PathBuf,
    settings: SharedSettingsSnapshot,
    capture: BaseCaptureRunId,
    metadata_time: u64,
}
impl Fixture {
    fn new() -> Self {
        Self::with_items(8)
    }
    fn with_items(items: usize) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "v2-rpi-pressure-isolation-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        assert!(!root.exists());
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.rpi_depth_source = true;
        c.observation_policy.companion_recording_enabled = true;
        let settings = SettingsPort::new().apply(c).unwrap();
        let base = AsyncDatasetRecorder::start(settings.clone(), root.join("base")).unwrap();
        let status = base.status();
        let capture = BaseCaptureRunId::new(status.capture_run_id.clone()).unwrap();
        let recorder = RpiDepthRecorder::start(
            root.join("companion"),
            settings.clone(),
            capture.clone(),
            RpiDepthRecorderConfig {
                item_capacity: items,
                byte_capacity: 4096,
                // The active segment is reserved from byte_capacity, so it must be smaller.
                segment_max_bytes: 2048,
                retention_segments: 2,
                loss_lineage_capacity: 32,
            },
        )
        .unwrap();
        let mut owner = RpiDepthRuntimeOwner::with_recorder(
            settings.clone(),
            RpiDepthRecorderContext::linked(
                root.join("companion"),
                Some(Arc::new(RwLock::new(status))),
            ),
        );
        owner.recorder.active = Some(super::super::rpi_depth_recorder_lifecycle::ActiveRecorder {
            settings: settings.clone(),
            base: capture.clone(),
            recorder,
        });
        Self {
            owner,
            base: Some(base),
            root,
            settings,
            capture,
            metadata_time: crate::now_us() - 100,
        }
    }
    fn identity(&self) -> RpiDepthIdentity {
        RpiDepthIdentity {
            symbol: "BTCUSDT".into(),
            pair: "BTCUSDT".into(),
            market_family: FuturesMarketFamily::UsdM,
            source_revision: self.settings.revision(),
            source_fingerprint: self.settings.fingerprint(),
        }
    }
    fn pump(&mut self, payload: RpiDepthPayload) {
        self.owner
            .pump(&Transport(Mutex::new(VecDeque::from([payload]))));
    }
    fn snapshot(&self) -> RpiDepthPayload {
        let now = crate::now_us();
        RpiDepthPayload::Snapshot(RpiDepthSnapshot {
            identity: self.identity(),
            last_update_id: 100,
            event_time_us: now - 10,
            transaction_time_us: now - 11,
            transport_receive_time_us: now - 1,
            admission_time_us: now,
            source_generation: 1,
            apply_ordinal: 0,
            grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
            metadata_fetch_time_us: self.metadata_time,
            metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
            price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
            quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
            bids: (0..1000)
                .map(|i| ExactBookLevel {
                    price: PriceTicks(10000 - i),
                    quantity: QuantityLots(1000),
                })
                .collect(),
            asks: (0..1000)
                .map(|i| ExactBookLevel {
                    price: PriceTicks(10001 + i),
                    quantity: QuantityLots(1000),
                })
                .collect(),
            provider_hides_crossed_levels: true,
        })
    }
    fn delta(&self, ordinal: u64, first: u64, last: u64, previous: u64) -> RpiDepthPayload {
        let now = crate::now_us();
        RpiDepthPayload::Delta(RpiDepthDelta {
            identity: self.identity(),
            event_time_us: now - 10,
            transaction_time_us: now - 11,
            first_update_id: first,
            final_update_id: last,
            previous_final_update_id: previous,
            transport_receive_time_us: now - 1,
            admission_time_us: now,
            source_generation: 1,
            apply_ordinal: ordinal,
            grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
            metadata_fetch_time_us: self.metadata_time,
            metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
            price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
            quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
            bids: vec![ExactBookLevel {
                price: PriceTicks(10000),
                quantity: QuantityLots(2000),
            }],
            asks: vec![],
        })
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.owner.recorder.shutdown();
        drop(self.base.take());
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
#[test]
fn active_capture_byte_refusal_preserves_live_book_and_real_gaps_still_recover() {
    let mut f = Fixture::new();
    f.pump(f.snapshot());
    let pressure = f.owner.recorder.pressure().unwrap();
    assert!(
        pressure.drops > 0,
        "real native recorder must refuse maximum payload under4096-byte cap"
    );
    assert!(
        !f.owner.take_restart_request(),
        "optional RPI capture refusal requested a source restart"
    );
    let book = f
        .owner
        .snapshot()
        .expect("valid live L1000 snapshot survives capture refusal");
    assert_eq!(
        (book.retained_bid_levels, book.retained_ask_levels),
        (1000, 1000)
    );
    f.pump(f.delta(1, 100, 101, 100));
    let book = f.owner.snapshot().unwrap();
    assert_eq!((book.apply_ordinal, book.last_update_id), (1, 101));
    assert_eq!(book.identity.source_generation, 1);
    assert_eq!(
        f.owner.quality(crate::now_us(), None).availability,
        RpiDepthAvailability::Ready
    );
    f.pump(f.delta(2, 110, 110, 109));
    assert!(
        f.owner.take_restart_request(),
        "genuine upstream sequence gap must still recover"
    );
    assert!(f.owner.snapshot().is_none());
    f.owner.recorder.shutdown();
    let capture = read_rpi_depth_capture(
        &f.root.join("companion"),
        &f.capture,
        f.settings.revision(),
        f.settings.fingerprint(),
    )
    .unwrap();
    assert!(
        capture
            .losses
            .iter()
            .any(|v| v.cause == RpiDepthRecorderLossCause::ByteLimit
                && v.source_generation == 1
                && v.apply_ordinal == 0)
    );
    assert_eq!(capture.lineage_overflow, 0);
    println!(
        "RPI_CAPTURE_PRESSURE valid_source_continues=true actual_byte_loss_persisted=true actual_upstream_gap_recovers=true"
    );
}

#[test]
fn quality_capture_item_refusal_preserves_accepted_live_delta() {
    let mut f = Fixture::with_items(2);
    f.pump(f.snapshot());
    assert!(!f.owner.take_restart_request());
    f.pump(f.delta(1, 100, 101, 100));
    assert!(
        f.owner.recorder.pressure().unwrap().drops >= 2,
        "actual data-byte and quality-item refusals required"
    );
    assert!(
        !f.owner.take_restart_request(),
        "optional RPI quality capture refusal requested a source restart"
    );
    let book = f
        .owner
        .snapshot()
        .expect("accepted live delta survives quality capture refusal");
    assert_eq!(
        (
            book.identity.source_generation,
            book.apply_ordinal,
            book.last_update_id
        ),
        (1, 1, 101)
    );
    assert_eq!(
        f.owner.quality(crate::now_us(), None).availability,
        RpiDepthAvailability::Ready
    );
    f.pump(f.delta(2, 110, 110, 109));
    assert!(
        f.owner.take_restart_request(),
        "real upstream gap still requires recovery"
    );
    f.owner.recorder.shutdown();
    let capture = read_rpi_depth_capture(
        &f.root.join("companion"),
        &f.capture,
        f.settings.revision(),
        f.settings.fingerprint(),
    )
    .unwrap();
    assert!(capture.records.iter().any(|v|matches!(v,v2_market_dataset::RpiDepthRecord::Observation(v2_market_observation::RpiDepthObservation::Delta(d)) if d.apply_ordinal==1)));
    assert!(
        capture
            .losses
            .iter()
            .any(|v| v.cause == RpiDepthRecorderLossCause::ItemLimit
                && v.source_generation == 1
                && v.apply_ordinal == 1)
    );
    assert_eq!(capture.lineage_overflow, 0);
    println!(
        "RPI_QUALITY_PRESSURE accepted_delta_persisted=true quality_loss_persisted=true valid_source_continues=true real_gap_recovers=true"
    );
}

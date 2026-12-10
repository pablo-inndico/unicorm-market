//! Bounded maximum-L1000 transport fixture; ordinary source fixtures stay unchanged.
use super::inputs;
use crate::observation_pipeline::rpi_depth_supervisor::{
    RpiDepthTransport, RpiDepthTransportFactory, RpiDepthTransportStatus,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use v2_market_data_binance::rpi_depth::{
    RpiDepthConfig, RpiDepthDelta, RpiDepthMetadataEndpoint, RpiDepthMetadataFilter,
    RpiDepthPayload, RpiDepthSnapshot,
};
use v2_runtime_core::{ExactBookLevel, SharedSettingsSnapshot};
const ITEMS: usize = 512;
const BYTES: usize = 8 * 1024 * 1024;
#[derive(Default)]
struct State {
    starts: u64,
    stops: u64,
    emissions: u64,
    metadata_fetch_time_us: u64,
    config: Option<RpiDepthConfig>,
    outputs: VecDeque<RpiDepthPayload>,
    bytes: usize,
    high_water: usize,
    refused: u64,
}
#[derive(Clone)]
pub(super) struct Factory {
    expected: SharedSettingsSnapshot,
    state: Arc<Mutex<State>>,
    bids: Arc<[ExactBookLevel]>,
    asks: Arc<[ExactBookLevel]>,
}
struct Transport {
    factory: Factory,
    stopped: bool,
}
impl Factory {
    pub(super) fn new(expected: SharedSettingsSnapshot) -> Self {
        let (bids, asks) = inputs::levels(10);
        Self {
            expected,
            state: Arc::new(Mutex::new(State {
                outputs: VecDeque::with_capacity(ITEMS),
                ..State::default()
            })),
            bids: bids.into(),
            asks: asks.into(),
        }
    }
    pub(super) fn started(&self) -> bool {
        self.state.lock().unwrap().starts == 1
    }
    pub(super) fn closed(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.starts == state.stops && state.outputs.is_empty()
    }
    pub(super) fn counters(&self) -> (u64, usize, u64) {
        let state = self.state.lock().unwrap();
        (state.emissions, state.high_water, state.refused)
    }
    fn charge(&self) -> usize {
        std::mem::size_of::<RpiDepthPayload>()
            + (self.bids.len() + self.asks.len()) * std::mem::size_of::<ExactBookLevel>()
    }
    pub(super) fn emit(&self, now: u64) -> bool {
        let mut state = self.state.lock().unwrap();
        assert_eq!(state.starts, 1);
        let charge = self.charge();
        if state.outputs.len() == ITEMS || state.bytes + charge > BYTES {
            state.refused += 1;
            return false;
        }
        let identity = state.config.as_ref().unwrap().identity.clone();
        let sequence = state.emissions;
        let grid = inputs::grid();
        if sequence == 0 {
            state.metadata_fetch_time_us = now - 10;
        }
        let metadata_fetch_time_us = state.metadata_fetch_time_us;
        let payload = if sequence == 0 {
            let (bids, asks) = (self.bids.to_vec(), self.asks.to_vec());
            RpiDepthPayload::Snapshot(RpiDepthSnapshot {
                identity,
                last_update_id: 100,
                event_time_us: now - 2,
                transaction_time_us: now - 3,
                transport_receive_time_us: now - 1,
                admission_time_us: now,
                source_generation: 1,
                apply_ordinal: 0,
                grid,
                metadata_fetch_time_us,
                metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
                price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
                quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
                bids,
                asks,
                provider_hides_crossed_levels: true,
            })
        } else {
            RpiDepthPayload::Delta(RpiDepthDelta {
                identity,
                event_time_us: now - 2,
                transaction_time_us: now - 3,
                first_update_id: if sequence == 1 { 100 } else { 100 + sequence },
                final_update_id: 100 + sequence,
                previous_final_update_id: 99 + sequence,
                transport_receive_time_us: now - 1,
                admission_time_us: now,
                source_generation: 1,
                apply_ordinal: sequence,
                grid,
                metadata_fetch_time_us,
                metadata_endpoint: RpiDepthMetadataEndpoint::UsdMExchangeInfo,
                price_filter: RpiDepthMetadataFilter::PriceFilterTickSize,
                quantity_filter: RpiDepthMetadataFilter::LotSizeStepSize,
                bids: self.bids.to_vec(),
                asks: self.asks.to_vec(),
            })
        };
        state.emissions += 1;
        state.outputs.push_back(payload);
        state.bytes += charge;
        state.high_water = state.high_water.max(state.bytes);
        true
    }
}
impl RpiDepthTransportFactory for Factory {
    fn start(&self, config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String> {
        assert_eq!(
            (
                config.identity.source_revision,
                config.identity.source_fingerprint
            ),
            (self.expected.revision(), self.expected.fingerprint())
        );
        let mut state = self.state.lock().unwrap();
        state.starts += 1;
        state.config = Some(config);
        Ok(Box::new(Transport {
            factory: self.clone(),
            stopped: false,
        }))
    }
}
impl RpiDepthTransport for Transport {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        assert_eq!(
            (revision, fingerprint),
            (
                self.factory.expected.revision(),
                self.factory.expected.fingerprint()
            )
        );
    }
    fn poll(&self) -> Option<RpiDepthPayload> {
        let mut state = self.factory.state.lock().unwrap();
        let output = state.outputs.pop_front()?;
        state.bytes -= self.factory.charge();
        Some(output)
    }
    fn try_status(&self) -> Option<RpiDepthTransportStatus> {
        Some(RpiDepthTransportStatus {
            generation: 1,
            recoveries: 0,
            failure_reason: None,
        })
    }
    fn stop(&mut self) {
        if !self.stopped {
            self.stopped = true;
            let mut state = self.factory.state.lock().unwrap();
            state.stops += 1;
            assert!(state.outputs.is_empty(), "unconsumed RPI output at stop");
        }
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn maximum_payload_source_refuses_before_its_weighted_storage_overflows() {
    use crate::observation_pipeline::rpi_depth_source::project_rpi_depth_config;
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    let mut candidate = SettingsCandidate::minimal("BTCUSDT");
    candidate.observation_policy.rpi_depth_source = true;
    let settings = SettingsPort::new().apply(candidate).unwrap();
    let factory = Factory::new(settings.clone());
    let mut transport = factory
        .start(project_rpi_depth_config(&settings).unwrap())
        .unwrap();
    let now = crate::now_us();
    while factory.emit(now) {}
    let (count, peak, refused) = factory.counters();
    assert!(
        count > 0 && count < ITEMS as u64,
        "weighted bytes must bind before items"
    );
    assert!(peak <= BYTES);
    assert_eq!(refused, 1);
    let mut drained = 0;
    while let Some(payload) = transport.poll() {
        let (bids, asks) = match payload {
            RpiDepthPayload::Snapshot(v) => (v.bids, v.asks),
            RpiDepthPayload::Delta(v) => (v.bids, v.asks),
        };
        assert_eq!((bids.len(), asks.len()), (1000, 1000));
        drained += 1;
    }
    assert_eq!(drained, count);
    assert_eq!(factory.state.lock().unwrap().bytes, 0);
    transport.stop();
    assert!(factory.closed());
}

#[test]
fn optional_recording_never_turns_disabled_persistence_into_rpi_recovery() {
    use crate::observation_pipeline::{
        rpi_depth_mapper::map_rpi_depth,
        rpi_depth_recorder::{RpiDepthRecorderContext, RpiDepthRecorderLink},
        rpi_depth_source::project_rpi_depth_config,
    };
    use v2_market_dataset::RpiDepthQualityRecord;
    use v2_market_observation::RpiDepthBook;
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    for enabled in [true, false] {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.rpi_depth_source = true;
        candidate.observation_policy.companion_recording_enabled = enabled;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let source = Factory::new(settings.clone());
        let mut transport = source
            .start(project_rpi_depth_config(&settings).unwrap())
            .unwrap();
        let now = crate::now_us();
        assert!(source.emit(now));
        let item = map_rpi_depth(transport.poll().unwrap(), settings.clone()).unwrap();
        transport.stop();
        let root = std::env::temp_dir().join(format!("rpi-optional-{enabled}"));
        assert!(!root.exists());
        let mut link =
            RpiDepthRecorderLink::new(RpiDepthRecorderContext::linked(root.clone(), None));
        link.tick(&settings);
        let mut book = RpiDepthBook::new(1000).unwrap();
        book.apply_ref(&item.observation);
        let identity = item.observation.identity();
        assert_eq!(
            link.record_observation(item.observation, &settings),
            !enabled,
            "recordingOFF must not request recovery; recordingON must not fake missing recorder admission"
        );
        let quality = crate::observation_pipeline::rpi_depth_status::assess(
            &settings,
            book.snapshot(),
            false,
            None,
            1,
            0,
            false,
            now,
            None,
        );
        assert_eq!(
            link.record_quality(
                RpiDepthQualityRecord {
                    identity,
                    measured_at_us: now,
                    apply_ordinal: 0,
                    quality,
                },
                &settings
            ),
            !enabled
        );
        assert!(link.pressure().is_none());
        link.shutdown();
        assert!(!root.exists());
    }
}

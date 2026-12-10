//! Independent RPI transport fixture, replaced only before pipeline activation.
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
use v2_runtime_core::SharedSettingsSnapshot;
#[derive(Default)]
struct State {
    starts: u64,
    stops: u64,
    emissions: u64,
    metadata_fetch_time_us: u64,
    config: Option<RpiDepthConfig>,
    outputs: VecDeque<RpiDepthPayload>,
}
#[derive(Clone)]
pub(super) struct Factory {
    expected: SharedSettingsSnapshot,
    state: Arc<Mutex<State>>,
}
struct Transport {
    factory: Factory,
    stopped: bool,
}
impl Factory {
    pub(super) fn new(expected: SharedSettingsSnapshot) -> Self {
        Self {
            expected,
            state: Arc::new(Mutex::new(State::default())),
        }
    }
    pub(super) fn started(&self) -> bool {
        self.state.lock().unwrap().starts == 1
    }
    pub(super) fn closed(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.starts == state.stops && state.outputs.is_empty()
    }
    pub(super) fn emit(&self, now: u64) {
        let mut state = self.state.lock().unwrap();
        assert_eq!(state.starts, 1);
        assert!(state.outputs.len() < 2);
        let identity = state.config.as_ref().unwrap().identity.clone();
        let sequence = state.emissions;
        let grid = inputs::grid();
        if sequence == 0 {
            state.metadata_fetch_time_us = now - 10;
        }
        let metadata_fetch_time_us = state.metadata_fetch_time_us;
        let payload = if sequence == 0 {
            let (bids, asks) = inputs::levels(10);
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
                bids: vec![inputs::level(200_010, "3.000")],
                asks: vec![],
            })
        };
        state.emissions += 1;
        state.outputs.push_back(payload);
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
        self.factory.state.lock().unwrap().outputs.pop_front()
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

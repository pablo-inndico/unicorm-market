use std::time::Duration;

use v2_market_data_binance::{
    FuturesMarketFamily,
    rpi_depth::{
        RpiDepthAdapter, RpiDepthConfig, RpiDepthIdentity, RpiDepthPayload, RpiTransportPolicy,
    },
};
use v2_runtime_core::SharedSettingsSnapshot;

use super::{
    rpi_depth_ingress::{RpiDepthIngress, RpiDepthIngressOutcome, RpiDepthReceiver},
    rpi_depth_mapper::{RpiDepthMapError, map_rpi_depth},
    rpi_depth_supervisor::{RpiDepthTransport, RpiDepthTransportFactory, RpiDepthTransportStatus},
};

const USD_M_WEBSOCKET_ENDPOINT: &str = "wss://fstream.binance.com/public/ws";
const USD_M_EXCHANGE_INFO_ENDPOINT: &str = "https://fapi.binance.com/fapi/v1/exchangeInfo";
const USD_M_RPI_SNAPSHOT_ENDPOINT: &str = "https://fapi.binance.com/fapi/v1/rpiDepth";

pub(super) struct BinanceRpiDepthFactory;

struct BinanceRpiDepthTransport {
    adapter: RpiDepthAdapter,
}

impl RpiDepthTransportFactory for BinanceRpiDepthFactory {
    fn start(&self, config: RpiDepthConfig) -> Result<Box<dyn RpiDepthTransport>, String> {
        RpiDepthAdapter::start(config)
            .map(|adapter| Box::new(BinanceRpiDepthTransport { adapter }) as Box<_>)
            .map_err(|error| error.to_string())
    }
}

impl RpiDepthTransport for BinanceRpiDepthTransport {
    fn update_provenance(&mut self, revision: u64, fingerprint: u64) {
        self.adapter.update_provenance(revision, fingerprint);
    }

    fn poll(&self) -> Option<RpiDepthPayload> {
        self.adapter.poll()
    }

    fn try_status(&self) -> Option<RpiDepthTransportStatus> {
        self.adapter
            .try_status()
            .map(|status| RpiDepthTransportStatus {
                generation: status.generation,
                recoveries: status.recoveries,
                failure_reason: status.last_error,
            })
    }

    fn stop(&mut self) {
        self.adapter.stop();
    }
}

#[derive(Clone)]
pub(crate) struct RpiDepthSourceSink {
    settings: SharedSettingsSnapshot,
    ingress: RpiDepthIngress,
}

impl RpiDepthSourceSink {
    pub(crate) fn bounded(settings: SharedSettingsSnapshot) -> (Self, RpiDepthReceiver) {
        let (ingress, receiver) = RpiDepthIngress::bounded(settings.clone());
        (Self { settings, ingress }, receiver)
    }

    pub(crate) fn try_publish(
        &self,
        payload: RpiDepthPayload,
    ) -> Result<RpiDepthIngressOutcome, RpiDepthMapError> {
        map_rpi_depth(payload, self.settings.clone()).map(|item| self.ingress.try_publish(item))
    }

    pub(crate) fn ingress(&self) -> &RpiDepthIngress {
        &self.ingress
    }

    pub(crate) fn update_settings(&mut self, settings: SharedSettingsSnapshot) {
        self.settings = settings;
    }
}

pub(crate) fn project_rpi_depth_config(
    settings: &SharedSettingsSnapshot,
) -> Option<RpiDepthConfig> {
    let candidate = settings.candidate();
    if !candidate.observation_policy.rpi_depth_source {
        return None;
    }
    let pair = settings.pair().as_str().to_owned();
    Some(RpiDepthConfig {
        identity: RpiDepthIdentity {
            symbol: pair.clone(),
            pair,
            market_family: FuturesMarketFamily::UsdM,
            source_revision: settings.revision(),
            source_fingerprint: settings.fingerprint(),
        },
        websocket_endpoint: USD_M_WEBSOCKET_ENDPOINT.to_owned(),
        exchange_info_endpoint: USD_M_EXCHANGE_INFO_ENDPOINT.to_owned(),
        snapshot_endpoint: USD_M_RPI_SNAPSHOT_ENDPOINT.to_owned(),
        channel_capacity: candidate.observation_policy.depth_queue_capacity,
        reconnect_limit: candidate.reconnect_limit,
        reconnect_backoff: Duration::from_micros(candidate.recovery_backoff_us),
        generation_floor: 0,
        transport: RpiTransportPolicy::default(),
    })
}

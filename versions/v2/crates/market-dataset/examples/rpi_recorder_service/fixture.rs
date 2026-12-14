//! Original301 payload/resource shape, without transports or other writers.
use std::{fs, path::PathBuf};
use v2_market_dataset::{
    RpiDepthGenerationMetadata, RpiDepthGenerationReason, RpiDepthGenerationRecord,
    RpiDepthQualityRecord, RpiDepthRecord, RpiDepthRecorderConfig,
};
use v2_market_observation::{
    IdentityProvenance, LimitationSet, MarketFamily, PairIdentity, RpiDepthAvailability,
    RpiDepthDelta, RpiDepthGridEndpoint, RpiDepthGridFilter, RpiDepthGridProvenance,
    RpiDepthObservation, RpiDepthQualitySnapshot, RpiDepthSnapshot, SourceIdentity, SourceRoute,
    VenueId,
};
use v2_runtime_core::{
    DatasetPolicy, ExactBookLevel, InstrumentGrid, PriceTicks, QuantityLots, SettingsCandidate,
    SettingsPort, SharedSettingsSnapshot,
};

pub(super) struct OwnedRoot(pub PathBuf);
impl OwnedRoot {
    pub(super) fn create() -> Self {
        let path =
            PathBuf::from(std::env::var_os("V2_RPI_SERVICE_ROOT").expect("owned root required"));
        assert!(path.is_absolute() && !path.exists());
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for OwnedRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn settings() -> SharedSettingsSnapshot {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.stale_after_us = 30_000_000;
    c.dataset_policy = DatasetPolicy {
        enabled: true,
        queue_capacity: 32,
        segment_rows: 1024,
        retention_segments: 2,
    };
    let p = &mut c.observation_policy;
    p.executed_trade_bridge = true;
    p.reference_price_bridge = true;
    p.current_open_interest_bridge = true;
    p.forced_liquidation_bridge = true;
    p.global_account_ratio_sampler = true;
    p.top_trader_account_ratio_sampler = true;
    p.top_trader_position_ratio_sampler = true;
    p.funding_policy_sampler_enabled = true;
    p.provider_basis_sampler_enabled = true;
    p.rpi_depth_source = true;
    p.historical_open_interest_sampler = true;
    p.companion_recording_enabled = true;
    p.sampled_queue_capacity = 32;
    p.high_rate_queue_capacity = 8192;
    p.depth_queue_capacity = 512;
    p.reference_queue_capacity = 128;
    p.liquidation_queue_capacity = 128;
    SettingsPort::new().apply(c).unwrap()
}

pub(super) fn config(s: &SharedSettingsSnapshot) -> RpiDepthRecorderConfig {
    RpiDepthRecorderConfig {
        item_capacity: s.candidate().observation_policy.depth_queue_capacity,
        byte_capacity: 8 * 1024 * 1024,
        segment_max_bytes: 1024 * 1024,
        retention_segments: s.candidate().dataset_policy.retention_segments,
        loss_lineage_capacity: s.candidate().observation_policy.loss_lineage_capacity,
    }
}

pub(super) struct Inputs {
    identity: SourceIdentity,
    grid: InstrumentGrid,
    provenance: RpiDepthGridProvenance,
    bids: Vec<ExactBookLevel>,
    asks: Vec<ExactBookLevel>,
}
impl Inputs {
    pub(super) fn new(s: &SharedSettingsSnapshot) -> Self {
        let symbol = PairIdentity::new("BTCUSDT").unwrap();
        Self {
            identity: SourceIdentity::new(
                VenueId::Binance,
                MarketFamily::UsdM,
                symbol,
                SourceRoute::RpiDepth,
                IdentityProvenance::PayloadVerified,
                1,
                s.revision(),
                s.fingerprint(),
            ),
            grid: InstrumentGrid::from_increments("0.10", "0.001").unwrap(),
            provenance: RpiDepthGridProvenance {
                endpoint: RpiDepthGridEndpoint::BinanceUsdMExchangeInfo,
                market_family: MarketFamily::UsdM,
                symbol,
                price_filter: RpiDepthGridFilter::PriceFilterTickSize,
                quantity_filter: RpiDepthGridFilter::LotSizeStepSize,
                metadata_fetch_time_us: 999_990,
                source_generation: 1,
            },
            bids: (0..1000)
                .map(|n| ExactBookLevel {
                    price: PriceTicks(200_010 - n),
                    quantity: QuantityLots(1000),
                })
                .collect(),
            asks: (0..1000)
                .map(|n| ExactBookLevel {
                    price: PriceTicks(200_011 + n),
                    quantity: QuantityLots(1000),
                })
                .collect(),
        }
    }
    pub(super) fn generation(&self) -> RpiDepthRecord {
        RpiDepthRecord::Generation(RpiDepthGenerationRecord {
            identity: self.identity,
            previous_generation: None,
            transition_time_us: 1_000_000,
            reason: RpiDepthGenerationReason::Started,
            metadata: RpiDepthGenerationMetadata::Exact {
                grid: self.grid,
                provenance: self.provenance,
            },
        })
    }
    pub(super) fn pair(&self, ordinal: u64, slot: u64) -> [RpiDepthRecord; 2] {
        let now = 1_000_000 + slot * 1000;
        let observation = if ordinal == 0 {
            RpiDepthObservation::Snapshot(RpiDepthSnapshot {
                identity: self.identity,
                last_update_id: 100,
                event_time_us: now - 2,
                transaction_time_us: now - 3,
                transport_receive_time_us: now - 1,
                admission_time_us: now,
                apply_ordinal: 0,
                grid: self.grid,
                grid_provenance: Some(self.provenance),
                bids: self.bids.clone(),
                asks: self.asks.clone(),
                provider_hides_crossed_levels: true,
            })
        } else {
            RpiDepthObservation::Delta(RpiDepthDelta {
                identity: self.identity,
                first_update_id: if ordinal == 1 { 100 } else { 100 + ordinal },
                final_update_id: 100 + ordinal,
                previous_final_update_id: 99 + ordinal,
                event_time_us: now - 2,
                transaction_time_us: now - 3,
                transport_receive_time_us: now - 1,
                admission_time_us: now,
                apply_ordinal: ordinal,
                grid: self.grid,
                grid_provenance: Some(self.provenance),
                bids: self.bids.clone(),
                asks: self.asks.clone(),
            })
        };
        [
            RpiDepthRecord::Observation(observation),
            RpiDepthRecord::Quality(RpiDepthQualityRecord {
                identity: self.identity,
                measured_at_us: now,
                apply_ordinal: ordinal,
                quality: RpiDepthQualitySnapshot {
                    availability: RpiDepthAvailability::Ready,
                    source_generation: 1,
                    freshness_age_us: Some(1),
                    continuous: true,
                    retained_bid_levels: 1000,
                    retained_ask_levels: 1000,
                    bid_depth_coverage_bps: 10_000,
                    ask_depth_coverage_bps: 10_000,
                    join_skew_us: None,
                    join_ready: false,
                    recovery_count: 0,
                    limitations: LimitationSet::default(),
                },
            }),
        ]
    }
}

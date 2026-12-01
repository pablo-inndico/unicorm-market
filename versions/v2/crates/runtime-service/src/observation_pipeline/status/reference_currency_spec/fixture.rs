use super::*;
use crate::observation_pipeline::{
    family_state::initial_families,
    ingress::{IngressOutcome, ObservationIngress, ObservationReceiver},
    linked_recorder_supervisor::LinkedRecorderState,
    mapper::{ObservationWorkItem, direct_work_item},
    reference_owner::{ReferenceOwner, continuation::ReferenceShellState},
    rpi_trade::RpiTradeState,
    status::{ObservationCache, ObservationSnapshotState, publish_snapshot},
};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

#[derive(Clone, Copy)]
pub(super) enum Input {
    Spot,
    Rich,
    Compatibility,
}
pub(super) struct Fixture {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) ingress: ObservationIngress,
    receiver: ObservationReceiver,
    pub(super) reference: ReferenceOwner,
    rpi: RpiTradeState,
    families: Vec<FamilySnapshot>,
    cache: ObservationCache,
    time: u64,
}
impl Fixture {
    pub(super) fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.observation_policy.executed_trade_bridge = true;
        c.observation_policy.reference_price_bridge = true;
        c.observation_policy.high_rate_queue_capacity = 1;
        c.observation_policy.reference_queue_capacity = 1;
        let settings = SettingsPort::new().apply(c).unwrap();
        let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
        Self {
            reference: ReferenceOwner::new(&settings).unwrap(),
            rpi: RpiTradeState::new(&settings),
            families: initial_families(&settings),
            settings,
            ingress,
            receiver,
            cache: ObservationCache::new(),
            time: crate::now_us() - 10_000,
        }
    }
    pub(super) fn item(
        &self,
        input: Input,
        generation: u64,
        seq: u64,
        price: f64,
    ) -> ObservationWorkItem {
        let spot = matches!(input, Input::Spot);
        let rich = matches!(input, Input::Rich);
        let source = SourceIdentity::new(
            VenueId::Binance,
            if spot {
                MarketFamily::Spot
            } else {
                MarketFamily::UsdM
            },
            PairIdentity::new("BTCUSDT").unwrap(),
            if spot {
                SourceRoute::SpotPublicTrade
            } else {
                SourceRoute::FuturesPublicTrade
            },
            if rich {
                IdentityProvenance::PayloadVerified
            } else {
                IdentityProvenance::CompatibilityRoute
            },
            generation,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        let payload = if rich {
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price,
                total_quantity: 4.0,
                non_rpi_quantity: Some(3.0),
            }
        } else {
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price,
                total_quantity: 4.0,
            }
        };
        direct_work_item(
            Observation::new(
                ObservationHeader::new(
                    DataClass::DirectMarketEvent,
                    ObservationFamily::ExecutedTrade,
                    ProviderSampleIdentity::new(source, seq, self.time + seq, self.time + seq)
                        .unwrap(),
                    [],
                ),
                payload,
            ),
            &self.settings,
        )
        .unwrap()
    }
    pub(super) fn mark(&self, seq: u64, price: f64) -> ObservationWorkItem {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::MarkPrice,
            IdentityProvenance::RouteConfigured,
            1,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        super::super::point_currency_spec::fixture::bound_item(
            &self.ingress,
            &self.settings,
            Observation::new(
                ObservationHeader::new(
                    DataClass::ProviderAggregateSample,
                    ObservationFamily::ReferencePrice,
                    ProviderSampleIdentity::new(source, seq, self.time + seq, self.time + seq)
                        .unwrap(),
                    [],
                ),
                ObservationPayload::ReferencePrice {
                    mark_price: price,
                    index_price: Some(60_000.0),
                    estimated_settle_price: None,
                    funding_rate: None,
                    next_funding_time_us: None,
                },
            ),
        )
    }
    pub(super) fn consume(&mut self) -> ObservationFamily {
        let item = self
            .receiver
            .try_next()
            .expect("actual accepted queue item");
        assert!(Arc::ptr_eq(&item.settings, &self.settings));
        let outcome = self.rpi.apply(&item);
        assert!(!matches!(
            outcome,
            Some(
                RpiReducerOutcome::RejectedInvalid
                    | RpiReducerOutcome::RejectedGeneration
                    | RpiReducerOutcome::RejectedOrder
            )
        ));
        self.receiver
            .apply_family_state(&mut self.families, &item, &self.settings)
            .unwrap();
        self.reference
            .apply_item(&item, crate::now_us())
            .unwrap()
            .unwrap();
        item.observation.header.family
    }
    pub(super) fn seed(&mut self, futures: Input, generation: u64) {
        for item in [
            self.item(Input::Spot, 1, 1, 60_000.0),
            self.mark(1, 60_060.0),
            self.item(futures, generation, 2, 60_030.0),
        ] {
            assert_eq!(self.ingress.try_publish(item), IngressOutcome::Accepted);
            self.consume();
        }
        close(
            self.publish()
                .reference
                .unwrap()
                .spot_perpetual_basis
                .metric
                .value,
            5.0,
        );
    }
    pub(super) fn cold(&mut self) {
        let before = self.reference.snapshot().unwrap();
        let shell = ReferenceShellState::try_from((
            &self.reference,
            &self.settings,
            before.published_at_us,
        ))
        .unwrap();
        self.reference =
            ReferenceOwner::try_from((shell, &self.settings, before.published_at_us)).unwrap();
        assert_eq!(
            self.reference.snapshot(),
            Some(before),
            "raw cold cache remains exact"
        );
    }
    pub(super) fn publish(&self) -> Arc<ObservationSnapshot> {
        self.publish_owner(&self.reference)
    }
    pub(super) fn publish_owner(&self, owner: &ReferenceOwner) -> Arc<ObservationSnapshot> {
        self.publish_raw(owner.snapshot().unwrap(), owner)
    }
    pub(super) fn publish_raw(
        &self,
        raw: ReferenceObservationSnapshot,
        owner: &ReferenceOwner,
    ) -> Arc<ObservationSnapshot> {
        assert!(publish_snapshot(
            &self.cache,
            &self.ingress,
            None,
            LinkedRecorderState::RecordingDisabled,
            &self.settings,
            ObservationSnapshotState {
                public_trades: None,
                reference_point_witness: Some(owner.point_witness()),
                oi_point_witness: None,
                reference_witness: Some(owner.trade_witness()),
                rpi_fact: self.rpi.latest_fact(),
                top_account: None,
                top_position: None,
                families: &self.families,
                metrics: self.rpi.metrics(),
                reference: Some(raw),
                open_interest: None,
                liquidation: None,
                global_account: None,
                global_account_change: None,
            }
        ));
        self.cache.try_snapshot().unwrap()
    }
    pub(super) fn other_owner(&self) -> ReferenceOwner {
        let other = SettingsPort::new()
            .apply(self.settings.candidate().clone())
            .unwrap();
        assert_eq!(other.fingerprint(), self.settings.fingerprint());
        assert_eq!(other.revision(), self.settings.revision());
        assert!(!Arc::ptr_eq(&other, &self.settings));
        let mut owner = ReferenceOwner::new(&other).unwrap();
        for input in [Input::Spot, Input::Rich] {
            owner
                .apply(
                    self.item(
                        input,
                        1,
                        1,
                        if matches!(input, Input::Spot) {
                            60_000.0
                        } else {
                            60_030.0
                        },
                    )
                    .observation,
                    crate::now_us(),
                )
                .unwrap()
                .unwrap();
        }
        owner
    }
    pub(super) fn exhaust_admission(&mut self) {
        self.reference.exhaust_admission_for_test();
    }
}
pub(super) fn close(actual: Option<f64>, expected: f64) {
    assert!((actual.expect("qualified live value") - expected).abs() < 1e-8);
}

use super::*;
use crate::observation_pipeline::{
    family_state::initial_families,
    linked_recorder_supervisor::LinkedRecorderState,
    mapper::{ObservationWorkItem, direct_work_item},
    rpi_trade::RpiTradeState,
    status::{ObservationCache, ObservationSnapshotState, publish_snapshot},
};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

#[derive(Clone, Copy)]
pub(super) enum Input {
    RichFutures,
    CompatibilityFutures,
    CompatibilitySpot,
}

pub(super) struct Fixture {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) ingress: ObservationIngress,
    pub(super) receiver: ObservationReceiver,
    pub(super) families: Vec<FamilySnapshot>,
    pub(super) rpi: RpiTradeState,
    cache: ObservationCache,
    time_us: u64,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate.observation_policy.high_rate_queue_capacity = 1;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
        Self {
            families: initial_families(&settings),
            rpi: RpiTradeState::new(&settings),
            settings,
            ingress,
            receiver,
            cache: ObservationCache::new(),
            time_us: crate::now_us() - 10_000,
        }
    }

    pub(super) fn item(
        &self,
        input: Input,
        generation: u64,
        sequence: u64,
        total: f64,
    ) -> ObservationWorkItem {
        let (market, route, provenance) = match input {
            Input::RichFutures => (
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                IdentityProvenance::PayloadVerified,
            ),
            Input::CompatibilityFutures => (
                MarketFamily::UsdM,
                SourceRoute::FuturesPublicTrade,
                IdentityProvenance::CompatibilityRoute,
            ),
            Input::CompatibilitySpot => (
                MarketFamily::Spot,
                SourceRoute::SpotPublicTrade,
                IdentityProvenance::CompatibilityRoute,
            ),
        };
        let source = SourceIdentity::new(
            VenueId::Binance,
            market,
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            provenance,
            generation,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        let sample = ProviderSampleIdentity::new(
            source,
            sequence,
            self.time_us + sequence,
            self.time_us + sequence,
        )
        .unwrap();
        let payload = if matches!(input, Input::RichFutures) {
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 60_030.0,
                total_quantity: total,
                non_rpi_quantity: Some(3.0),
            }
        } else {
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 60_000.0,
                total_quantity: total,
            }
        };
        direct_work_item(
            Observation::new(
                ObservationHeader::new(
                    DataClass::DirectMarketEvent,
                    ObservationFamily::ExecutedTrade,
                    sample,
                    [],
                ),
                payload,
            ),
            &self.settings,
        )
        .unwrap()
    }

    pub(super) fn apply_owned(&mut self, item: &ObservationWorkItem) -> bool {
        if matches!(
            self.rpi.apply(item),
            Some(
                RpiReducerOutcome::RejectedGeneration
                    | RpiReducerOutcome::RejectedInvalid
                    | RpiReducerOutcome::RejectedOrder
            )
        ) {
            return false;
        }
        self.receiver
            .apply_family_state(&mut self.families, item, &self.settings)
            .is_some()
    }

    pub(super) fn consume(&mut self) {
        let item = self.receiver.try_next().expect("accepted queue item");
        assert!(
            self.apply_owned(&item),
            "owned source application rejected current input"
        );
    }

    pub(super) fn seed(&mut self) {
        assert_eq!(
            self.ingress
                .try_publish(self.item(Input::RichFutures, 1, 1, 4.0)),
            IngressOutcome::Accepted
        );
        self.consume();
        assert!(self.publish());
        assert_eq!(self.snapshot().metrics[0].value, Some(1.0));
    }

    pub(super) fn publish(&self) -> bool {
        publish_snapshot(
            &self.cache,
            &self.ingress,
            None,
            LinkedRecorderState::RecordingDisabled,
            &self.settings,
            ObservationSnapshotState {
                public_trades: None,
                reference_point_witness: None,
                oi_point_witness: None,
                reference_witness: None,
                rpi_fact: self.rpi.latest_fact(),
                top_position: None,
                top_account: None,
                families: &self.families,
                metrics: self.rpi.metrics(),
                reference: None,
                open_interest: None,
                liquidation: None,
                global_account: None,
                global_account_change: None,
            },
        )
    }

    pub(super) fn snapshot(&self) -> Arc<ObservationSnapshot> {
        self.cache
            .try_snapshot()
            .expect("previous immutable publication")
    }

    pub(super) fn current_ingress(&self) -> FamilyIngressSnapshot {
        let snapshot = self.ingress.snapshot();
        let mut family = *snapshot.family(ObservationFamily::ExecutedTrade).unwrap();
        let key = trade_currency::TradeNamespace::classify(
            self.item(Input::RichFutures, 1, 1, 4.0).observation,
        )
        .unwrap();
        family.generation = snapshot.trade_currency.unwrap().frontier(key);
        family
    }

    pub(super) fn lose_first_epoch(&self) {
        self.ingress.record_loss(ObservationIngressLoss {
            family: ObservationFamily::ExecutedTrade,
            source_generation: 1,
            provider_sequence: 9,
            event_time_us: self.time_us + 9,
            receive_time_us: self.time_us + 9,
        });
        assert!(self.publish());
        assert_eq!(self.snapshot().metrics[0].value, None);
    }
}

impl Fixture {
    pub(super) fn assert_coherent_snapshot_during_loss() {
        let mut f = Self::new();
        f.seed();
        assert_eq!(
            f.ingress.try_publish(f.item(Input::RichFutures, 1, 2, 4.0)),
            IngressOutcome::Accepted
        );
        let snapshot = f.ingress.snapshot_observed(|| {
            assert_eq!(
                f.ingress.try_publish(f.item(Input::RichFutures, 2, 3, 4.0)),
                IngressOutcome::Full
            );
        });
        assert_eq!(
            snapshot
                .family(ObservationFamily::ExecutedTrade)
                .unwrap()
                .drops,
            1
        );
        assert!(
            snapshot.trade_currency.is_none(),
            "the coherent read must include family telemetry, not only currency rows"
        );
        assert!(
            !snapshot
                .family(ObservationFamily::ExecutedTrade)
                .unwrap()
                .authoritative
        );
    }
}

use super::*;
use crate::observation_pipeline::{
    family_state::{initial_families, refresh_freshness},
    ingress::{IngressOutcome, ObservationIngress, ObservationReceiver},
    linked_recorder_supervisor::LinkedRecorderState,
    rpi_trade::RpiTradeState,
    status::{ObservationCache, ObservationCacheRead, ObservationSnapshotState, publish_snapshot},
};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

pub(super) const OLD: u64 = 10_000_000;
pub(super) const RECENT: u64 = 10_900_000;
pub(super) const BUDGET: u64 = 1_000_000;
pub(super) const EXPIRED: u64 = OLD + BUDGET + 1;

pub(super) struct Fixture {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) owner: ReferenceOwner,
    families: Vec<FamilySnapshot>,
    ingress: ObservationIngress,
    receiver: ObservationReceiver,
    cache: ObservationCache,
    rpi: RpiTradeState,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let mut candidate = SettingsCandidate::minimal("BTCUSDT");
        candidate.observation_policy.executed_trade_bridge = true;
        candidate.observation_policy.reference_price_bridge = true;
        candidate.stale_after_us = BUDGET;
        let settings = SettingsPort::new().apply(candidate).unwrap();
        let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
        Self {
            owner: ReferenceOwner::new(&settings).unwrap(),
            families: initial_families(&settings),
            rpi: RpiTradeState::new(&settings),
            ingress,
            receiver,
            cache: ObservationCache::new(),
            settings,
        }
    }

    pub(super) fn input(&self, route: SourceRoute, sequence: u64, time: u64) -> TypedObservation {
        let market = if route == SourceRoute::SpotPublicTrade {
            MarketFamily::Spot
        } else {
            MarketFamily::UsdM
        };
        let payload = if route == SourceRoute::MarkPrice {
            ObservationPayload::ReferencePrice {
                mark_price: 60_060.0,
                index_price: Some(60_000.0),
                estimated_settle_price: Some(60_020.0),
                funding_rate: Some(0.0001),
                next_funding_time_us: Some(3_600_000_000),
            }
        } else if market == MarketFamily::Spot {
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 60_000.0,
                total_quantity: 4.0,
            }
        } else {
            ObservationPayload::ExecutedTradeRpi {
                side: TradeSide::Buy,
                buyer_is_maker: false,
                price: 60_030.0,
                total_quantity: 4.0,
                non_rpi_quantity: Some(3.0),
            }
        };
        let sample = ProviderSampleIdentity::new(
            SourceIdentity::new(
                VenueId::Binance,
                market,
                PairIdentity::new("BTCUSDT").unwrap(),
                route,
                IdentityProvenance::PayloadVerified,
                1,
                self.settings.revision(),
                self.settings.fingerprint(),
            ),
            sequence,
            time,
            time,
        )
        .unwrap();
        Observation::new(
            ObservationHeader::new(payload.data_class(), payload.family(), sample, []),
            payload,
        )
    }

    pub(super) fn admit(&mut self, route: SourceRoute, sequence: u64, time: u64) {
        let observation = self.input(route, sequence, time);
        let item = crate::observation_pipeline::status::point_currency_spec::fixture::bound_item(
            &self.ingress,
            &self.settings,
            observation,
        );
        let observation = item.observation;
        assert_eq!(self.ingress.try_publish(item), IngressOutcome::Accepted);
        let item = self.receiver.try_next().expect("accepted current input");
        assert!(Arc::ptr_eq(&item.settings, &self.settings));
        assert_eq!(item.observation, observation);
        let rpi_outcome = self.rpi.apply(&item);
        if route == SourceRoute::FuturesPublicTrade {
            assert!(matches!(
                rpi_outcome,
                Some(RpiReducerOutcome::Applied | RpiReducerOutcome::AppliedOverflow)
            ));
        } else {
            assert_eq!(rpi_outcome, None);
        }
        self.receiver
            .apply_family_state(&mut self.families, &item, &self.settings)
            .unwrap();
        self.owner.apply_item(&item, time).unwrap().unwrap();
    }

    pub(super) fn seed(&mut self, older_reference: bool) {
        if older_reference {
            self.admit(SourceRoute::MarkPrice, 1, OLD);
        }
        let trades_at = if older_reference { RECENT } else { OLD };
        self.admit(SourceRoute::SpotPublicTrade, 1, trades_at);
        self.admit(SourceRoute::FuturesPublicTrade, 2, trades_at);
        if !older_reference {
            self.admit(SourceRoute::MarkPrice, 1, RECENT);
        }
    }

    pub(super) fn tick(&mut self, time: u64) {
        refresh_freshness(&mut self.families, time, BUDGET);
        self.rpi.refresh_stale(time, BUDGET);
        assert_eq!(
            self.owner.on_timer(time).unwrap(),
            None,
            "no period boundary"
        );
    }

    pub(super) fn publish(&self) -> Arc<ObservationSnapshot> {
        assert!(publish_snapshot(
            &self.cache,
            &self.ingress,
            None,
            LinkedRecorderState::RecordingDisabled,
            &self.settings,
            ObservationSnapshotState {
                public_trades: None,
                reference_point_witness: Some(self.owner.point_witness()),
                oi_point_witness: None,
                reference_witness: Some(self.owner.trade_witness()),
                rpi_fact: self.rpi.latest_fact(),
                top_position: None,
                top_account: None,
                families: &self.families,
                metrics: self.rpi.metrics(),
                reference: self.owner.snapshot(),
                open_interest: None,
                liquidation: None,
                global_account: None,
                global_account_change: None,
            },
        ));
        match self.cache.try_read() {
            ObservationCacheRead::Ready(Some(snapshot)) => snapshot,
            _ => panic!("publication must be available without another owner or I/O"),
        }
    }
}

pub(super) fn facts_equal(a: &ReferenceObservationSnapshot, b: &ReferenceObservationSnapshot) {
    assert_eq!(a.spot_trade, b.spot_trade);
    assert_eq!(a.perpetual_trade, b.perpetual_trade);
    assert_eq!(a.mark, b.mark);
    assert_eq!(a.index, b.index);
    assert_eq!(a.estimated_settlement, b.estimated_settlement);
    assert_eq!(a.current_funding, b.current_funding);
    assert_eq!(a.funding_policy, b.funding_policy);
    assert_eq!(a.funding_policy_quality, b.funding_policy_quality);
    assert_eq!(a.provider_basis_quality, b.provider_basis_quality);
    assert_eq!(a.latest_admission, b.latest_admission);
    assert_eq!(a.settings_revision, b.settings_revision);
    assert_eq!(a.settings_fingerprint, b.settings_fingerprint);
    let mut periods = a.periods;
    periods.published_at_us = b.periods.published_at_us;
    assert_eq!(
        periods, b.periods,
        "scheduled period contents must not change"
    );
}

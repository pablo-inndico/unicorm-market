#![cfg(test)]
use super::*;
use crate::observation_pipeline::{
    family_state::{apply_family_state, initial_families, refresh_freshness},
    ingress::{IngressOutcome, ObservationIngress, ObservationIngressLoss, ObservationReceiver},
    reference_owner::ReferenceOwner,
    rpi_trade::RpiTradeState,
};
use std::sync::Arc;
use v2_runtime_core::{SettingsCandidate, SettingsPort, SharedSettingsSnapshot};

pub(super) struct Fixture {
    pub(super) settings: SharedSettingsSnapshot,
    pub(super) rpi: RpiTradeState,
    pub(super) reference: ReferenceOwner,
    pub(super) oi: OpenInterestReducer,
    oi_point_witness: crate::observation_pipeline::open_interest_owner::OpenInterestPointWitness,
    pub(super) metrics: Vec<MetricSnapshot>,
    pub(super) reference_view: Option<ReferenceObservationSnapshot>,
    pub(super) oi_view: OpenInterestObservationSnapshot,
    pub(super) ingress: ObservationIngress,
    receiver: ObservationReceiver,
    families: Vec<FamilySnapshot>,
    cache: ObservationCache,
    latest: [Option<TypedObservation>; 12],
    time: u64,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let mut c = SettingsCandidate::minimal("BTCUSDT");
        c.stale_after_us = 60_000_000;
        c.max_cross_source_skew_us = 5_000;
        let p = &mut c.observation_policy;
        p.executed_trade_bridge = true;
        p.reference_price_bridge = true;
        p.current_open_interest_bridge = true;
        p.funding_policy_sampler_enabled = true;
        p.provider_basis_sampler_enabled = true;
        p.high_rate_queue_capacity = 1;
        p.reference_queue_capacity = 1;
        p.sampled_queue_capacity = 1;
        let settings = SettingsPort::new().apply(c).unwrap();
        let (ingress, receiver) = ObservationIngress::bounded(settings.clone());
        let reference = ReferenceOwner::new(&settings).unwrap();
        let oi = OpenInterestReducer::new(OpenInterestPolicy {
            freshness_us: 60_000_000,
            max_join_skew_us: 5_000,
            metric_window_us: settings.candidate().open_interest_poll_us,
        })
        .unwrap();
        let mut f = Self {
            families: initial_families(&settings),
            oi_point_witness:
                crate::observation_pipeline::open_interest_owner::OpenInterestPointWitness::new(
                    &settings,
                ),
            rpi: RpiTradeState::new(&settings),
            reference_view: None,
            oi_view: oi.snapshot(),
            reference,
            oi,
            settings,
            ingress,
            receiver,
            metrics: Vec::new(),
            cache: ObservationCache::new(),
            latest: [None; 12],
            time: crate::now_us() - 10_000,
        };
        f.seed();
        refresh_freshness(
            &mut f.families,
            f.time + 5,
            f.settings.candidate().stale_after_us,
        );
        f.metrics = f.rpi.metrics().to_vec();
        f.reference_view = f.reference.snapshot();
        f.oi_view = f.oi.snapshot();
        f
    }

    fn observation(
        &self,
        route: SourceRoute,
        sequence: u64,
        time: u64,
        payload: ObservationPayload,
    ) -> TypedObservation {
        let source = SourceIdentity::new(
            VenueId::Binance,
            if route == SourceRoute::SpotPublicTrade {
                MarketFamily::Spot
            } else {
                MarketFamily::UsdM
            },
            PairIdentity::new("BTCUSDT").unwrap(),
            route,
            IdentityProvenance::PayloadVerified,
            1,
            self.settings.revision(),
            self.settings.fingerprint(),
        );
        Observation::new(
            ObservationHeader::new(
                payload.data_class(),
                payload.family(),
                ProviderSampleIdentity::new(source, sequence, time, time).unwrap(),
                [],
            ),
            payload,
        )
    }

    fn trade(&self, route: SourceRoute, seq: u64, time: u64) -> TypedObservation {
        let payload = if route == SourceRoute::SpotPublicTrade {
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
        self.observation(route, seq, time, payload)
    }

    fn admit(&mut self, observation: TypedObservation) {
        let time = observation.header.sample.receive_time_us;
        let item = self.bound_item(observation);
        let observation = item.observation;
        assert_eq!(self.ingress.try_publish(item), IngressOutcome::Accepted);
        let item = self.receiver.try_next().expect("admitted work");
        let _ = self.rpi.apply(&item);
        let _ = self.reference.apply_item(&item, time).unwrap();
        let outcome = self.oi.apply(item.observation, time);
        if matches!(
            outcome,
            OpenInterestApplyOutcome::Applied | OpenInterestApplyOutcome::ResetGeneration
        ) {
            match item.observation.payload {
                ObservationPayload::CurrentOpenInterest { .. } => self
                    .oi_point_witness
                    .oi_committed(&item, &self.oi.snapshot()),
                ObservationPayload::ReferencePrice { .. } => self
                    .oi_point_witness
                    .mark_committed(&item, &self.oi.snapshot()),
                _ => {}
            }
        }
        apply_family_state(&mut self.families, &item, &self.settings).unwrap();
        self.latest[usize::from(observation.header.family.code() - 1)] = Some(observation);
    }

    fn seed(&mut self) {
        let period = ProviderBasisPeriod::FiveMinutes.duration_us();
        let end = (self.time / period - 1) * period;
        self.admit(self.trade(SourceRoute::SpotPublicTrade, 1, end - 2));
        self.admit(self.trade(SourceRoute::FuturesPublicTrade, 2, end - 1));
        assert!(self.reference.on_timer(end).unwrap().is_some());
        let basis = ObservationPayload::ProviderBasis {
            contract_type: BasisContractType::Perpetual,
            period: ProviderBasisPeriod::FiveMinutes,
            period_start_us: end - period,
            index_price: 60_000.0,
            futures_price: 60_030.0,
            absolute_basis: 30.0,
            basis_rate: 0.0005,
            annualized_basis_rate: None,
            provider_period_revision: Some(1),
            record_kind: ProviderBasisRecordKind::ValueRevision,
            is_new_value: true,
            closed_at_confirmation: true,
        };
        let mut provider = self.observation(SourceRoute::ProviderBasis, 1, end - period, basis);
        provider.header.sample.receive_time_us = end + 5_001;
        self.admit(provider);
        self.admit(self.trade(SourceRoute::SpotPublicTrade, 3, self.time + 1));
        self.admit(self.trade(SourceRoute::FuturesPublicTrade, 4, self.time + 2));
        self.admit(self.observation(
            SourceRoute::MarkPrice,
            1,
            self.time + 3,
            ObservationPayload::ReferencePrice {
                mark_price: 60_060.0,
                index_price: Some(60_000.0),
                estimated_settle_price: Some(60_020.0),
                funding_rate: Some(0.0001),
                next_funding_time_us: Some(self.time + 3_600_000_000),
            },
        ));
        for (seq, value) in [(1, 10.0), (2, 12.0)] {
            self.admit(self.observation(
                SourceRoute::CurrentOpenInterest,
                seq,
                self.time + 3 + seq,
                ObservationPayload::CurrentOpenInterest {
                    open_interest_base: value,
                    requested_cadence_us: self.settings.candidate().open_interest_poll_us,
                    observed_cadence_us: Some(1_000),
                    rate_limited: false,
                },
            ));
        }
        let mut quality = CurrentOpenInterestQuality::unavailable();
        quality.samples = 2;
        quality.last_sample_us = self.time + 5;
        quality.availability = A::Authoritative;
        self.oi.set_current_quality(quality);
    }

    pub(super) fn bound_item(
        &self,
        observation: TypedObservation,
    ) -> crate::observation_pipeline::mapper::ObservationWorkItem {
        crate::observation_pipeline::status::point_currency_spec::fixture::bound_item(
            &self.ingress,
            &self.settings,
            observation,
        )
    }

    pub(super) fn saturate(&self, family: ObservationFamily) {
        let original = self.latest[usize::from(family.code() - 1)].unwrap();
        for (offset, expected) in [(1, IngressOutcome::Accepted), (2, IngressOutcome::Full)] {
            let mut next = original;
            next.header.sample.provider_sequence += offset;
            next.header.sample.event_time_us += offset;
            next.header.sample.receive_time_us += offset;
            assert_eq!(self.ingress.try_publish(self.bound_item(next)), expected);
        }
        assert_eq!(self.ingress.snapshot().family(family).unwrap().drops, 1);
    }

    pub(super) fn lose_unrelated(&self, family: ObservationFamily) {
        self.ingress.record_loss(ObservationIngressLoss {
            family,
            source_generation: 1,
            provider_sequence: 99,
            event_time_us: self.time + 9,
            receive_time_us: self.time + 9,
        });
        assert_eq!(self.ingress.snapshot().family(family).unwrap().drops, 1);
    }

    pub(super) fn publish(&self, recorder_state: R) -> Arc<ObservationSnapshot> {
        assert!(publish_snapshot(
            &self.cache,
            &self.ingress,
            None,
            recorder_state,
            &self.settings,
            ObservationSnapshotState {
                public_trades: None,
                reference_point_witness: Some(self.reference.point_witness()),
                oi_point_witness: Some(&self.oi_point_witness),
                reference_witness: Some(self.reference.trade_witness()),
                rpi_fact: self.rpi.latest_fact(),
                top_position: None,
                top_account: None,
                families: &self.families,
                metrics: &self.metrics,
                reference: self.reference_view,
                open_interest: Some(self.oi_view),
                liquidation: None,
                global_account: None,
                global_account_change: None
            }
        ));
        match self.cache.try_read() {
            ObservationCacheRead::Ready(Some(snapshot)) => snapshot,
            _ => panic!("bounded publication unavailable"),
        }
    }
}

pub(super) fn values(s: &ObservationSnapshot) -> Vec<MetricSnapshot> {
    let r = s.reference.unwrap();
    let oi = s.open_interest.unwrap();
    s.metrics
        .iter()
        .copied()
        .chain([
            r.spot_perpetual_basis.metric,
            r.mark_index_premium.metric,
            oi.relative_change,
            oi.marked_quote_amount,
        ])
        .collect()
}

pub(super) fn facts_same(a: &ObservationSnapshot, b: &ObservationSnapshot) {
    let (mut r, old) = (b.reference.unwrap(), a.reference.unwrap());
    for (current, previous) in [
        (r.spot_perpetual_basis, old.spot_perpetual_basis),
        (r.mark_index_premium, old.mark_index_premium),
    ] {
        assert_eq!(current.reference_input, previous.reference_input);
        assert_eq!(current.comparison_input, previous.comparison_input);
    }
    r.spot_perpetual_basis = old.spot_perpetual_basis;
    r.mark_index_premium = old.mark_index_premium;
    assert_eq!(
        r, old,
        "reference facts, input identities, clocks and periods stay exact"
    );
    let (mut oi, old) = (b.open_interest.unwrap(), a.open_interest.unwrap());
    oi.relative_change = old.relative_change;
    oi.marked_quote_amount = old.marked_quote_amount;
    assert_eq!(
        oi, old,
        "provider OI, inputs, source quality and dataset state stay exact"
    );
    assert_eq!(a.settings_revision, b.settings_revision);
    assert_eq!(a.settings_fingerprint, b.settings_fingerprint);
}

#[test]
fn physical_retirement_does_not_veto_selected_compatibility_price_legs() {
    let mut f = Fixture::new();
    let mut compatibility = f.trade(SourceRoute::FuturesPublicTrade, 5, f.time + 6);
    compatibility.header.sample.source.provenance = IdentityProvenance::CompatibilityRoute;
    compatibility.payload = ObservationPayload::ExecutedTrade {
        side: TradeSide::Buy,
        price: 60_030.0,
        total_quantity: 4.0,
    };
    f.admit(compatibility);
    f.reference_view = f.reference.snapshot();
    let held = f.publish(R::RecordingDisabled);
    let basis = held.reference.unwrap().spot_perpetual_basis;
    assert!(
        basis.metric.value.is_some(),
        "selected compatibility leg is initially current"
    );
    assert!(
        f.ingress
            .observe_market_epoch(MarketFamily::UsdM, 8, &f.settings)
    );
    let current = f.publish(R::RecordingDisabled);
    assert_eq!(
        current.reference.unwrap().spot_perpetual_basis,
        basis,
        "retired rich-trade scope must not veto an independent selected compatibility leg"
    );
    assert!(
        current
            .metrics
            .iter()
            .filter(|m| matches!(
                m.identity.metric,
                MetricId::RpiExecutedQuantity | MetricId::RpiExecutedShare
            ))
            .all(|m| m.value.is_none())
    );
    let source = f.rpi.latest_fact().unwrap().header.sample.source;
    assert!(f.ingress.record_scoped_trade_loss(
        ObservationIngressLoss {
            family: ObservationFamily::ExecutedTrade,
            source_generation: source.source_generation,
            provider_sequence: 99,
            event_time_us: f.time + 7,
            receive_time_us: f.time + 7,
        },
        source,
        &f.settings
    ));
    let lost = f.publish(R::RecordingDisabled);
    assert_eq!(
        lost.reference.unwrap().spot_perpetual_basis,
        basis,
        "scoped rich-trade loss must not veto selected compatibility prices"
    );
    assert!(
        lost.families
            .iter()
            .any(|r| r.family == ObservationFamily::ExecutedTrade && r.lost > 0)
    );
}

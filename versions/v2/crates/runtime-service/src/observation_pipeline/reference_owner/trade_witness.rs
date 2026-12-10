//! Actor-applied live price inputs. Never a durable or producer-fence certificate.
use super::super::ingress::trade_currency::{TradeCurrencySnapshot, TradeNamespace};
use std::sync::Arc;
use v2_market_observation::{
    AdmittedReferenceFact, MarketFamily, PerpetualTradePriceFact, ReferenceAdmission,
    ReferenceFact, ReferenceObservationSnapshot, SpotTradePriceFact, TypedObservation,
};
use v2_runtime_core::SharedSettingsSnapshot;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::observation_pipeline) struct ReferenceTradeWitness {
    pub(super) settings: SharedSettingsSnapshot,
    spot: Option<AdmittedReferenceFact<SpotTradePriceFact>>,
    perpetual: Option<AdmittedReferenceFact<PerpetualTradePriceFact>>,
}
impl ReferenceTradeWitness {
    pub(super) fn new(settings: &SharedSettingsSnapshot) -> Self {
        Self {
            settings: settings.clone(),
            spot: None,
            perpetual: None,
        }
    }
    pub(super) fn committed(
        &mut self,
        observation: TypedObservation,
        admission: ReferenceAdmission,
        snapshot: &ReferenceObservationSnapshot,
    ) {
        if TradeNamespace::classify(observation).is_none() {
            return;
        }
        let sample = observation.header.sample;
        match sample.source.market_family {
            MarketFamily::Spot => {
                if let Some(fact) = snapshot
                    .spot_trade
                    .filter(|fact| fact.fact.identity == sample && fact.admission == admission)
                {
                    self.spot = Some(fact);
                }
            }
            MarketFamily::UsdM => {
                if let Some(fact) = snapshot
                    .perpetual_trade
                    .filter(|fact| fact.fact.identity == sample && fact.admission == admission)
                {
                    self.perpetual = Some(fact);
                }
            }
            MarketFamily::CoinM => {}
        }
    }
    pub(in crate::observation_pipeline) fn current(
        &self,
        snapshot: &ReferenceObservationSnapshot,
        currency: Option<TradeCurrencySnapshot>,
        settings: &SharedSettingsSnapshot,
    ) -> bool {
        let (Some(spot), Some(perpetual), Some(currency)) = (self.spot, self.perpetual, currency)
        else {
            return false;
        };
        let identity = snapshot.spot_perpetual_basis.metric.identity;
        Arc::ptr_eq(&self.settings, settings)
            && snapshot.schema_version
                == v2_market_observation::REFERENCE_OBSERVATION_SNAPSHOT_SCHEMA_VERSION
            && identity.metric == v2_market_observation::MetricId::SpotPerpetualBasis
            && identity.formula == v2_market_observation::FormulaId::SpotPerpetualBasisV1
            && identity.unit == v2_runtime_core::MeasurementUnit::BasisPoints
            && identity.window_us == settings.candidate().stale_after_us
            && snapshot.settings_revision == settings.revision()
            && snapshot.settings_fingerprint == settings.fingerprint()
            && snapshot.spot_trade.is_some_and(|cached| {
                cached.admission == spot.admission
                    && crate::observation_pipeline::shell_state::reference_fact_compatible(
                        ReferenceFact::SpotTrade(cached.fact),
                        ReferenceFact::SpotTrade(spot.fact),
                    )
            })
            && snapshot.perpetual_trade.is_some_and(|cached| {
                cached.admission == perpetual.admission
                    && crate::observation_pipeline::shell_state::reference_fact_compatible(
                        ReferenceFact::PerpetualTrade(cached.fact),
                        ReferenceFact::PerpetualTrade(perpetual.fact),
                    )
            })
            && snapshot.spot_perpetual_basis.reference_input == Some(spot.fact.identity)
            && snapshot.spot_perpetual_basis.comparison_input == Some(perpetual.fact.identity)
            && currency.authorizes_price_source(spot.fact.identity.source)
            && currency.authorizes_price_source(perpetual.fact.identity.source)
    }
}

#[cfg(test)]
mod tests {
    use super::super::ReferenceOwner;
    use super::*;
    use crate::observation_pipeline::ingress::trade_currency::TradeCurrency;
    use v2_market_observation::*;
    use v2_runtime_core::{SettingsCandidate, SettingsPort};
    fn input(s: &SharedSettingsSnapshot, spot: bool, seq: u64) -> TypedObservation {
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
            IdentityProvenance::PayloadVerified,
            1,
            s.revision(),
            s.fingerprint(),
        );
        Observation::new(
            ObservationHeader::new(
                DataClass::DirectMarketEvent,
                ObservationFamily::ExecutedTrade,
                ProviderSampleIdentity::new(source, seq, seq, seq).unwrap(),
                [],
            ),
            ObservationPayload::ExecutedTrade {
                side: TradeSide::Buy,
                price: 100.0 + seq as f64,
                total_quantity: 1.0,
            },
        )
    }
    #[test]
    fn max_partial_keeps_known_witnesses_and_never_certifies_unpublished_domain_facts() {
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let mut owner = ReferenceOwner::new(&settings).unwrap();
        let control = TradeCurrency::default();
        for (spot, seq) in [(true, 1), (false, 2)] {
            let observation = input(&settings, spot, seq);
            {
                let write = control.begin();
                write.commit(TradeNamespace::classify(observation).unwrap(), 1);
            }
            owner.apply(observation, seq).unwrap().unwrap();
        }
        let before = owner.trade_witness.clone();
        let cached = owner.snapshot().unwrap();
        assert!(before.current(&cached, control.snapshot(), &settings));
        owner.exhaust_admission_for_test();
        assert!(owner.apply(input(&settings, false, 3), 3).is_err());
        assert_eq!(owner.trade_witness, before);
        assert!(
            owner
                .trade_witness
                .current(&cached, control.snapshot(), &settings)
        );
        let advanced = owner.reducer.snapshot(3);
        assert_ne!(advanced.perpetual_trade, cached.perpetual_trade);
        assert!(
            !owner
                .trade_witness
                .current(&advanced, control.snapshot(), &settings)
        );
        assert!(std::mem::size_of::<ReferenceTradeWitness>() <= 512);
        eprintln!(
            "reference_witness_fixed_bytes={}",
            std::mem::size_of::<ReferenceTradeWitness>()
        );
    }
    #[test]
    fn equal_numeric_signed_zero_does_not_certify_a_different_raw_fact_word() {
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let mut owner = ReferenceOwner::new(&settings).unwrap();
        let control = TradeCurrency::default();
        for (spot, seq) in [(true, 1), (false, 2)] {
            let mut observation = input(&settings, spot, seq);
            if let ObservationPayload::ExecutedTrade { total_quantity, .. } =
                &mut observation.payload
            {
                *total_quantity = 0.0;
            }
            {
                let write = control.begin();
                write.commit(TradeNamespace::classify(observation).unwrap(), 1);
            }
            owner.apply(observation, seq).unwrap().unwrap();
        }
        let mut changed = owner.snapshot().unwrap();
        assert!(
            owner
                .trade_witness
                .current(&changed, control.snapshot(), &settings)
        );
        changed.spot_trade.as_mut().unwrap().fact.quantity = -0.0;
        assert_eq!(changed.spot_trade.unwrap().fact.quantity, 0.0);
        assert!(
            !owner
                .trade_witness
                .current(&changed, control.snapshot(), &settings)
        );
    }

    #[test]
    fn current_price_facts_do_not_certify_a_different_metric_contract() {
        let settings = SettingsPort::new()
            .apply(SettingsCandidate::minimal("BTCUSDT"))
            .unwrap();
        let mut owner = ReferenceOwner::new(&settings).unwrap();
        let control = TradeCurrency::default();
        for (spot, seq) in [(true, 1), (false, 2)] {
            let observation = input(&settings, spot, seq);
            {
                let write = control.begin();
                write.commit(TradeNamespace::classify(observation).unwrap(), 1);
            }
            owner.apply(observation, seq).unwrap().unwrap();
        }
        let baseline = owner.snapshot().unwrap();
        assert!(
            owner
                .trade_witness
                .current(&baseline, control.snapshot(), &settings)
        );
        for part in 0..5 {
            let mut changed = baseline;
            let identity = &mut changed.spot_perpetual_basis.metric.identity;
            match part {
                0 => identity.metric = MetricId::MarkIndexPremium,
                1 => identity.formula = FormulaId::MarkIndexPremiumV1,
                2 => identity.unit = v2_runtime_core::MeasurementUnit::Fraction,
                3 => identity.window_us += 1,
                _ => changed.schema_version += 1,
            }
            assert!(
                !owner
                    .trade_witness
                    .current(&changed, control.snapshot(), &settings),
                "changed contract component {part}"
            );
        }
    }
}

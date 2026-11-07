//! Test-only facade over existing canonical, owner and publication bodies.
use super::*;
use crate::observation_pipeline::ObservationPipeline;
use v2_market_observation::liquidation::{
    LiquidationInstrument, LiquidationOrderSide as Side, LiquidationOrderStatus as Status,
    LiquidationQuantityUnit as Unit,
};
use v2_market_observation::{
    IdentityProvenance, LimitationCode, MarketFamily, ObservationAvailability, SourceRoute,
    VenueId, liquidation::MAX_LIQUIDATION_SAMPLES,
};

impl ObservationPipeline {
    /// Reach the private descendant fixture without exporting owner modules.
    pub(crate) fn liquidation_load_fixture() -> Fixture {
        Fixture::new(settings())
    }
}

impl Fixture {
    /// Preparation is outside measured post-canonical handoff service.
    pub(crate) fn accepted_for_load(&mut self, side: AggressorSide) -> ParsedFuturesEvent {
        let input = self.envelope(side, 98.5);
        assert_eq!(
            self.runtime.accept_market_input(&input.event).unwrap(),
            MarketApplyOutcome::Accepted
        );
        input
    }
    /// Measure the same inner body called by the real public pipeline port.
    pub(crate) fn handoff_for_load(&self, input: &ParsedFuturesEvent) -> IngressOutcome {
        admit_to(
            &self.state().ingress,
            &input.event,
            input.liquidation.unwrap(),
            &self.settings,
        )
    }
    /// The actual receiver/unit and paired publication form one measured step.
    pub(crate) fn process_for_load(&mut self) -> Arc<ObservationSnapshot> {
        self.consume();
        self.publish()
    }
    /// Controlled final timer argument; this owner accepts no later market input.
    pub(crate) fn expire_for_load(&mut self) -> Arc<ObservationSnapshot> {
        let view = self.state().liquidation.view().unwrap();
        let expired_at = view
            .last_receive_time_us
            .unwrap()
            .checked_add(view.window_us)
            .unwrap();
        self.state_mut().refresh_unit(expired_at, &mut |_| {});
        self.publish()
    }
    /// Retain the established successful shutdown and idle-history Drop receipt.
    pub(crate) fn finish_load(&mut self) {
        self.close();
        assert!(self.cleanup_complete.load(Ordering::Acquire));
    }
}

impl Fixture {
    pub(crate) fn verify_for_load(
        &self,
        snapshot: &ObservationSnapshot,
        input: LiquidationCompanion,
        count: usize,
        first: u64,
    ) {
        let liq = snapshot.liquidation.unwrap();
        let v = liq.window;
        let retained = count.min(MAX_LIQUIDATION_SAMPLES);
        let capacity_lost = count > MAX_LIQUIDATION_SAMPLES;
        assert_eq!((liq.owner_generation, v.retained_samples), (3, retained));
        assert_eq!(v.first_receive_time_us, Some(first));
        assert_eq!(v.last_receive_time_us, Some(input.receive_time_us));
        assert_eq!(v.covered_span_us, input.receive_time_us - first);
        assert_eq!(v.last_input_receive_time_us, Some(input.receive_time_us));
        assert_eq!(
            (snapshot.settings_revision, snapshot.settings_fingerprint),
            (input.source_revision, input.source_fingerprint)
        );
        assert_eq!(
            (liq.settings_revision, liq.settings_fingerprint),
            (input.source_revision, input.source_fingerprint)
        );
        let last = liq.latest.unwrap();
        assert_eq!(last.details.instrument.as_str(), input.symbol.as_str());
        assert_eq!(
            last.details.side,
            match input.side {
                LiquidationSide::Buy => Side::Buy,
                LiquidationSide::Sell => Side::Sell,
            }
        );
        assert_eq!(input.status, LiquidationStatus::PartiallyFilled);
        assert_eq!(last.details.status, Status::PartiallyFilled);
        assert_eq!(input.quantity_unit, LiquidationQuantityUnit::BaseAsset);
        assert_eq!(last.details.quantity_unit, Unit::BaseAsset);
        assert!(input.payload_identity_missing);
        assert_eq!(
            last.limitations,
            v2_market_observation::LimitationSet::from_codes([
                LimitationCode::PartialProviderCoverage,
                LimitationCode::PayloadIdentityMissing,
            ])
        );
        assert_eq!([v.sides[0].side, v.sides[1].side], [Side::Buy, Side::Sell]);
        assert_eq!(
            (
                last.sample.event_time_us,
                last.sample.receive_time_us,
                last.sample.provider_sequence
            ),
            (input.event_time_us, input.receive_time_us, 0)
        );
        assert_eq!(
            (
                last.details.order_price,
                last.details.average_price,
                last.details.original_quantity,
                last.details.last_filled_quantity,
                last.details.filled_quantity,
                last.details.trade_time_us
            ),
            (100.0, 98.5, 3.0, 0.25, 1.0, input.trade_time_us)
        );
        let source = v.source.unwrap();
        assert_eq!(last.sample.source, source);
        assert_eq!(
            (source.venue, source.market_family, source.route),
            (
                VenueId::Binance,
                MarketFamily::UsdM,
                SourceRoute::ForcedLiquidation
            )
        );
        assert_eq!(source.pair.as_str(), "BTCUSDT");
        assert_eq!(source.provenance, IdentityProvenance::RouteConfigured);
        assert_eq!(
            (
                source.source_generation,
                source.settings_revision,
                source.settings_fingerprint
            ),
            (3, input.source_revision, input.source_fingerprint)
        );
        assert!(
            v.limitations
                .contains(LimitationCode::PartialProviderCoverage)
        );
        assert!(
            v.limitations
                .contains(LimitationCode::PayloadIdentityMissing)
        );
        assert_eq!(
            v.limitations.contains(LimitationCode::ReducerCapacityLoss),
            capacity_lost
        );
        assert!(!v.limitations.contains(LimitationCode::AdmissionLoss));
        assert_eq!(
            v.availability,
            if capacity_lost {
                ObservationAvailability::Unavailable
            } else {
                ObservationAvailability::Partial
            }
        );
        for (index, side) in v.sides.iter().enumerate() {
            let expected_count = if index == 0 {
                count.div_ceil(2) - usize::from(capacity_lost)
            } else {
                count / 2
            };
            assert_eq!(side.samples, expected_count);
            let amount =
                (!capacity_lost && expected_count > 0).then_some(expected_count as f64 * 98.5);
            assert_eq!(side.notional, amount);
            let rate = amount.and_then(|amount| {
                v2_runtime_core::quote_amount_per_second(amount, v.covered_span_us).ok()
            });
            assert_eq!(side.intensity, rate);
            assert_eq!(
                side.limitations.contains(LimitationCode::ZeroDenominator),
                amount.is_some() && v.covered_span_us == 0
            );
        }
        let family = &snapshot.families[3];
        assert_eq!((family.observed, family.lost), (count as u64, 0));
        assert_eq!(
            (
                family.telemetry.queue_capacity,
                family.telemetry.queue_depth,
                family.telemetry.queue_high_water
            ),
            (128, 0, 1)
        );
        assert_eq!(family.telemetry.fair_service_turns, count as u64);
    }
}

#[test]
fn load_facade_uses_actual_accepted_work_cache_and_final_timer_without_reprocessing() {
    let mut f = ObservationPipeline::liquidation_load_fixture();
    let receipt = f.cleanup_complete.clone();
    let mut first = 0;
    for index in 0..9 {
        let side = if index % 2 == 0 {
            AggressorSide::Buy
        } else {
            AggressorSide::Sell
        };
        let input = f.accepted_for_load(side);
        assert_eq!(f.handoff_for_load(&input), IngressOutcome::Accepted);
        let published = f.process_for_load();
        let Some(LiquidationCompanionDisposition::Available(value)) = input.liquidation else {
            unreachable!()
        };
        if index == 0 {
            first = value.receive_time_us;
        }
        f.verify_for_load(&published, value, index as usize + 1, first);
        assert_eq!(published.families[3].observed, index + 1);
        assert_eq!(
            published.liquidation.unwrap().window.retained_samples as u64,
            index + 1
        );
        assert!(Arc::ptr_eq(&f.settings, &f.state().settings));
    }
    let expired = f.expire_for_load();
    assert_eq!(expired.families[3].observed, 9);
    assert_eq!(expired.liquidation.unwrap().window.retained_samples, 0);
    f.finish_load();
    assert!(receipt.load(Ordering::Acquire));
}

#[test]
fn load_oracle_rejects_corrupted_direct_identity_and_side_keys() {
    let mut f = ObservationPipeline::liquidation_load_fixture();
    let input = f.accepted_for_load(AggressorSide::Buy);
    assert_eq!(f.handoff_for_load(&input), IngressOutcome::Accepted);
    let snapshot = f.process_for_load();
    let Some(LiquidationCompanionDisposition::Available(value)) = input.liquidation else {
        unreachable!()
    };
    for field in 0..7 {
        let mut corrupt = (*snapshot).clone();
        let liq = corrupt.liquidation.as_mut().unwrap();
        let last = liq.latest.as_mut().unwrap();
        match field {
            0 => last.details.instrument = LiquidationInstrument::new("ETHUSDT").unwrap(),
            1 => last.details.side = Side::Sell,
            2 => last.details.status = Status::Canceled,
            3 => last.details.quantity_unit = Unit::Contracts,
            4 => last.limitations = Default::default(),
            5 => liq.window.sides[0].side = Side::Sell,
            6 => liq.window.sides[1].side = Side::Buy,
            _ => unreachable!(),
        }
        let rejected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            f.verify_for_load(&corrupt, value, 1, value.receive_time_us);
        }));
        assert!(
            rejected.is_err(),
            "measurement oracle accepted corrupt identity field {field}"
        );
    }
    f.finish_load();
}

use super::*;
use crate::observation::{
    GlobalAccountRecordContext, LiquidationQualityInputs, LiquidationQualityRead,
    LiquidationRecordContext, TopTraderAccountRecordContext, TopTraderPositionRecordContext,
};
use v2_market_observation::*;

fn row() -> ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::MarkPrice,
        IdentityProvenance::CompatibilityRoute,
        1,
        1,
        1,
    );
    ObservationRecord::from(Observation::new(
        ObservationHeader::new(
            DataClass::ProviderAggregateSample,
            ObservationFamily::ReferencePrice,
            ProviderSampleIdentity::new(source, 1, 90, 100).unwrap(),
            [],
        ),
        ObservationPayload::ReferencePrice {
            mark_price: 100.0,
            index_price: None,
            estimated_settle_price: None,
            funding_rate: None,
            next_funding_time_us: Some(u64::MAX),
        },
    ))
}

#[test]
fn every_positioning_admission_is_an_availability_clock() {
    let mut first = row();
    first.global_account_change = Some(Box::new(GlobalAccountRecordContext {
        application_ordinal: 1,
        admitted_at_us: 200,
    }));
    assert_eq!(
        record_availability(&first),
        (200, "global-account/admission")
    );
    let mut second = row();
    second.top_account_change = Some(Box::new(TopTraderAccountRecordContext {
        application_ordinal: 1,
        admitted_at_us: 300,
    }));
    assert_eq!(record_availability(&second), (300, "top-account/admission"));
    let mut third = row();
    third.top_position_change = Some(Box::new(TopTraderPositionRecordContext {
        application_ordinal: 1,
        admitted_at_us: 400,
    }));
    assert_eq!(record_availability(&third), (400, "top-position/admission"));
    assert_eq!(
        record_availability(&row()),
        (100, ""),
        "scheduled funding is not evidence arrival"
    );
}

#[test]
fn liquidation_result_and_quality_clocks_are_not_hidden_by_refresh() {
    let mut result = liquidation::LiquidationReducer::new(1_000, 8)
        .unwrap()
        .view();
    result.assessed_at_us = 300;
    let mut record = row();
    record.liquidation = Some(Box::new(LiquidationRecordContext {
        ordinal: 1,
        pre_input_assessed_at_us: 100,
        refresh_at_us: 200,
        owner_generation: 1,
        quality: LiquidationQualityInputs {
            read: LiquidationQualityRead::Healthy,
            loss_generation: 0,
            loss_receive_time_us: 0,
            opaque_generation: 0,
            missing_input_at_us: 0,
            invalid_input_at_us: 0,
        },
        result,
    }));
    assert_eq!(record_availability(&record), (300, "liquidation/result"));
    let context = record.liquidation.as_deref_mut().unwrap();
    context.quality.invalid_input_at_us = 400;
    assert_eq!(
        record_availability(&record),
        (400, "liquidation/quality/invalid")
    );
}

use super::*;
use crate::observation::{
    LiquidationQualityInputs, LiquidationQualityRead, LiquidationRecordContext,
};
use v2_market_observation::*;
use v2_runtime_core::{SettingsCandidate, SettingsPort};

pub(super) fn healthy() -> LiquidationQualityInputs {
    LiquidationQualityInputs {
        read: LiquidationQualityRead::Healthy,
        loss_generation: 0,
        loss_receive_time_us: 0,
        opaque_generation: 0,
        missing_input_at_us: 0,
        invalid_input_at_us: 0,
    }
}
pub(super) fn fixture() -> (SharedSettingsSnapshot, Vec<ObservationRecord>) {
    let mut c = SettingsCandidate::minimal("BTCUSDT");
    c.observation_policy.forced_liquidation_bridge = true;
    let s = SettingsPort::new().apply(c).unwrap();
    let window = s.operation_profile().policy.fast_window_us;
    let mut r = LiquidationReducer::new(window, MAX_LIQUIDATION_SAMPLES).unwrap();
    let mut rows = Vec::new();
    for (i, time) in [100_000_000, 100_000_100].into_iter().enumerate() {
        let source = SourceIdentity::new(
            VenueId::Binance,
            MarketFamily::UsdM,
            PairIdentity::new("BTCUSDT").unwrap(),
            SourceRoute::ForcedLiquidation,
            IdentityProvenance::PayloadVerified,
            1,
            s.revision(),
            s.fingerprint(),
        );
        let h = ObservationHeader::new(
            DataClass::DirectMarketEvent,
            ObservationFamily::ForcedLiquidation,
            ProviderSampleIdentity::new(source, 0, time - 1, time).unwrap(),
            [LimitationCode::PartialProviderCoverage],
        );
        let d = LiquidationDetails {
            instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
            side: LiquidationOrderSide::Sell,
            status: LiquidationOrderStatus::Filled,
            quantity_unit: LiquidationQuantityUnit::BaseAsset,
            order_price: 100.0,
            average_price: 98.5,
            original_quantity: 1.0,
            last_filled_quantity: 1.0,
            filled_quantity: 1.0,
            trade_time_us: time - 2,
        };
        let pre = r.view().assessed_at_us;
        r.apply(d, h);
        r.advance(time + 1);
        let ctx = LiquidationRecordContext {
            ordinal: i as u64 + 1,
            pre_input_assessed_at_us: pre,
            refresh_at_us: time + 1,
            owner_generation: 1,
            quality: healthy(),
            result: qualify_liquidation_view(r.view(), &s, LimitationSet::default()),
        };
        rows.push(ObservationRecord::with_liquidation(
            Observation::new(h, ObservationPayload::ForcedLiquidationDetails(d)),
            ctx,
        ));
    }
    (s, rows)
}
pub(super) fn timer(
    previous: &ObservationRecord,
    ordinal: u64,
    now: u64,
    quality: LiquidationQualityInputs,
    result: LiquidationWindowView,
) -> ObservationRecord {
    let old = previous.liquidation.as_ref().unwrap();
    let mut h = previous.observation.header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.provider_sequence = 0;
    h.sample.event_time_us = 0;
    h.sample.receive_time_us = result.assessed_at_us;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    h.sample.source.source_generation = result
        .source
        .map_or(old.owner_generation, |s| s.source_generation);
    h.limitations = LimitationSet::from_codes([
        LimitationCode::PartialProviderCoverage,
        LimitationCode::ProviderNotReported,
    ]);
    ObservationRecord::with_liquidation(
        Observation::new(h, ObservationPayload::LiquidationAssessment { ordinal }),
        LiquidationRecordContext {
            ordinal,
            pre_input_assessed_at_us: old.result.assessed_at_us,
            refresh_at_us: now,
            owner_generation: h.sample.source.source_generation,
            quality,
            result,
        },
    )
}

#[test]
fn reconstructs_exact_side_values_and_sorts_local_ordinals_with_same_full_settings() {
    let (s, mut rows) = fixture();
    let expected = rows[1].liquidation.as_ref().unwrap().result;
    let owner = LiquidationReplay::new(&s).unwrap();
    assert!(std::sync::Arc::ptr_eq(&owner.settings, &s));
    rows.reverse();
    assert_eq!(
        replay_liquidation_records(&rows, &s).unwrap(),
        Some(expected)
    );
}
#[test]
fn rejects_forged_finite_amount_without_treating_saved_totals_as_authority() {
    let (s, mut rows) = fixture();
    rows[1].liquidation.as_mut().unwrap().result.sides[1].notional = Some(200.0);
    let e = replay_liquidation_records(&rows, &s).unwrap_err();
    assert!(
        e.first_divergent_input
            .contains("2/result.sides[1].notional"),
        "{e:?}"
    );
}
#[test]
fn missing_prefix_gap_foreign_settings_and_missing_context_are_explicit() {
    let (s, rows) = fixture();
    assert!(replay_liquidation_records(&rows[1..], &s).is_err());
    let mut gap = rows.clone();
    gap[1].liquidation.as_mut().unwrap().ordinal = 3;
    assert!(replay_liquidation_records(&gap, &s).is_err());
    let mut c = s.candidate().clone();
    c.leverage = 2.0;
    let other = SettingsPort::new().apply(c).unwrap();
    assert!(replay_liquidation_records(&rows, &other).is_err());
    let mut missing = rows;
    missing[0].liquidation = None;
    assert!(replay_liquidation_records(&missing, &s).is_err());
}
#[test]
fn legacy_raw_remains_readable_without_inventing_derived_authority() {
    let (s, mut rows) = fixture();
    for row in &mut rows {
        row.liquidation = None;
    }
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), None);
}

#[test]
fn exact_bits_distinguish_negative_zero_and_divergence_is_terminal() {
    let (s, mut rows) = fixture();
    let row = &mut rows[0];
    let ObservationPayload::ForcedLiquidationDetails(mut d) = row.observation.payload else {
        unreachable!()
    };
    d.filled_quantity = 0.0;
    d.last_filled_quantity = 0.0;
    row.observation.payload = ObservationPayload::ForcedLiquidationDetails(d);
    let ctx = row.liquidation.as_mut().unwrap();
    let mut r = LiquidationReducer::new(ctx.result.window_us, MAX_LIQUIDATION_SAMPLES).unwrap();
    r.apply(d, row.observation.header);
    r.advance(ctx.refresh_at_us);
    ctx.result = qualify_liquidation_view(r.view(), &s, LimitationSet::default());
    let good = row.clone();
    let mut owner = LiquidationReplay::new(&s).unwrap();
    assert!(owner.apply(&good).is_ok());
    row.liquidation.as_mut().unwrap().result.sides[1].notional = Some(-0.0);
    let mut owner = LiquidationReplay::new(&s).unwrap();
    let error = owner.apply(row).unwrap_err();
    assert!(
        error
            .first_divergent_input
            .ends_with("result.sides[1].notional")
    );
    assert!(owner.apply(&good).unwrap_err().reason.contains("terminal"));
}

#[test]
fn duplicates_and_forged_pre_input_clock_are_not_repaired_from_saved_results() {
    let (s, rows) = fixture();
    assert!(replay_liquidation_records(&[rows[0].clone(), rows[0].clone()], &s).is_err());
    let mut clock = rows.clone();
    clock[1]
        .liquidation
        .as_mut()
        .unwrap()
        .pre_input_assessed_at_us = 0;
    assert!(replay_liquidation_records(&clock, &s).is_err());
}

#[test]
fn same_time_arrivals_use_settings_capacity_and_preserve_capacity_loss() {
    let (original, rows) = fixture();
    let mut c = original.candidate().clone();
    c.observation_policy.liquidation_queue_capacity = 1;
    let s = SettingsPort::new().apply(c).unwrap();
    let mut h = rows[0].observation.header;
    h.sample.source.settings_revision = s.revision();
    h.sample.source.settings_fingerprint = s.fingerprint();
    let ObservationPayload::ForcedLiquidationDetails(d) = rows[0].observation.payload else {
        unreachable!()
    };
    let mut r = LiquidationReducer::new(s.operation_profile().policy.fast_window_us, 256).unwrap();
    let mut owner = LiquidationReplay::new(&s).unwrap();
    for ordinal in 1..=257 {
        let pre = r.view().assessed_at_us;
        r.apply(d, h);
        r.advance(h.sample.receive_time_us + 1);
        let expected = qualify_liquidation_view(r.view(), &s, LimitationSet::default());
        let ctx = LiquidationRecordContext {
            ordinal,
            pre_input_assessed_at_us: pre,
            refresh_at_us: expected.assessed_at_us,
            owner_generation: 1,
            quality: healthy(),
            result: expected,
        };
        let row = ObservationRecord::with_liquidation(
            Observation::new(h, ObservationPayload::ForcedLiquidationDetails(d)),
            ctx,
        );
        assert_eq!(owner.apply(&row).unwrap(), expected);
    }
    assert_eq!(owner.latest.retained_samples, 256);
    assert!(
        owner
            .latest
            .limitations
            .contains(LimitationCode::ReducerCapacityLoss)
    );
    assert_eq!(owner.latest.sides[1].notional, None);
}

#[test]
fn missing_assessment_context_cannot_enter_the_legacy_shortcut() {
    let (s, rows) = fixture();
    let ctx = rows[0].liquidation.as_ref().unwrap();
    let mut marker = timer(&rows[0], 1, ctx.refresh_at_us, healthy(), ctx.result);
    marker.liquidation = None;
    assert!(replay_liquidation_records(&[marker], &s).is_err());
}

#[test]
fn pre_input_assessment_preserves_expired_input_and_watermark_behavior() {
    let (s, mut rows) = fixture();
    let mut r = LiquidationReducer::new(
        s.operation_profile().policy.fast_window_us,
        MAX_LIQUIDATION_SAMPLES,
    )
    .unwrap();
    for row in &rows {
        let ObservationPayload::ForcedLiquidationDetails(d) = row.observation.payload else {
            unreachable!()
        };
        r.apply(d, row.observation.header);
        r.advance(row.liquidation.as_ref().unwrap().refresh_at_us);
    }
    let mut late = rows[1].clone();
    let ctx = late.liquidation.as_mut().unwrap();
    ctx.ordinal = 3;
    ctx.pre_input_assessed_at_us =
        late.observation.header.sample.receive_time_us + ctx.result.window_us;
    ctx.refresh_at_us = ctx.pre_input_assessed_at_us + 1;
    r.advance(ctx.pre_input_assessed_at_us);
    let ObservationPayload::ForcedLiquidationDetails(d) = late.observation.payload else {
        unreachable!()
    };
    assert_eq!(
        r.apply(d, late.observation.header),
        LiquidationApplyOutcome::RejectedExpired
    );
    r.advance(ctx.refresh_at_us);
    ctx.result = qualify_liquidation_view(r.view(), &s, LimitationSet::default());
    let expected = ctx.result;
    rows.push(late);
    assert_eq!(
        replay_liquidation_records(&rows, &s).unwrap(),
        Some(expected)
    );
}

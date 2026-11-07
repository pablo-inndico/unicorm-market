use super::{LiquidationQualityInputs, LiquidationQualityRead, LiquidationRecordContext};
use crate::observation::{ObservationRecord, decode_segment, encode_segment};
use v2_market_observation::{liquidation::*, *};
fn raw(rich: bool) -> ObservationRecord {
    let source = SourceIdentity::new(
        VenueId::Binance,
        MarketFamily::UsdM,
        PairIdentity::new("BTCUSDT").unwrap(),
        SourceRoute::ForcedLiquidation,
        if rich {
            IdentityProvenance::PayloadVerified
        } else {
            IdentityProvenance::CompatibilityRoute
        },
        1,
        7,
        70,
    );
    let header = ObservationHeader::new(
        DataClass::DirectMarketEvent,
        ObservationFamily::ForcedLiquidation,
        ProviderSampleIdentity::new(source, if rich { 0 } else { 1999 }, 1999, 2001).unwrap(),
        [LimitationCode::PartialProviderCoverage],
    );
    let payload = if rich {
        ObservationPayload::ForcedLiquidationDetails(LiquidationDetails {
            instrument: LiquidationInstrument::new("BTCUSDT").unwrap(),
            side: LiquidationOrderSide::Sell,
            status: LiquidationOrderStatus::PartiallyFilled,
            quantity_unit: LiquidationQuantityUnit::BaseAsset,
            order_price: 100.0,
            average_price: 98.5,
            original_quantity: 3.0,
            last_filled_quantity: 0.25,
            filled_quantity: 1.0,
            trade_time_us: 1998,
        })
    } else {
        ObservationPayload::ForcedLiquidation {
            side: TradeSide::Sell,
            price: 100.0,
            original_quantity: 3.0,
            filled_quantity: 1.0,
            partial_coverage: true,
        }
    };
    Observation::new(header, payload).into()
}
#[test]
fn old_liquidation_frames_characterization() {
    for rich in [false, true] {
        let row = raw(rich);
        let bytes = encode_segment(&[row.clone()]).unwrap();
        let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let expected = if rich {
            "56324f4253303031880000000100000001000400010002000600020007425443555344540100000000000000070000000000000046000000000000000000000000000000cf07000000000000d1070000000000000102000c01020201074254435553445400000000000059400000000000a058400000000000000840000000000000d03f000000000000f03fce07000000000000"
        } else {
            "56324f425330303166000000010000000100040001000200060003000742544355534454010000000000000007000000000000004600000000000000cf07000000000000cf07000000000000d107000000000000010200040200000000000059400000000000000840000000000000f03f01"
        };
        assert_eq!(hex, expected, "pre-change actual writer bytes");
        println!("OLD_LIQUIDATION rich={rich} bytes={}", bytes.len());
        assert_eq!(decode_segment(&bytes).unwrap(), vec![row]);
    }
    println!(
        "OLD_LAYOUT payload={} observation={} record={} recorder_message={}",
        std::mem::size_of::<ObservationPayload>(),
        std::mem::size_of::<TypedObservation>(),
        std::mem::size_of::<ObservationRecord>(),
        std::mem::size_of::<crate::observation::RecorderMessage>()
    );
}

pub(super) fn context() -> LiquidationRecordContext {
    let row = raw(true);
    let ObservationPayload::ForcedLiquidationDetails(details) = row.observation.payload else {
        unreachable!()
    };
    let mut r = LiquidationReducer::new(10_000_000, 4).unwrap();
    r.apply(details, row.observation.header);
    LiquidationRecordContext {
        ordinal: 1,
        pre_input_assessed_at_us: 0,
        refresh_at_us: 2001,
        owner_generation: 1,
        quality: LiquidationQualityInputs {
            read: LiquidationQualityRead::Healthy,
            loss_generation: 0,
            loss_receive_time_us: 0,
            opaque_generation: 0,
            missing_input_at_us: 0,
            invalid_input_at_us: 0,
        },
        result: r.view(),
    }
}
pub(super) fn marker(ctx: LiquidationRecordContext) -> ObservationRecord {
    let mut h = raw(true).observation.header;
    h.data_class = DataClass::QualityMetadata;
    h.sample.source.provenance = IdentityProvenance::RouteConfigured;
    h.sample.source.source_generation = ctx.owner_generation;
    h.sample.provider_sequence = 0;
    h.sample.event_time_us = 0;
    h.sample.receive_time_us = ctx.result.assessed_at_us;
    h.limitations = LimitationSet::from_codes([
        LimitationCode::PartialProviderCoverage,
        LimitationCode::ProviderNotReported,
    ]);
    ObservationRecord::with_liquidation(
        Observation::new(
            h,
            ObservationPayload::LiquidationAssessment {
                ordinal: ctx.ordinal,
            },
        ),
        ctx,
    )
}
#[test]
fn source_context_roundtrips_side_values_duration_formula_and_identity() {
    let ctx = context();
    let row = ObservationRecord::with_liquidation(raw(true).observation, ctx);
    let bytes = encode_segment(&[row.clone()]).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), vec![row]);
    assert!(bytes.windows(2).any(|v| v == b"L1"));
    assert_eq!(ctx.result.sides[1].notional, Some(98.5));
    println!(
        "LIQUIDATION_CONTEXT_LAYOUT context={} rich_segment_bytes={}",
        std::mem::size_of::<LiquidationRecordContext>(),
        bytes.len()
    );
    let row = marker(ctx);
    assert_eq!(
        decode_segment(&encode_segment(&[row.clone()]).unwrap()).unwrap(),
        vec![row]
    );
}
#[test]
fn assessment_cannot_exist_without_context_or_masquerade_as_market_activity() {
    let mut row = marker(context());
    row.liquidation = None;
    assert!(encode_segment(&[row]).is_err());
    let mut row = marker(context());
    row.observation.header.sample.event_time_us = 1;
    assert!(encode_segment(&[row]).is_err());
}
#[test]
fn queued_old_raw_generation_can_coexist_with_retired_derived_generation() {
    let mut ctx = context();
    ctx.owner_generation = 2;
    ctx.quality.loss_generation = 2;
    ctx.quality.loss_receive_time_us = 2000;
    let mut r = LiquidationReducer::new(ctx.result.window_us, 4).unwrap();
    r.advance(2001);
    ctx.result = r.view();
    ctx.result.availability = ObservationAvailability::Unavailable;
    ctx.result.limitations.insert(LimitationCode::AdmissionLoss);
    for side in &mut ctx.result.sides {
        side.limitations.insert(LimitationCode::AdmissionLoss);
    }
    let row = ObservationRecord::with_liquidation(raw(true).observation, ctx);
    assert_eq!(row.observation.header.sample.source.source_generation, 1);
    let bytes = encode_segment(&[row.clone()]).unwrap();
    assert_eq!(decode_segment(&bytes).unwrap(), vec![row]);
    let mut queued = ObservationRecord::with_liquidation(raw(true).observation, ctx);
    queued.observation.header.sample.receive_time_us = ctx.refresh_at_us + 1;
    assert!(
        encode_segment(&[queued]).is_ok(),
        "retired raw is not a metric input"
    );
    let row = marker(ctx);
    assert_eq!(
        decode_segment(&encode_segment(&[row.clone()]).unwrap()).unwrap(),
        vec![row]
    );
}
#[test]
fn malformed_contexts_refuse_counts_times_partialness_units_source_and_hidden_values() {
    for change in 0..14 {
        let mut ctx = context();
        match change {
            0 => ctx.ordinal = 0,
            1 => ctx.refresh_at_us = 0,
            2 => ctx.result.covered_span_us = 1,
            3 => ctx.result.retained_samples = 2,
            4 => ctx.result.sides[0].notional = Some(1.0),
            5 => ctx.result.sides[1].notional = Some(f64::NAN),
            6 => ctx.result.limitations = LimitationSet::default(),
            7 => ctx.result.sides[1].limitations = LimitationSet::default(),
            8 => ctx.result.formula_version = 2,
            9 => ctx.result.source.as_mut().unwrap().settings_revision = 9,
            10 => ctx.result.source.as_mut().unwrap().pair = PairIdentity::new("ETHUSDT").unwrap(),
            11 => ctx.result.sides[1].side = LiquidationOrderSide::Buy,
            12 => ctx.quality.read = LiquidationQualityRead::Poisoned,
            _ => ctx.result.sides[1].limitations = LimitationSet::from_bits(1 << 63),
        }
        assert!(
            encode_segment(&[ObservationRecord::with_liquidation(
                raw(true).observation,
                ctx
            )])
            .is_err(),
            "mutation{change}"
        );
    }
}
#[test]
fn context_truncation_unknown_schema_and_unit_are_rejected() {
    let bytes = encode_segment(&[marker(context())]).unwrap();
    let start = bytes.windows(2).rposition(|v| v == b"L1").unwrap();
    for n in start + 1..bytes.len() {
        assert!(decode_segment(&bytes[..n]).is_err(), "truncated{n}");
    }
    let mut bad = bytes.clone();
    bad[start + 6] = 2;
    assert!(decode_segment(&bad).is_err());
    let mut bad = bytes;
    let unit = bad.windows(5).position(|v| v == b"quote").unwrap();
    bad[unit] = b'x';
    assert!(decode_segment(&bad).is_err());
}

#[test]
fn marker_cannot_claim_provider_generation_zero_with_populated_state() {
    let mut ctx = context();
    ctx.owner_generation = 0;
    ctx.result.source.as_mut().unwrap().source_generation = 0;
    assert!(encode_segment(&[marker(ctx)]).is_err());
}
#[test]
fn common_loss_quality_cannot_keep_partial_numeric_authority() {
    let mut ctx = context();
    ctx.result.limitations.insert(LimitationCode::AdmissionLoss);
    assert!(
        encode_segment(&[ObservationRecord::with_liquidation(
            raw(true).observation,
            ctx
        )])
        .is_err()
    );
}
#[test]
fn encoder_refuses_unknown_header_limitations_instead_of_writing_unreadable_bytes() {
    let mut row = ObservationRecord::with_liquidation(raw(true).observation, context());
    row.observation.header.limitations = LimitationSet::from_bits((1 << 1) | (1 << 63));
    assert!(encode_segment(&[row]).is_err());
}

#[test]
fn readable_context_does_not_become_semantic_authority_without_full_settings() {
    let rows = decode_segment(&encode_segment(&[marker(context())]).unwrap()).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(
        super::without_settings(&rows)
            .unwrap_err()
            .contains("full Settings")
    );
    assert!(super::without_settings(&[raw(false), raw(true)]).is_ok());
}

#[test]
fn side_quality_cannot_omit_a_common_limitation() {
    let mut ctx = context();
    ctx.result
        .limitations
        .insert(LimitationCode::PayloadIdentityMissing);
    assert!(encode_segment(&[marker(ctx)]).is_err());
}

#[test]
fn populated_window_requires_a_bound_source_and_input_time() {
    let mut ctx = context();
    ctx.result.source = None;
    ctx.result.last_input_receive_time_us = None;
    assert!(encode_segment(&[marker(ctx)]).is_err());
}

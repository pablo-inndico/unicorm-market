use super::{spec::*, *};
use v2_market_observation::*;

#[test]
fn busy_is_transient_and_cannot_erase_a_known_loss() {
    let (s, mut rows) = fixture();
    let mut view = rows[1].liquidation.as_ref().unwrap().result;
    view.assessed_at_us += 1;
    view = qualify_liquidation_view(
        view,
        &s,
        LimitationSet::from_codes([LimitationCode::SourceSaturated]),
    );
    let mut q = healthy();
    q.read = crate::LiquidationQualityRead::Contended;
    rows.push(timer(&rows[1], 3, view.assessed_at_us, q, view));
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(view));
    let normal = rows[1].liquidation.as_ref().unwrap().result;
    let mut fresh = normal;
    fresh.assessed_at_us = view.assessed_at_us + 1;
    let recovery = timer(&rows[2], 4, fresh.assessed_at_us, healthy(), fresh);
    rows.push(recovery);
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(fresh));
}

#[test]
fn ordinary_same_generation_cannot_forge_a_policy_window() {
    let (s, mut rows) = fixture();
    rows[0].liquidation.as_mut().unwrap().result.window_us += 1;
    assert!(replay_liquidation_records(&rows, &s).is_err());
}

#[test]
fn retired_raw_repeats_cached_quality_and_can_have_newer_receive_time() {
    let (s, mut rows) = fixture();
    let last = rows[1].liquidation.as_ref().unwrap();
    let now = last.result.assessed_at_us + 1;
    let mut reducer = LiquidationReducer::new(last.result.window_us, 4).unwrap();
    reducer.advance(now);
    let view = qualify_liquidation_view(
        reducer.view(),
        &s,
        LimitationSet::from_codes([LimitationCode::AdmissionLoss]),
    );
    let mut quality = healthy();
    quality.loss_generation = 2;
    quality.loss_receive_time_us = now;
    let mut retired = timer(&rows[1], 3, now, quality, view);
    retired.observation.header.sample.source.source_generation = 2;
    retired.liquidation.as_mut().unwrap().owner_generation = 2;
    let mut queued = rows[1].clone();
    queued.observation.header.sample.receive_time_us = now + 100;
    queued.liquidation = retired.liquidation.clone();
    let ctx = queued.liquidation.as_mut().unwrap();
    ctx.ordinal = 4;
    ctx.pre_input_assessed_at_us = now;
    rows.push(retired);
    rows.push(queued);
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(view));
    rows[3].liquidation.as_mut().unwrap().quality = healthy();
    assert!(
        replay_liquidation_records(&rows, &s).is_err(),
        "retired raw cannot sample new quality"
    );
}

#[test]
fn generation_reset_can_legitimately_lower_final_assessment() {
    let (s, mut rows) = fixture();
    let mut next = rows[1].clone();
    let pre = next.liquidation.as_ref().unwrap().result.assessed_at_us;
    let mut h = next.observation.header;
    h.sample.source.source_generation = 2;
    h.sample.receive_time_us = 90_000_000;
    h.sample.event_time_us = 89_999_999;
    let ObservationPayload::ForcedLiquidationDetails(mut d) = next.observation.payload else {
        unreachable!()
    };
    d.trade_time_us = 89_999_998;
    next.observation = Observation::new(h, ObservationPayload::ForcedLiquidationDetails(d));
    let ctx = next.liquidation.as_mut().unwrap();
    ctx.ordinal = 3;
    ctx.pre_input_assessed_at_us = pre;
    ctx.owner_generation = 2;
    ctx.refresh_at_us = 90_000_001;
    let mut r = LiquidationReducer::new(ctx.result.window_us, MAX_LIQUIDATION_SAMPLES).unwrap();
    r.apply(d, h);
    r.advance(ctx.refresh_at_us);
    ctx.result = qualify_liquidation_view(r.view(), &s, LimitationSet::default());
    let expected = ctx.result;
    rows.push(next);
    assert_eq!(
        replay_liquidation_records(&rows, &s).unwrap(),
        Some(expected)
    );
}

#[test]
fn poison_survives_busy_and_never_heals_to_healthy_authority() {
    let (s, mut rows) = fixture();
    let mut base = rows[1].liquidation.as_ref().unwrap().result;
    let mut q = healthy();
    q.read = crate::LiquidationQualityRead::Poisoned;
    base.assessed_at_us += 1;
    let poisoned = qualify_liquidation_view(
        base,
        &s,
        LimitationSet::from_codes([LimitationCode::SourceUnavailable]),
    );
    rows.push(timer(&rows[1], 3, base.assessed_at_us, q, poisoned));
    base.assessed_at_us += 1;
    q.read = crate::LiquidationQualityRead::Contended;
    let busy = qualify_liquidation_view(
        base,
        &s,
        LimitationSet::from_codes([LimitationCode::SourceSaturated]),
    );
    rows.push(timer(&rows[2], 4, base.assessed_at_us, q, busy));
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(busy));
    base.assessed_at_us += 1;
    rows.push(timer(&rows[3], 5, base.assessed_at_us, healthy(), base));
    assert!(
        replay_liquidation_records(&rows, &s).is_err(),
        "Busy did not heal poison"
    );
}

#[test]
fn healthy_loss_high_water_cannot_regress_even_if_saved_numbers_stay_suppressed() {
    let (s, mut rows) = fixture();
    let mut base = rows[1].liquidation.as_ref().unwrap().result;
    base.assessed_at_us += 1;
    let mut q = healthy();
    q.loss_generation = 1;
    q.loss_receive_time_us = base.assessed_at_us;
    let lost = qualify_liquidation_view(
        base,
        &s,
        LimitationSet::from_codes([LimitationCode::AdmissionLoss]),
    );
    rows.push(timer(&rows[1], 3, base.assessed_at_us, q, lost));
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(lost));
    q.loss_receive_time_us -= 1;
    let mut still_lost = lost;
    still_lost.assessed_at_us += 1;
    rows.push(timer(&rows[2], 4, still_lost.assessed_at_us, q, still_lost));
    assert!(
        replay_liquidation_records(&rows, &s).is_err(),
        "saved suppression cannot excuse tracker regression"
    );
}

#[test]
fn future_loss_is_invalid_quality_without_advancing_the_trusted_clock() {
    let (s, mut rows) = fixture();
    let mut base = rows[1].liquidation.as_ref().unwrap().result;
    base.assessed_at_us += 1;
    let mut q = healthy();
    q.loss_generation = 1;
    q.loss_receive_time_us = base.assessed_at_us + 100;
    let view = qualify_liquidation_view(
        base,
        &s,
        LimitationSet::from_codes([LimitationCode::InvalidProviderValue]),
    );
    rows.push(timer(&rows[1], 3, base.assessed_at_us, q, view));
    let result = replay_liquidation_records(&rows, &s).unwrap().unwrap();
    assert_eq!(result, view);
    assert!(result.assessed_at_us < q.loss_receive_time_us);
}

#[test]
fn loss_expires_at_window_equality_with_a_fresh_surviving_fact() {
    let (s, mut rows) = fixture();
    let mut next = rows[1].clone();
    let ctx = next.liquidation.as_mut().unwrap();
    let mut q = healthy();
    q.loss_generation = 1;
    q.loss_receive_time_us = ctx.refresh_at_us + 100;
    let now = q.loss_receive_time_us + ctx.result.window_us - 1;
    ctx.ordinal = 3;
    ctx.pre_input_assessed_at_us = ctx.result.assessed_at_us;
    ctx.refresh_at_us = now;
    ctx.quality = q;
    let h = &mut next.observation.header;
    h.sample.receive_time_us = now;
    h.sample.event_time_us = now - 1;
    let ObservationPayload::ForcedLiquidationDetails(mut d) = next.observation.payload else {
        unreachable!()
    };
    d.trade_time_us = now - 2;
    next.observation.payload = ObservationPayload::ForcedLiquidationDetails(d);
    let mut r = LiquidationReducer::new(ctx.result.window_us, MAX_LIQUIDATION_SAMPLES).unwrap();
    r.apply(d, *h);
    r.advance(now);
    r.record_loss(h.sample.source, q.loss_receive_time_us);
    ctx.result = qualify_liquidation_view(r.view(), &s, LimitationSet::default());
    let lost = ctx.result;
    rows.push(next);
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(lost));
    r.advance(now + 1);
    let fresh = qualify_liquidation_view(r.view(), &s, LimitationSet::default());
    rows.push(timer(&rows[2], 4, now + 1, q, fresh));
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(fresh));
    assert_eq!(fresh.sides[1].notional, Some(98.5));
}

#[test]
fn opaque_tracker_history_survives_busy_and_cannot_be_erased_by_healthy() {
    let (s, mut rows) = fixture();
    let mut base = rows[1].liquidation.as_ref().unwrap().result;
    base.assessed_at_us += 1;
    let mut q = healthy();
    q.opaque_generation = 1;
    let lost = qualify_liquidation_view(
        base,
        &s,
        LimitationSet::from_codes([
            LimitationCode::AdmissionLoss,
            LimitationCode::SourceSaturated,
        ]),
    );
    rows.push(timer(&rows[1], 3, base.assessed_at_us, q, lost));
    base.assessed_at_us += 1;
    q = healthy();
    q.read = crate::LiquidationQualityRead::Contended;
    let busy = qualify_liquidation_view(
        base,
        &s,
        LimitationSet::from_codes([LimitationCode::SourceSaturated]),
    );
    rows.push(timer(&rows[2], 4, base.assessed_at_us, q, busy));
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(busy));
    base.assessed_at_us += 1;
    rows.push(timer(&rows[3], 5, base.assessed_at_us, healthy(), base));
    assert!(replay_liquidation_records(&rows, &s).is_err());
}

#[test]
fn legacy_missing_average_quality_must_survive_until_its_window_expires() {
    let (s, mut rows) = fixture();
    rows.truncate(1);
    let row = &mut rows[0];
    let received = row.observation.header.sample.receive_time_us;
    row.observation.payload = ObservationPayload::ForcedLiquidation {
        side: TradeSide::Sell,
        price: 100.0,
        original_quantity: 1.0,
        filled_quantity: 1.0,
        partial_coverage: true,
    };
    let ctx = row.liquidation.as_mut().unwrap();
    ctx.quality.missing_input_at_us = received;
    let mut r = LiquidationReducer::new(ctx.result.window_us, MAX_LIQUIDATION_SAMPLES).unwrap();
    r.advance(ctx.refresh_at_us);
    ctx.result = qualify_liquidation_view(
        r.view(),
        &s,
        LimitationSet::from_codes([LimitationCode::UnsupportedRoute]),
    );
    let lost = ctx.result;
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(lost));
    r.advance(lost.assessed_at_us + 1);
    let false_ready = r.view();
    let forged = timer(
        &rows[0],
        2,
        false_ready.assessed_at_us,
        healthy(),
        false_ready,
    );
    assert!(replay_liquidation_records(&[rows[0].clone(), forged], &s).is_err());
    r.advance(received + lost.window_us);
    let fresh = r.view();
    rows.push(timer(&rows[0], 2, fresh.assessed_at_us, healthy(), fresh));
    assert_eq!(replay_liquidation_records(&rows, &s).unwrap(), Some(fresh));
}

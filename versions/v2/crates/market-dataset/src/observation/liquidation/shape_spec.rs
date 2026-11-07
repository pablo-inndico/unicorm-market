use super::spec::{context, marker};
use crate::observation::{decode_segment, encode_segment};
use v2_market_observation::{LimitationCode as L, ObservationAvailability as A, liquidation::*};

#[test]
fn side_loss_refuses_encoding_and_mutated_wire_without_suppressing_rate_only_overflow() {
    let ctx = context();
    let mut bytes = encode_segment(&[marker(ctx)]).unwrap();
    let start = bytes.len() - 8;
    let bits = u64::from_le_bytes(bytes[start..].try_into().unwrap());
    bytes[start..].copy_from_slice(&(bits | (1 << (L::AdmissionLoss.code() - 1))).to_le_bytes());
    assert!(
        decode_segment(&bytes).is_err(),
        "side loss must revoke numeric authority"
    );
    let mut bad = ctx;
    bad.result.sides[1].limitations.insert(L::AdmissionLoss);
    assert!(encode_segment(&[marker(bad)]).is_err());
    let mut overflow = ctx;
    overflow.result.sides[1]
        .limitations
        .insert(L::ArithmeticOverflow);
    assert!(overflow.result.sides[1].notional.is_some());
    assert!(overflow.result.sides[1].intensity.is_none());
    let bytes = encode_segment(&[marker(overflow)]).unwrap();
    assert!(
        decode_segment(&bytes).is_ok(),
        "valid notional survives rate-only overflow"
    );
}

#[test]
fn cold_stale_refuses_encoding_and_mutated_wire_but_bound_empty_stale_roundtrips() {
    let mut cold = context();
    let mut reducer = LiquidationReducer::new(cold.result.window_us, 4).unwrap();
    reducer.advance(cold.refresh_at_us);
    cold.result = reducer.view();
    cold.owner_generation = 0;
    let mut bytes = encode_segment(&[marker(cold)]).unwrap();
    // Two fixed 31-byte side records follow common limitation bits and availability.
    let availability = bytes.len() - 2 * 31 - 8 - 1;
    assert_eq!(bytes[availability], A::Warming.code());
    bytes[availability] = A::Stale.code();
    assert!(
        decode_segment(&bytes).is_err(),
        "a never-bound window cannot be stale"
    );
    cold.result.availability = A::Stale;
    assert!(encode_segment(&[marker(cold)]).is_err());
    cold.result.availability = A::Unavailable;
    assert!(
        encode_segment(&[marker(cold)]).is_err(),
        "unavailability needs a cause"
    );
    let mut bound = context();
    bound.refresh_at_us += bound.result.window_us;
    bound.result.assessed_at_us = bound.refresh_at_us;
    bound.result.availability = A::Stale;
    bound.result.retained_samples = 0;
    bound.result.first_receive_time_us = None;
    bound.result.last_receive_time_us = None;
    for side in &mut bound.result.sides {
        side.samples = 0;
        side.notional = None;
        side.intensity = None;
    }
    let row = marker(bound);
    assert_eq!(
        decode_segment(&encode_segment(&[row.clone()]).unwrap()).unwrap(),
        vec![row]
    );
}

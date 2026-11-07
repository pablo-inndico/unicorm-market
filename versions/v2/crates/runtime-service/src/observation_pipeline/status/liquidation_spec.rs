use super::*;
use v2_market_observation::liquidation::{LiquidationObservationSnapshot, LiquidationReducer};

fn cold(assessment: u64, publication: u64) -> ObservationSnapshot {
    let mut reducer = LiquidationReducer::new(1_000_000, 4).unwrap();
    reducer.advance(assessment);
    let mut snapshot = ObservationSnapshot::empty(1, 2, publication);
    snapshot.liquidation = Some(LiquidationObservationSnapshot {
        schema_version: 1,
        settings_revision: 1,
        settings_fingerprint: 2,
        owner_generation: 0,
        latest: None,
        window: reducer.view(),
    });
    snapshot
}

fn payload(frame: &str) -> String {
    let hexadecimal = frame.split(':').nth(2).unwrap();
    let bytes = hexadecimal
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect::<Vec<_>>();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn optional_cold_section_preserves_partialness_absence_and_canonical_units() {
    let frame = encode_operator_appendix(&cold(0, 3), None, 4096).unwrap();
    let text = payload(&frame);
    let fields = text
        .split(';')
        .nth(1)
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    assert_eq!(fields.len(), 56);
    assert_eq!(fields[0], "liq1");
    assert_eq!(fields[7], "received_snapshot_span");
    assert_eq!((&fields[8], &fields[9]), (&"quote", &"quote_per_second"));
    assert_eq!((&fields[12], &fields[13], &fields[14]), (&"-", &"-", &"-"));
    assert_eq!((&fields[28], &fields[33]), (&"1", &"2"));
    assert_eq!((&fields[30], &fields[31]), (&"-", &"-"));
    assert_eq!((&fields[35], &fields[36]), (&"-", &"-"));
    assert_eq!(&fields[53..56], &["-", "-", "-"]);
    assert_eq!(fields[18], fields[32]);
    assert_eq!(fields[18], fields[37]);
}

#[test]
fn clock_inversion_is_explicit_missing_age_while_equality_is_a_real_zero() {
    for (publication, expected) in [(9, "-"), (10, "0"), (11, "1")] {
        let frame = encode_operator_appendix(&cold(10, publication), None, 4096).unwrap();
        let text = payload(&frame);
        assert_eq!(
            text.split(';').nth(1).unwrap().split(',').nth(55),
            Some(expected)
        );
    }
}

#[test]
fn absent_extension_keeps_old_bytes_and_exact_payload_budget_remains_enforced() {
    let old = ObservationSnapshot::empty(1, 2, 3);
    assert_eq!(
        encode_operator_appendix(&old, None, 9).as_deref(),
        Some("obs1:9:312c312c312c322c33")
    );
    let current = cold(1, 3);
    let frame = encode_operator_appendix(&current, None, 4096).unwrap();
    let length: usize = frame.split(':').nth(1).unwrap().parse().unwrap();
    assert_eq!(
        encode_operator_appendix(&current, None, length),
        Some(frame)
    );
    assert!(encode_operator_appendix(&current, None, length - 1).is_none());
}

#[test]
fn malformed_or_foreign_state_is_rejected_before_writing_any_section_bytes() {
    for mutation in 0..3 {
        let mut current = cold(1, 3).liquidation.unwrap();
        match mutation {
            0 => current.settings_fingerprint = 3,
            1 => current.schema_version = 2,
            _ => current.window.limitations = Default::default(),
        }
        let mut output = "prefix".to_owned();
        assert!(liquidation::append_section(&mut output, &current, 3, 1, 2).is_none());
        assert_eq!(output, "prefix");
    }
}

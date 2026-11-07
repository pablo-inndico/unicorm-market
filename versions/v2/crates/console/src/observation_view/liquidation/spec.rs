use super::super::{frame, parser::decode_operator_view};
use super::*;

pub(super) const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/liquidation-operator-schema1.txt"
));

fn text() -> String {
    String::from_utf8(frame::decode(GOLDEN.trim()).unwrap()).unwrap()
}

fn framed(text: &str) -> String {
    format!(
        "obs1:{}:{}",
        text.len(),
        text.bytes().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

fn changed(index: usize, value: &str) -> String {
    let text = text();
    let (head, section) = text.split_once(';').unwrap();
    let mut fields = section.split(',').map(str::to_owned).collect::<Vec<_>>();
    fields[index] = value.to_owned();
    framed(&format!("{head};{}", fields.join(",")))
}

pub(super) fn decoded() -> LiquidationView {
    decode_operator_view(GOLDEN.trim())
        .unwrap()
        .0
        .liquidation
        .unwrap()
}

#[test]
fn actual_runtime_golden_decodes_both_order_sides_and_exact_direct_fields() {
    let value = decoded();
    assert!(value.snapshot.is_valid());
    let sides = value.snapshot.window.sides;
    assert_eq!(sides[0].samples, 0);
    assert_eq!(
        sides[0].notional, None,
        "absent side is not zero complete flow"
    );
    assert_eq!(
        (sides[1].samples, sides[1].notional, sides[1].intensity),
        (2, Some(400.0), Some(400.0))
    );
    let latest = value.snapshot.latest.unwrap();
    assert_eq!(latest.details.average_price, 100.0);
    assert_eq!(latest.details.order_price, 999.0);
    assert_eq!(latest.details.original_quantity, 7.0);
    assert_eq!(latest.details.filled_quantity, 2.0);
    assert_eq!(latest.sample.provider_sequence, 0);
    assert_eq!(value.input_age_us, Some(1_000_000));
    assert_eq!(value.assessment_age_us, Some(1_000_000));
}

#[test]
fn old_frames_remain_readable_and_duplicate_sections_are_refused() {
    let old = decode_operator_view("obs1:9:312c312c312c322c33").unwrap().0;
    assert!(old.liquidation.is_none());
    let text = text();
    let section = text.split_once(';').unwrap().1;
    assert!(decode_operator_view(&framed(&format!("{text};{section}"))).is_err());
}

#[test]
fn strict_wire_rejects_foreign_units_versions_hidden_fields_and_side_authority() {
    for (index, value) in [
        (1, "2"),
        (2, "999"),
        (3, "999"),
        (4, "1"),
        (6, "2"),
        (7, "future_basis"),
        (8, "base"),
        (9, "fraction"),
        (10, "0"),
        (16, "1"),
        (17, "2"),
        (18, "0"),
        (19, "0"),
        (20, "255"),
        (21, "3"),
        (22, "ETHUSDT"),
        (23, "1"),
        (24, "3"),
        (25, "999"),
        (28, "2"),
        (29, "1"),
        (30, "4607182418800017408"),
        (36, "9221120237041090560"),
        (38, "0"),
        (46, "2"),
        (48, "9221120237041090560"),
        (52, "3000001"),
        (53, "0"),
        (54, "-"),
        (55, "0"),
    ] {
        assert!(
            decode_operator_view(&changed(index, value)).is_err(),
            "malformed field {index}={value}"
        );
    }
    let text = text();
    assert!(decode_operator_view(&framed(&format!("{text},0"))).is_err());
    assert!(decode_operator_view(&framed(text.rsplit_once(',').unwrap().0)).is_err());
}

#[test]
fn equality_and_clock_inversion_preserve_values_with_exact_age_presence() {
    let original = decoded();
    for (publication, age) in [(2_000_000, "0"), (1_999_999, "-")] {
        let text = text();
        let (header, section) = text.split_once(';').unwrap();
        let mut header = header.split(',').map(str::to_owned).collect::<Vec<_>>();
        let mut row = section.split(',').map(str::to_owned).collect::<Vec<_>>();
        header[4] = publication.to_string();
        row[4] = publication.to_string();
        for field in &mut row[53..56] {
            *field = age.to_owned();
        }
        let frame = framed(&format!("{};{}", header.join(","), row.join(",")));
        let value = decode_operator_view(&frame).unwrap().0.liquidation.unwrap();
        assert_eq!(value.snapshot, original.snapshot);
        assert_eq!(
            value.assessment_age_us,
            if age == "0" { Some(0) } else { None }
        );
    }
}

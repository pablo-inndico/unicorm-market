//! The plain form keeps what a reader of the log needs.
use v2_entry_signals::Direction;

use crate::fixtures::T0;

#[test]
fn the_plain_form_keeps_the_call_the_zones_and_every_piece_by_name() {
    let records = crate::scenario_spec::sustained(1.0);
    let (early, late) = (records[5].log(), records.last().unwrap().log());

    assert_eq!((early.side, early.strength), (None, None));
    assert_eq!(early.reason, "WarmingUp(Context)");
    assert_eq!(early.instant_us, records[5].instant_us());
    assert!(early.instant_us > T0);
    assert_eq!(early.decision().unwrap().side, None);

    assert_eq!(late.side, Some(Direction::Up));
    assert!(late.strength.unwrap() > 0.3 && late.reason.is_empty());
    assert_eq!(
        late.settings_fingerprint,
        records.last().unwrap().settings_fingerprint()
    );
    assert_eq!(
        late.reference_price,
        records.last().unwrap().reference_price()
    );
    let decision = late.decision().unwrap();
    assert_eq!(
        (decision.at_us, decision.side),
        (late.instant_us, late.side)
    );
    assert_eq!(late.pieces.len(), 49);
    assert!(late.skipped.is_empty());
    let named = |name: &str| late.pieces.iter().find(|row| row.piece == name).unwrap();
    let cvd = named("cvd");
    assert_eq!(
        (cvd.role.as_str(), cvd.family.as_str()),
        ("Risk", "OrderFlow")
    );
    assert!(cvd.signed_strength > 0.0 && cvd.abstention.is_empty());
    let slow = named("trend@context_long");
    assert_eq!(
        (slow.signed_strength, slow.abstention.as_str()),
        (0.0, "WarmingUp")
    );
}

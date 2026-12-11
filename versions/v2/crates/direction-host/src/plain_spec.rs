//! The plain form keeps what a reader of the log needs.
use v2_entry_signals::Direction;

use crate::fixtures::T0;
use crate::rolling_spec::replay;

#[test]
fn the_plain_form_keeps_the_call_the_zones_and_every_piece_by_name() {
    let records = replay("direction.mode = measure", 1.0, 200, 0);
    let (early, late) = (records[10].log(), records[199].log());

    assert_eq!((early.side, early.strength), (None, None));
    assert_eq!(early.reason, "WarmingUp(Thesis)");
    assert_eq!(early.instant_us, records[10].instant_us());
    assert!(early.instant_us > T0);
    assert_eq!(early.decision().unwrap().side, None);

    assert_eq!(late.side, Some(Direction::Up));
    assert!(late.strength.unwrap() > 0.3 && late.reason.is_empty());
    assert_eq!(
        late.settings_fingerprint,
        records[199].settings_fingerprint()
    );
    assert_eq!(late.reference_price, records[199].reference_price());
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
        ("Thesis", "OrderFlow")
    );
    assert!(cvd.signed_strength > 0.0 && cvd.abstention.is_empty());
    let slow = named("trend@context_long");
    assert_eq!(
        (slow.signed_strength, slow.abstention.as_str()),
        (0.0, "WarmingUp")
    );
}
